//! Explicit full-file PDF optimisation.
//!
//! Ordinary Titan saves are incremental on purpose: preserving every source
//! byte is what keeps signatures, private data, and unmodelled objects safe.
//! Optimisation is the named exception the user asks for. It rebuilds the
//! latest reachable object graph, so it can drop obsolete revisions and
//! orphans, deduplicate immutable resources, reduce image resolution, and
//! subset compatible CID fonts. The operation returns bytes rather than
//! mutating an open document; callers reopen the result as a new baseline.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write;

use flate2::write::ZlibEncoder;
use flate2::Compression;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, GrayImage, ImageEncoder, RgbImage};
use subsetter::{subset, GlyphRemapper};

use super::content::{parse_content_strict, Operation};
use super::document::PdfDocument;
use super::filter::decode_stream_strict;
use super::object::{write_object, Dictionary, Object, ObjectId, Stream};
use super::page::{page_content_checked, pages};
use super::security::{drop_usage_rights, is_usage_rights_signature};
use crate::core::error::{CoreError, Result};

const MAX_IMAGE_DIMENSION: u32 = 32_768;
const MAX_IMAGE_PIXELS: u64 = 100_000_000;
const MAX_FONT_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfOptimizeOptions {
    /// `None` keeps source image dimensions. Otherwise eligible image XObjects
    /// are reduced so neither edge exceeds this many pixels.
    pub max_image_dimension: Option<u32>,
    pub jpeg_quality: u8,
    pub subset_fonts: bool,
    pub deduplicate_objects: bool,
    pub drop_orphans: bool,
    /// A full rewrite invalidates byte-range signatures even when their visual
    /// appearance survives. It must be an explicit choice.
    pub allow_signature_invalidation: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfOptimizeReport {
    pub original_bytes: u64,
    pub optimized_bytes: u64,
    pub candidate_bytes: u64,
    pub rewritten: bool,
    pub objects_before: u32,
    pub objects_after: u32,
    pub orphan_objects_dropped: u32,
    pub duplicate_objects_removed: u32,
    pub images_downsampled: u32,
    pub image_bytes_saved: u64,
    pub fonts_subset: u32,
    pub font_bytes_saved: u64,
    pub signatures_invalidated: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfOptimizeResult {
    pub bytes: Vec<u8>,
    pub report: PdfOptimizeReport,
}

pub fn optimize_pdf(
    bytes: &[u8],
    password: &str,
    options: PdfOptimizeOptions,
) -> Result<PdfOptimizeResult> {
    validate_options(options)?;
    let document = PdfDocument::parse_with_password(bytes, password)?;
    if document.recovered || document.last_xref_offset.is_none() {
        return Err(CoreError::Encode(
            "this PDF was recovered from damaged cross-reference data; optimizing that partial reconstruction could discard objects the damaged index no longer reaches"
                .to_string(),
        ));
    }
    let signatures = signature_count(&document);
    if signatures != 0 && !options.allow_signature_invalidation {
        return Err(CoreError::Encode(format!(
            "optimizing this PDF would invalidate {signatures} cryptographic signature(s); confirm signature invalidation explicitly or keep the append-only file"
        )));
    }

    let objects_before = u32::try_from(document.object_count()).unwrap_or(u32::MAX);
    let mut objects: HashMap<ObjectId, Object> = document
        .objects()
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(id, object)| (id, object.clone()))
        .collect();
    let mut next_number = document.max_object_number().saturating_add(1);

    let (images_downsampled, image_bytes_saved) = if options.max_image_dimension.is_some() {
        downsample_images(&mut objects, options)?
    } else {
        (0, 0)
    };
    let (fonts_subset, font_bytes_saved) = if options.subset_fonts {
        subset_cid_fonts(&document, &mut objects, &mut next_number)?
    } else {
        (0, 0)
    };

    let eligible = dedupe_candidates(&objects);
    let duplicates = if options.deduplicate_objects {
        deduplicate(&objects, &eligible)
    } else {
        HashMap::new()
    };
    let duplicate_objects_removed = u32::try_from(duplicates.len()).unwrap_or(u32::MAX);
    let mut trailer = document.trailer.clone();
    drop_usage_rights(&mut objects, &trailer);
    rewrite_dictionary_refs(&mut trailer, &duplicates);
    for object in objects.values_mut() {
        rewrite_object_refs(object, &duplicates);
    }
    for duplicate in duplicates.keys() {
        objects.remove(duplicate);
    }

    let reachable = reachable_objects(&trailer, &objects);
    let before_orphans = objects.len();
    if options.drop_orphans {
        objects.retain(|id, _| reachable.contains(id));
    }
    // Object streams and xref streams are transport containers. Their unpacked
    // objects are already in this map; carrying the containers into a classic
    // rewritten file only keeps a second stale copy of the same objects.
    objects.retain(|_, object| !is_transport_container(object));
    let orphan_objects_dropped = if options.drop_orphans {
        u32::try_from(before_orphans.saturating_sub(objects.len())).unwrap_or(u32::MAX)
    } else {
        0
    };

    let (objects, mut trailer) = renumber(objects, trailer)?;
    let candidate = write_full_pdf(&document, objects, &mut trailer)?;
    let candidate_bytes = candidate.len() as u64;
    let rewritten = candidate.len() < bytes.len();
    let output = if rewritten { candidate } else { bytes.to_vec() };
    let applied = |value: u32| if rewritten { value } else { 0 };
    let applied_bytes = |value: u64| if rewritten { value } else { 0 };
    let objects_after = if rewritten {
        trailer
            .get("Size")
            .and_then(Object::as_i64)
            .and_then(|size| u32::try_from(size.saturating_sub(1)).ok())
            .unwrap_or(0)
    } else {
        objects_before
    };
    Ok(PdfOptimizeResult {
        report: PdfOptimizeReport {
            original_bytes: bytes.len() as u64,
            optimized_bytes: output.len() as u64,
            candidate_bytes,
            rewritten,
            objects_before,
            objects_after,
            orphan_objects_dropped: applied(orphan_objects_dropped),
            duplicate_objects_removed: applied(duplicate_objects_removed),
            images_downsampled: applied(images_downsampled),
            image_bytes_saved: applied_bytes(image_bytes_saved),
            fonts_subset: applied(fonts_subset),
            font_bytes_saved: applied_bytes(font_bytes_saved),
            signatures_invalidated: if rewritten { signatures } else { 0 },
        },
        bytes: output,
    })
}

/// A damaged PDF, written out again whole so it can be edited like any other.
///
/// A file whose cross-reference table is unusable is opened by scanning it for
/// its objects ([`PdfDocument::recovered`]). Nothing can be appended to such a
/// file: an incremental update's `/Prev` would point at the broken table, and
/// every edit and every save was refused, asking the person to repair the file
/// in another tool first. This is that repair: every object the scan found,
/// renumbered and written into a new file with a table that points at each.
/// Nothing is dropped, recompressed or re-encoded, so what was drawn from the
/// damaged file is what is drawn from the repaired one.
///
/// `None` when the file needs no repair.
pub fn repair_pdf(bytes: &[u8], password: &str) -> Result<Option<Vec<u8>>> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    if !document.recovered && document.last_xref_offset.is_some() {
        return Ok(None);
    }
    let mut objects: HashMap<ObjectId, Object> = document
        .objects()
        // Object streams and xref streams are transport containers: their
        // objects are already in the map, unpacked.
        .filter(|(_, object)| !is_transport_container(object))
        .map(|(id, object)| (id, object.clone()))
        .collect();
    // A trailer recovered by the scan can be a cross-reference stream's
    // dictionary, with its /W, /Index and /Filter: only what a classic
    // trailer holds is carried over.
    let mut trailer = Dictionary::new();
    for key in ["Root", "Info", "ID", "Encrypt"] {
        if let Some(value) = document.trailer.get(key) {
            trailer.set(key, value.clone());
        }
    }
    // A damaged file's references can name an object that is not there.
    // Copied as they are, the repaired file would be damaged the same way.
    let present: HashSet<ObjectId> = objects.keys().copied().collect();
    let mut by_number: HashMap<u32, ObjectId> = HashMap::new();
    for id in &present {
        by_number
            .entry(id.0)
            .and_modify(|kept| *kept = (*kept).max(*id))
            .or_insert(*id);
    }
    for object in objects.values_mut() {
        mend_references(object, &present, &by_number);
    }
    for (_, value) in trailer.iter_mut() {
        mend_references(value, &present, &by_number);
    }
    drop_usage_rights(&mut objects, &trailer);
    let (objects, mut trailer) = renumber(objects, trailer)?;
    write_full_pdf(&document, objects, &mut trailer).map(Some)
}

/// Point each reference at an object that is there, as readers resolve them: a
/// reference to the wrong generation of an object that exists means that
/// object, and one to an object that does not exist at all is null.
fn mend_references(
    object: &mut Object,
    present: &HashSet<ObjectId>,
    by_number: &HashMap<u32, ObjectId>,
) {
    match object {
        Object::Reference(id) if !present.contains(id) => {
            *object = by_number
                .get(&id.0)
                .map_or(Object::Null, |found| Object::Reference(*found));
        }
        Object::Array(items) => {
            for item in items {
                mend_references(item, present, by_number);
            }
        }
        Object::Dictionary(dict) => {
            for (_, value) in dict.iter_mut() {
                mend_references(value, present, by_number);
            }
        }
        Object::Stream(stream) => {
            for (_, value) in stream.dict.iter_mut() {
                mend_references(value, present, by_number);
            }
        }
        _ => {}
    }
}

fn validate_options(options: PdfOptimizeOptions) -> Result<()> {
    if options
        .max_image_dimension
        .is_some_and(|value| value == 0 || value > MAX_IMAGE_DIMENSION)
    {
        return Err(CoreError::Decode(format!(
            "PDF optimization image size must be from 1 through {MAX_IMAGE_DIMENSION} pixels"
        )));
    }
    if !(1..=100).contains(&options.jpeg_quality) {
        return Err(CoreError::Decode(
            "PDF optimization JPEG quality must be from 1 through 100".to_string(),
        ));
    }
    Ok(())
}

fn signature_count(document: &PdfDocument) -> u32 {
    document
        .objects()
        .filter(|(_, object)| {
            object.as_dict().is_some_and(|dict| {
                (dict.get("Type").and_then(Object::as_name) == Some("Sig")
                    || (dict.contains("ByteRange") && dict.contains("Contents")))
                    && !is_usage_rights_signature(document, dict)
            })
        })
        .count()
        .try_into()
        .unwrap_or(u32::MAX)
}

fn downsample_images(
    objects: &mut HashMap<ObjectId, Object>,
    options: PdfOptimizeOptions,
) -> Result<(u32, u64)> {
    let limit = options.max_image_dimension.expect("caller checked");
    let mut count = 0u32;
    let mut saved = 0u64;
    for object in objects.values_mut() {
        let Some(stream) = object.as_stream().cloned() else {
            continue;
        };
        if stream.dict.get("Subtype").and_then(Object::as_name) != Some("Image") {
            continue;
        }
        let Some((replacement, old_size)) = downsample_image(&stream, limit, options.jpeg_quality)?
        else {
            continue;
        };
        saved = saved.saturating_add(old_size.saturating_sub(replacement.raw.len()) as u64);
        *object = Object::Stream(replacement);
        count = count.saturating_add(1);
    }
    Ok((count, saved))
}

fn downsample_image(stream: &Stream, limit: u32, quality: u8) -> Result<Option<(Stream, usize)>> {
    let Some(width) = stream
        .dict
        .get("Width")
        .and_then(Object::as_i64)
        .and_then(|value| u32::try_from(value).ok())
    else {
        return Ok(None);
    };
    let Some(height) = stream
        .dict
        .get("Height")
        .and_then(Object::as_i64)
        .and_then(|value| u32::try_from(value).ok())
    else {
        return Ok(None);
    };
    if width <= limit && height <= limit {
        return Ok(None);
    }
    if width as u64 * height as u64 > MAX_IMAGE_PIXELS
        || stream.dict.get("BitsPerComponent").and_then(Object::as_i64) != Some(8)
        || stream.dict.contains("SMask")
        || stream.dict.contains("Mask")
        || stream.dict.contains("Decode")
    {
        return Ok(None);
    }
    let color = stream.dict.get("ColorSpace").and_then(Object::as_name);
    if !matches!(color, Some("DeviceRGB" | "DeviceGray")) {
        return Ok(None);
    }
    let filters = stream.filters();
    if filters.len() != 1 || !matches!(filters[0].as_str(), "DCTDecode" | "FlateDecode") {
        return Ok(None);
    }
    let scale = (limit as f64 / width.max(height) as f64).min(1.0);
    let target_width = ((width as f64 * scale).round() as u32).max(1);
    let target_height = ((height as f64 * scale).round() as u32).max(1);
    let decoded = if filters[0] == "DCTDecode" {
        image::load_from_memory(&stream.raw).map_err(|error| {
            CoreError::Decode(format!(
                "could not decode a JPEG image while optimizing: {error}"
            ))
        })?
    } else {
        let data = decode_stream_strict(stream)?.data;
        match color {
            Some("DeviceRGB") => DynamicImage::ImageRgb8(
                RgbImage::from_raw(width, height, data).ok_or_else(|| {
                    CoreError::Decode(
                        "an RGB PDF image's decoded byte count does not match its dimensions"
                            .to_string(),
                    )
                })?,
            ),
            Some("DeviceGray") => DynamicImage::ImageLuma8(
                GrayImage::from_raw(width, height, data).ok_or_else(|| {
                    CoreError::Decode(
                        "a grayscale PDF image's decoded byte count does not match its dimensions"
                            .to_string(),
                    )
                })?,
            ),
            _ => return Ok(None),
        }
    };
    let resized = decoded.resize_exact(target_width, target_height, FilterType::Lanczos3);
    let (raw, filter, output_color) = if filters[0] == "DCTDecode" {
        let pixels = resized.to_rgb8();
        let mut encoded = Vec::new();
        JpegEncoder::new_with_quality(&mut encoded, quality)
            .write_image(
                pixels.as_raw(),
                target_width,
                target_height,
                ExtendedColorType::Rgb8,
            )
            .map_err(|error| {
                CoreError::Encode(format!("could not re-encode an optimized JPEG: {error}"))
            })?;
        (encoded, "DCTDecode", "DeviceRGB")
    } else {
        let (pixels, output_color) = if color == Some("DeviceGray") {
            (resized.to_luma8().into_raw(), "DeviceGray")
        } else {
            (resized.to_rgb8().into_raw(), "DeviceRGB")
        };
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(&pixels).map_err(|error| {
            CoreError::Encode(format!(
                "could not compress an optimized PDF image: {error}"
            ))
        })?;
        let encoded = encoder.finish().map_err(|error| {
            CoreError::Encode(format!("could not finish an optimized PDF image: {error}"))
        })?;
        (encoded, "FlateDecode", output_color)
    };
    if raw.len() >= stream.raw.len() {
        return Ok(None);
    }
    let mut dict = stream.dict.clone();
    dict.set("Width", Object::Integer(target_width as i64));
    dict.set("Height", Object::Integer(target_height as i64));
    dict.set("BitsPerComponent", Object::Integer(8));
    dict.set("ColorSpace", Object::Name(output_color.to_string()));
    dict.set("Filter", Object::Name(filter.to_string()));
    dict.remove("DecodeParms");
    dict.remove("DP");
    dict.set("Length", Object::Integer(raw.len() as i64));
    Ok(Some((Stream { dict, raw }, stream.raw.len())))
}

fn subset_cid_fonts(
    document: &PdfDocument,
    objects: &mut HashMap<ObjectId, Object>,
    next_number: &mut u32,
) -> Result<(u32, u64)> {
    let (used, unsafe_fonts) = used_cids(document);
    let mut count = 0u32;
    let mut saved = 0u64;
    for (font_id, cids) in used {
        if unsafe_fonts.contains(&font_id) || cids.is_empty() {
            continue;
        }
        let Some(font_dict) = objects.get(&font_id).and_then(Object::as_dict).cloned() else {
            continue;
        };
        if font_dict.get("Subtype").and_then(Object::as_name) != Some("Type0")
            || !matches!(
                font_dict.get("Encoding").and_then(Object::as_name),
                Some("Identity-H" | "Identity-V")
            )
        {
            continue;
        }
        let Some(descendant_id) = font_dict
            .get("DescendantFonts")
            .and_then(Object::as_array)
            .and_then(|items| items.first())
            .and_then(Object::as_reference)
        else {
            continue;
        };
        let Some(mut descendant) = objects
            .get(&descendant_id)
            .and_then(Object::as_dict)
            .cloned()
        else {
            continue;
        };
        if descendant.get("Subtype").and_then(Object::as_name) != Some("CIDFontType2") {
            continue;
        }
        let Some(descriptor_id) = descendant
            .get("FontDescriptor")
            .and_then(Object::as_reference)
        else {
            continue;
        };
        let Some(descriptor) = objects.get(&descriptor_id).and_then(Object::as_dict) else {
            continue;
        };
        let Some(font_file_id) = descriptor.get("FontFile2").and_then(Object::as_reference) else {
            continue;
        };
        let Some(font_stream) = objects
            .get(&font_file_id)
            .and_then(Object::as_stream)
            .cloned()
        else {
            continue;
        };
        let font_data = decode_stream_strict(&font_stream)?.data;
        if font_data.len() > MAX_FONT_BYTES {
            continue;
        }
        let cid_map = cid_to_gid_map(document, &descendant);
        let mut remapper = GlyphRemapper::new();
        remapper.remap(0);
        let mut pairs = Vec::with_capacity(cids.len());
        for cid in cids {
            let glyph = cid_map
                .as_deref()
                .and_then(|map| map.get(cid as usize).copied())
                .unwrap_or(cid);
            remapper.remap(glyph);
            pairs.push((cid, glyph));
        }
        let Ok(subset_data) = subset(&font_data, 0, &remapper) else {
            continue;
        };
        let subset_uncompressed_len = subset_data.len();
        let mut compressed = ZlibEncoder::new(Vec::new(), Compression::best());
        compressed.write_all(&subset_data).map_err(|error| {
            CoreError::Encode(format!("could not compress a subset PDF font: {error}"))
        })?;
        let subset_data = compressed.finish().map_err(|error| {
            CoreError::Encode(format!("could not finish a subset PDF font: {error}"))
        })?;
        if subset_data.len() >= font_stream.raw.len() {
            continue;
        }
        let max_cid = pairs.iter().map(|(cid, _)| *cid).max().unwrap_or(0);
        let mut map = vec![0u8; (max_cid as usize + 1) * 2];
        for (cid, glyph) in pairs {
            let mapped = remapper.get(glyph).unwrap_or(0);
            let bytes = mapped.to_be_bytes();
            let at = cid as usize * 2;
            map[at..at + 2].copy_from_slice(&bytes);
        }
        let mut map_encoder = ZlibEncoder::new(Vec::new(), Compression::best());
        map_encoder.write_all(&map).map_err(|error| {
            CoreError::Encode(format!("could not compress a CID-to-glyph map: {error}"))
        })?;
        let map = map_encoder.finish().map_err(|error| {
            CoreError::Encode(format!("could not finish a CID-to-glyph map: {error}"))
        })?;
        let map_id = descendant
            .get("CIDToGIDMap")
            .and_then(Object::as_reference)
            .unwrap_or_else(|| {
                let id = (*next_number, 0);
                *next_number = next_number.saturating_add(1);
                id
            });
        let mut map_dict = Dictionary::new();
        map_dict.set("Length", Object::Integer(map.len() as i64));
        map_dict.set("Filter", Object::Name("FlateDecode".to_string()));
        objects.insert(
            map_id,
            Object::Stream(Stream {
                dict: map_dict,
                raw: map,
            }),
        );
        descendant.set("CIDToGIDMap", Object::Reference(map_id));
        objects.insert(descendant_id, Object::Dictionary(descendant));

        let mut font_dict = font_stream.dict;
        font_dict.set("Length", Object::Integer(subset_data.len() as i64));
        font_dict.set("Length1", Object::Integer(subset_uncompressed_len as i64));
        font_dict.set("Filter", Object::Name("FlateDecode".to_string()));
        font_dict.remove("DecodeParms");
        objects.insert(
            font_file_id,
            Object::Stream(Stream {
                dict: font_dict,
                raw: subset_data.clone(),
            }),
        );
        saved =
            saved.saturating_add(font_stream.raw.len().saturating_sub(subset_data.len()) as u64);
        count = count.saturating_add(1);
    }
    Ok((count, saved))
}

fn used_cids(document: &PdfDocument) -> (HashMap<ObjectId, BTreeSet<u16>>, HashSet<ObjectId>) {
    let mut used = HashMap::new();
    let mut unsafe_fonts = HashSet::new();
    for page in pages(document) {
        let Ok(content) = page_content_checked(document, &page) else {
            mark_resource_fonts_unsafe(document, &page.resources, &mut unsafe_fonts);
            continue;
        };
        scan_font_codes(
            document,
            &page.resources,
            &content,
            &mut used,
            &mut unsafe_fonts,
        );
    }
    for (_, object) in document.objects() {
        let Some(stream) = object.as_stream() else {
            continue;
        };
        // Form XObjects include annotation appearances. Tiling patterns and
        // other resource-bearing streams may draw text too; missing those is
        // worse than declining to subset because the removed glyph appears
        // only when an outside reader paints that uncommon path.
        let Some(resources) = stream
            .dict
            .get("Resources")
            .map(|value| document.resolve(value))
            .and_then(Object::as_dict)
        else {
            continue;
        };
        match decode_stream_strict(stream) {
            Ok(decoded) => scan_font_codes(
                document,
                resources,
                &decoded.data,
                &mut used,
                &mut unsafe_fonts,
            ),
            Err(_) => mark_resource_fonts_unsafe(document, resources, &mut unsafe_fonts),
        }
    }
    (used, unsafe_fonts)
}

fn scan_font_codes(
    document: &PdfDocument,
    resources: &Dictionary,
    content: &[u8],
    used: &mut HashMap<ObjectId, BTreeSet<u16>>,
    unsafe_fonts: &mut HashSet<ObjectId>,
) {
    let Ok(operations) = parse_content_strict(content) else {
        mark_resource_fonts_unsafe(document, resources, unsafe_fonts);
        return;
    };
    let mut current = None;
    let mut stack = Vec::new();
    for operation in operations {
        match operation.operator.as_str() {
            "q" => stack.push(current),
            "Q" => current = stack.pop().unwrap_or(None),
            "Tf" => {
                current = operation
                    .name(0)
                    .and_then(|name| font_resource_id(document, resources, name))
            }
            "Tj" | "TJ" | "'" | "\"" => {
                let Some(font_id) = current else { continue };
                let codes = used.entry(font_id).or_default();
                for bytes in operation_strings(&operation) {
                    if bytes.len() % 2 != 0 {
                        unsafe_fonts.insert(font_id);
                        continue;
                    }
                    for pair in bytes.chunks_exact(2) {
                        codes.insert(u16::from_be_bytes([pair[0], pair[1]]));
                    }
                }
            }
            _ => {}
        }
    }
}

fn operation_strings(operation: &Operation) -> Vec<&[u8]> {
    fn collect<'a>(object: &'a Object, out: &mut Vec<&'a [u8]>) {
        match object {
            Object::String(bytes, _) => out.push(bytes),
            Object::Array(items) => {
                for item in items {
                    collect(item, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for operand in &operation.operands {
        collect(operand, &mut out);
    }
    out
}

fn font_resource_id(
    document: &PdfDocument,
    resources: &Dictionary,
    name: &str,
) -> Option<ObjectId> {
    document
        .resolve_in(resources, "Font")
        .and_then(Object::as_dict)
        .and_then(|fonts| fonts.get(name))
        .and_then(Object::as_reference)
}

fn mark_resource_fonts_unsafe(
    document: &PdfDocument,
    resources: &Dictionary,
    unsafe_fonts: &mut HashSet<ObjectId>,
) {
    let Some(fonts) = document
        .resolve_in(resources, "Font")
        .and_then(Object::as_dict)
    else {
        return;
    };
    unsafe_fonts.extend(fonts.iter().filter_map(|(_, value)| value.as_reference()));
}

fn cid_to_gid_map(document: &PdfDocument, descendant: &Dictionary) -> Option<Vec<u16>> {
    let value = descendant.get("CIDToGIDMap")?;
    if value.as_name() == Some("Identity") {
        return None;
    }
    let stream = document.resolve(value).as_stream()?;
    let decoded = decode_stream_strict(stream).ok()?.data;
    if decoded.len() % 2 != 0 {
        return Some(Vec::new());
    }
    Some(
        decoded
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect(),
    )
}

fn dedupe_candidates(objects: &HashMap<ObjectId, Object>) -> HashSet<ObjectId> {
    let mut out = HashSet::new();
    for (id, object) in objects {
        let Some(dict) = object.as_dict() else {
            continue;
        };
        if dict.get("Subtype").and_then(Object::as_name) == Some("Image")
            || matches!(
                dict.get("Type").and_then(Object::as_name),
                Some("Font" | "FontDescriptor")
            )
            || dict.contains("FontFile")
            || dict.contains("FontFile2")
            || dict.contains("FontFile3")
            || dict.contains("CIDSystemInfo")
            || dict.contains("ca")
            || dict.contains("CA")
            || dict.contains("BM")
        {
            out.insert(*id);
        }
        for key in [
            "ToUnicode",
            "FontDescriptor",
            "FontFile",
            "FontFile2",
            "FontFile3",
            "CIDToGIDMap",
        ] {
            if let Some(reference) = dict.get(key).and_then(Object::as_reference) {
                out.insert(reference);
            }
        }
        if let Some(descendants) = dict.get("DescendantFonts").and_then(Object::as_array) {
            out.extend(descendants.iter().filter_map(Object::as_reference));
        }
    }
    out
}

fn deduplicate(
    objects: &HashMap<ObjectId, Object>,
    eligible: &HashSet<ObjectId>,
) -> HashMap<ObjectId, ObjectId> {
    let mut ids: Vec<ObjectId> = eligible.iter().copied().collect();
    ids.sort_unstable();
    let mut seen: HashMap<Vec<u8>, ObjectId> = HashMap::new();
    let mut duplicates = HashMap::new();
    for id in ids {
        let Some(object) = objects.get(&id) else {
            continue;
        };
        let mut normalized = object.clone();
        if let Object::Stream(stream) = &mut normalized {
            stream.dict.remove("Length");
        }
        let mut key = Vec::new();
        write_object(&normalized, &mut key);
        match seen.get(&key).copied() {
            Some(canonical) => {
                duplicates.insert(id, canonical);
            }
            None => {
                seen.insert(key, id);
            }
        }
    }
    duplicates
}

fn canonical_reference(mut id: ObjectId, replacements: &HashMap<ObjectId, ObjectId>) -> ObjectId {
    for _ in 0..32 {
        let Some(next) = replacements.get(&id).copied() else {
            return id;
        };
        id = next;
    }
    id
}

fn rewrite_object_refs(object: &mut Object, replacements: &HashMap<ObjectId, ObjectId>) {
    match object {
        Object::Reference(id) => *id = canonical_reference(*id, replacements),
        Object::Array(items) => {
            for item in items {
                rewrite_object_refs(item, replacements);
            }
        }
        Object::Dictionary(dict) => rewrite_dictionary_refs(dict, replacements),
        Object::Stream(stream) => rewrite_dictionary_refs(&mut stream.dict, replacements),
        _ => {}
    }
}

fn rewrite_dictionary_refs(dict: &mut Dictionary, replacements: &HashMap<ObjectId, ObjectId>) {
    for (_, value) in dict.iter_mut() {
        rewrite_object_refs(value, replacements);
    }
}

fn renumber_object_refs(object: &mut Object, numbers: &HashMap<ObjectId, ObjectId>) {
    match object {
        // A renumbering table is a permutation, not a chain. Following a new
        // number because it also happened to be an old number collapses an
        // otherwise healthy graph toward object 1.
        Object::Reference(id) => {
            if let Some(number) = numbers.get(id).copied() {
                *id = number;
            }
        }
        Object::Array(items) => {
            for item in items {
                renumber_object_refs(item, numbers);
            }
        }
        Object::Dictionary(dict) => renumber_dictionary_refs(dict, numbers),
        Object::Stream(stream) => renumber_dictionary_refs(&mut stream.dict, numbers),
        _ => {}
    }
}

fn renumber_dictionary_refs(dict: &mut Dictionary, numbers: &HashMap<ObjectId, ObjectId>) {
    for (_, value) in dict.iter_mut() {
        renumber_object_refs(value, numbers);
    }
}

fn reachable_objects(
    trailer: &Dictionary,
    objects: &HashMap<ObjectId, Object>,
) -> HashSet<ObjectId> {
    fn references(object: &Object, out: &mut Vec<ObjectId>) {
        match object {
            Object::Reference(id) => out.push(*id),
            Object::Array(items) => {
                for item in items {
                    references(item, out);
                }
            }
            Object::Dictionary(dict) => {
                for (_, value) in dict.iter() {
                    references(value, out);
                }
            }
            Object::Stream(stream) => {
                for (_, value) in stream.dict.iter() {
                    references(value, out);
                }
            }
            _ => {}
        }
    }
    let mut pending = Vec::new();
    for (_, value) in trailer.iter() {
        references(value, &mut pending);
    }
    let mut reached = HashSet::new();
    while let Some(id) = pending.pop() {
        if !reached.insert(id) {
            continue;
        }
        if let Some(object) = objects.get(&id) {
            references(object, &mut pending);
        }
    }
    reached
}

fn is_transport_container(object: &Object) -> bool {
    matches!(
        object.as_dict().and_then(Dictionary::type_name),
        Some("ObjStm" | "XRef")
    )
}

fn renumber(
    objects: HashMap<ObjectId, Object>,
    mut trailer: Dictionary,
) -> Result<(HashMap<ObjectId, Object>, Dictionary)> {
    let mut ids: Vec<ObjectId> = objects.keys().copied().collect();
    ids.sort_unstable();
    let mut map = HashMap::with_capacity(ids.len());
    for (index, id) in ids.iter().enumerate() {
        let number = u32::try_from(index + 1)
            .map_err(|_| CoreError::Encode("PDF has too many objects to optimize".to_string()))?;
        map.insert(*id, (number, 0));
    }
    renumber_dictionary_refs(&mut trailer, &map);
    let mut out = HashMap::with_capacity(objects.len());
    for (old, mut object) in objects {
        renumber_object_refs(&mut object, &map);
        if let Some(new) = map.get(&old).copied() {
            out.insert(new, object);
        }
    }
    trailer.remove("Prev");
    trailer.remove("XRefStm");
    trailer.set("Size", Object::Integer(out.len() as i64 + 1));
    Ok((out, trailer))
}

fn normalize_stream_lengths(_trailer: &mut Dictionary, objects: &mut HashMap<ObjectId, Object>) {
    for object in objects.values_mut() {
        if let Object::Stream(stream) = object {
            stream
                .dict
                .set("Length", Object::Integer(stream.raw.len() as i64));
        }
    }
}

fn write_full_pdf(
    source: &PdfDocument,
    mut objects: HashMap<ObjectId, Object>,
    trailer: &mut Dictionary,
) -> Result<Vec<u8>> {
    normalize_stream_lengths(trailer, &mut objects);
    let encrypt_id = trailer.get("Encrypt").and_then(Object::as_reference);
    let mut ids: Vec<ObjectId> = objects.keys().copied().collect();
    ids.sort_unstable();
    let mut out = format!(
        "%PDF-{}.{}\n",
        source.effective_version().0,
        source.effective_version().1
    )
    .into_bytes();
    out.extend_from_slice(b"%\xE2\xE3\xCF\xD3\n");
    let mut offsets = vec![0usize; objects.len() + 1];
    for id in ids {
        let mut object = objects.remove(&id).expect("id came from the map");
        if Some(id) != encrypt_id {
            if let Some(decryptor) = source.decryptor() {
                decryptor.encrypt_rewritten_object(id, &mut object);
            }
        }
        if id.0 as usize >= offsets.len() {
            return Err(CoreError::Encode(
                "optimized PDF object numbers are not contiguous".to_string(),
            ));
        }
        offsets[id.0 as usize] = out.len();
        out.extend_from_slice(format!("{} 0 obj\n", id.0).as_bytes());
        write_object(&object, &mut out);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    // Compared as u64: `usize` is 32 bits on armeabi-v7a, where the literal
    // itself would not compile and the check is trivially false anyway.
    if xref as u64 >= 10_000_000_000 {
        return Err(CoreError::Encode(
            "optimized PDF is too large for a classic cross-reference table".to_string(),
        ));
    }
    out.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets.into_iter().skip(1) {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(b"trailer\n");
    write_object(&Object::Dictionary(trailer.clone()), &mut out);
    out.extend_from_slice(format!("\nstartxref\n{xref}\n%%EOF\n").as_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_rewriting_reaches_nested_stream_dictionaries() {
        let mut dict = Dictionary::new();
        dict.set(
            "Kids",
            Object::Array(vec![Object::Reference((8, 2)), Object::Reference((9, 0))]),
        );
        let mut object = Object::Stream(Stream {
            dict,
            raw: vec![1, 2, 3],
        });
        rewrite_object_refs(&mut object, &HashMap::from([((8, 2), (3, 0))]));
        let kids = object
            .as_dict()
            .unwrap()
            .get("Kids")
            .and_then(Object::as_array)
            .unwrap();
        assert_eq!(kids[0].as_reference(), Some((3, 0)));
        assert_eq!(kids[1].as_reference(), Some((9, 0)));
    }
}
