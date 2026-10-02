//! Blacking out the part of a picture a redaction box covers.
//!
//! A scan is one picture the size of the page, and so is a design's
//! background: a box over anything on them covers part of a picture. Covering
//! it is not redacting it, because the pixels stay in the file, and removing
//! the whole picture removes the page. So the covered pixels themselves are
//! overwritten, in the picture's own samples, and the picture is written back
//! as a new object.
//!
//! Every format a PDF stores pictures in is read: plain samples through the
//! file's own filters, and JPEG, JPEG 2000, JBIG2 and CCITT fax through the
//! renderer's decoders. What is written back keeps the picture's colour space,
//! depth and `/Decode`: a JPEG stays a JPEG (at the quality it was saved at,
//! so the file does not grow), a fax or JBIG2 scan becomes one bit per pixel
//! again, and everything else is the same samples, compressed.
//!
//! A picture's soft mask and stencil mask carry its shape, so they are cut too.

use std::sync::Arc;

use super::document::PdfDocument;
use super::filter::decode_stream_strict;
use super::object::{Dictionary, Object, ObjectId, Stream};
use super::redact_path::Point;
use crate::core::error::{CoreError, Result};

/// Above this many pixels a picture is not decoded to be cut.
const MAX_PIXELS: u64 = 120_000_000;

/// What a covered pixel's samples are set to.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fill {
    /// The darkest colour of the picture's space: the cover's own colour, so
    /// a pixel only partly under the box does not show a fringe.
    Black,
    /// Fully opaque, for a soft mask.
    Opaque,
    /// Painted, for a stencil mask.
    Paint,
}

/// The renderer's view of the same file, opened only if a picture needs one of
/// its decoders.
pub(crate) struct Decoders {
    bytes: Arc<Vec<u8>>,
    password: String,
    pdf: Option<hayro::hayro_syntax::Pdf>,
}

impl Decoders {
    pub(crate) fn new(bytes: &[u8], password: &str) -> Self {
        Self {
            bytes: Arc::new(bytes.to_vec()),
            password: password.to_string(),
            pdf: None,
        }
    }

    fn pdf(&mut self) -> Result<&hayro::hayro_syntax::Pdf> {
        if self.pdf.is_none() {
            let pdf = hayro::hayro_syntax::Pdf::new_with_password(self.bytes.clone(), &self.password)
                .map_err(|error| CoreError::Decode(format!("the pictures in this PDF cannot be read: {error:?}")))?;
            self.pdf = Some(pdf);
        }
        Ok(self.pdf.as_ref().expect("opened above"))
    }
}

/// A cut picture: the image, and the masks it now points at.
pub(crate) struct CutPicture {
    pub(crate) image: Stream,
    /// `(key, mask)`: `SMask` or `Mask`, each to be written as a new object
    /// and referenced from the image under that key.
    pub(crate) masks: Vec<(&'static str, Stream)>,
}

/// Overwrite every pixel of the image `id` that `quads` reach into. The quads
/// are in the image's own unit square: x right, y up, as the image is drawn.
/// `None` when no pixel is under any of them.
pub(crate) fn cut_picture(
    document: &PdfDocument,
    decoders: &mut Decoders,
    id: ObjectId,
    quads: &[[Point; 4]],
) -> Result<Option<CutPicture>> {
    let stream = document
        .resolve(&Object::Reference(id))
        .as_stream()
        .cloned()
        .ok_or_else(|| CoreError::Encode("a picture under the box is not a stream".to_string()))?;
    let fill = if bool_key(document, &stream.dict, &["ImageMask", "IM"]) {
        Fill::Paint
    } else {
        Fill::Black
    };
    let Some(image) = cut_samples(document, decoders, id, &stream, quads, fill)? else {
        return Ok(None);
    };
    let mut masks = Vec::new();
    for (key, fill) in [("SMask", Fill::Opaque), ("Mask", Fill::Paint)] {
        let Some(mask_id) = stream.dict.get(key).and_then(Object::as_reference) else {
            continue;
        };
        let Some(mask) = document.resolve(&Object::Reference(mask_id)).as_stream().cloned() else {
            continue;
        };
        if let Some(cut) = cut_samples(document, decoders, mask_id, &mask, quads, fill)? {
            masks.push((key, cut));
        }
    }
    Ok(Some(CutPicture { image, masks }))
}

/// How a picture's samples were stored, which decides how they are stored again.
enum Source {
    /// Samples behind the file's own filters only.
    Plain,
    /// A JPEG, decoded to 8-bit samples; written back as a JPEG at `quality`.
    Jpeg { quality: u8 },
    /// A fax or JBIG2 picture, decoded one byte per pixel (0 or 255) for what
    /// is one bit per pixel in the file.
    Bilevel,
    /// A JPEG 2000 picture, decoded to samples of its own colour space.
    Jpx { space: &'static str },
}

struct Samples {
    width: u32,
    height: u32,
    components: usize,
    /// Bits per sample in `data`, which for `Bilevel` is 8.
    bits: u8,
    data: Vec<u8>,
    source: Source,
}

impl Samples {
    fn row_bytes(&self) -> usize {
        (self.width as usize * self.components * self.bits as usize).div_ceil(8)
    }

    fn set(&mut self, column: usize, row: usize, values: &[u32]) {
        let row_start = row * self.row_bytes();
        for (component, value) in values.iter().enumerate().take(self.components) {
            let bit = (column * self.components + component) * self.bits as usize;
            match self.bits {
                8 => self.data[row_start + bit / 8] = *value as u8,
                16 => {
                    self.data[row_start + bit / 8] = (*value >> 8) as u8;
                    self.data[row_start + bit / 8 + 1] = *value as u8;
                }
                bits => {
                    let byte = &mut self.data[row_start + bit / 8];
                    let shift = 8 - bits as usize - bit % 8;
                    let mask = (((1u16 << bits) - 1) as u8) << shift;
                    *byte = (*byte & !mask) | (((*value as u8) << shift) & mask);
                }
            }
        }
    }
}

fn cut_samples(
    document: &PdfDocument,
    decoders: &mut Decoders,
    id: ObjectId,
    stream: &Stream,
    quads: &[[Point; 4]],
    fill: Fill,
) -> Result<Option<Stream>> {
    let mut samples = decode(document, decoders, id, stream)?;
    let black = fill_values(document, &stream.dict, &samples, fill);
    let mut touched = false;
    for quad in quads {
        // Into pixels: x across, y down from the top row.
        let polygon: Vec<(f64, f64)> = quad
            .iter()
            .map(|point| (point.x * samples.width as f64, (1.0 - point.y) * samples.height as f64))
            .collect();
        let top = polygon.iter().map(|point| point.1).fold(f64::INFINITY, f64::min);
        let bottom = polygon.iter().map(|point| point.1).fold(f64::NEG_INFINITY, f64::max);
        let first_row = top.max(0.0).floor() as usize;
        let last_row = (bottom.min(samples.height as f64).ceil() as usize).min(samples.height as usize);
        for row in first_row..last_row {
            let strip = clip_rows(&polygon, row as f64, row as f64 + 1.0);
            if strip.is_empty() {
                continue;
            }
            let left = strip.iter().map(|point| point.0).fold(f64::INFINITY, f64::min);
            let right = strip.iter().map(|point| point.0).fold(f64::NEG_INFINITY, f64::max);
            // A pixel only touching the box's edge is not under it.
            let first = (left + 1e-6).max(0.0).floor() as usize;
            let last = ((right - 1e-6).min(samples.width as f64).ceil().max(0.0) as usize)
                .min(samples.width as usize);
            for column in first..last {
                samples.set(column, row, &black);
                touched = true;
            }
        }
    }
    if !touched {
        return Ok(None);
    }
    encode(document, &stream.dict, samples).map(Some)
}

/// The part of a convex polygon between two rows, with some height to it.
fn clip_rows(polygon: &[(f64, f64)], top: f64, bottom: f64) -> Vec<(f64, f64)> {
    let mut points = polygon.to_vec();
    for (limit, keep_below) in [(top + 1e-6, true), (bottom - 1e-6, false)] {
        let inside = |point: &(f64, f64)| if keep_below { point.1 >= limit } else { point.1 <= limit };
        let mut out = Vec::new();
        for index in 0..points.len() {
            let current = points[index];
            let next = points[(index + 1) % points.len()];
            if inside(&current) {
                out.push(current);
            }
            if inside(&current) != inside(&next) {
                let t = (limit - current.1) / (next.1 - current.1);
                out.push((current.0 + (next.0 - current.0) * t, limit));
            }
        }
        points = out;
        if points.is_empty() {
            break;
        }
    }
    points
}

fn decode(document: &PdfDocument, decoders: &mut Decoders, id: ObjectId, stream: &Stream) -> Result<Samples> {
    let dict = &stream.dict;
    let number = |keys: &[&str]| -> Option<u32> {
        keys.iter()
            .find_map(|key| dict.get(key))
            .map(|value| document.resolve(value))
            .and_then(Object::as_i64)
            .and_then(|value| u32::try_from(value).ok())
    };
    let width = number(&["Width", "W"]).unwrap_or(0);
    let height = number(&["Height", "H"]).unwrap_or(0);
    if width == 0 || height == 0 {
        return Err(unreadable("it declares no size"));
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(unreadable("it is too large"));
    }
    let image_mask = bool_key(document, dict, &["ImageMask", "IM"]);
    let space = color_space(document, dict);
    let bits = if image_mask {
        Some(1)
    } else {
        number(&["BitsPerComponent", "BPC"]).map(|bits| bits as u8)
    };
    let components = if image_mask {
        Some(1)
    } else {
        space.as_ref().map(|space| space.components)
    };

    let decoded = decode_stream_strict(stream)?;
    let Some(filter) = decoded.image_filter.as_deref() else {
        let (Some(bits), Some(components)) = (bits, components) else {
            return Err(unreadable("its colours are not described"));
        };
        if !matches!(bits, 1 | 2 | 4 | 8 | 16) {
            return Err(unreadable("its sample depth is not one PDF allows"));
        }
        let samples = Samples {
            width,
            height,
            components,
            bits,
            data: decoded.data,
            source: Source::Plain,
        };
        if samples.data.len() < samples.row_bytes() * height as usize {
            return Err(unreadable("its samples are cut short"));
        }
        return Ok(samples);
    };

    let params = hayro::hayro_syntax::object::stream::ImageDecodeParams {
        is_indexed: space.as_ref().is_some_and(|space| space.indexed),
        bpc: bits,
        num_components: components.and_then(|count| u8::try_from(count).ok()),
        target_dimension: None,
        width,
        height,
    };
    let pdf = decoders.pdf()?;
    let object = hayro::hayro_syntax::object::ObjectIdentifier::new(id.0 as i32, i32::from(id.1));
    let hayro_stream = pdf
        .xref()
        .get::<hayro::hayro_syntax::object::Stream<'_>>(object)
        .ok_or_else(|| unreadable("the renderer cannot find it"))?;
    let result = hayro_stream
        .decoded_image(&params)
        .map_err(|_| unreadable("its picture data is damaged"))?;
    let data = result.data.into_owned();
    let info = result.image_data;
    let (decoded_width, decoded_height) = info
        .as_ref()
        .map_or((width, height), |info| (info.width, info.height));
    if (decoded_width, decoded_height) != (width, height) {
        return Err(unreadable("its picture is a different size from what the page says"));
    }
    let samples = match filter {
        "DCTDecode" | "DCT" => {
            let components = match info.as_ref().and_then(|info| info.color_space) {
                Some(hayro::hayro_syntax::object::stream::ImageColorSpace::Gray) => 1,
                Some(hayro::hayro_syntax::object::stream::ImageColorSpace::Rgb) => 3,
                Some(hayro::hayro_syntax::object::stream::ImageColorSpace::Cmyk) => 4,
                _ => components.ok_or_else(|| unreadable("its colours are not described"))?,
            };
            Samples {
                width,
                height,
                components,
                bits: 8,
                data,
                source: Source::Jpeg {
                    quality: jpeg_quality(&decoded.data),
                },
            }
        }
        "CCITTFaxDecode" | "CCF" | "JBIG2Decode" => Samples {
            width,
            height,
            components: 1,
            bits: 8,
            data,
            source: Source::Bilevel,
        },
        "JPXDecode" => {
            let info = info.ok_or_else(|| unreadable("its JPEG 2000 header is missing"))?;
            if info.alpha.is_some() {
                return Err(unreadable("it carries its own transparency"));
            }
            let (components, space) = match info.color_space {
                Some(hayro::hayro_syntax::object::stream::ImageColorSpace::Gray) => (1, "DeviceGray"),
                Some(hayro::hayro_syntax::object::stream::ImageColorSpace::Rgb) => (3, "DeviceRGB"),
                Some(hayro::hayro_syntax::object::stream::ImageColorSpace::Cmyk) => (4, "DeviceCMYK"),
                _ => return Err(unreadable("its colours are not described")),
            };
            Samples {
                width,
                height,
                components,
                bits: info.bits_per_component,
                data,
                source: Source::Jpx { space },
            }
        }
        other => return Err(unreadable(&format!("Titan cannot decode {other}"))),
    };
    if !matches!(samples.bits, 1 | 2 | 4 | 8 | 16) || samples.data.len() < samples.row_bytes() * height as usize {
        return Err(unreadable("its decoded samples do not fit its size"));
    }
    Ok(samples)
}

fn encode(document: &PdfDocument, original: &Dictionary, samples: Samples) -> Result<Stream> {
    let mut dict = original.clone();
    for key in ["Filter", "F", "DecodeParms", "DP", "Length", "DL"] {
        dict.remove(key);
    }
    let raw = match samples.source {
        Source::Plain => samples.data,
        Source::Bilevel => {
            let row_bytes = (samples.width as usize).div_ceil(8);
            let mut packed = vec![0u8; row_bytes * samples.height as usize];
            for row in 0..samples.height as usize {
                for column in 0..samples.width as usize {
                    if samples.data[row * samples.width as usize + column] >= 0x80 {
                        packed[row * row_bytes + column / 8] |= 0x80 >> (column % 8);
                    }
                }
            }
            if !dict.contains("ImageMask") && !dict.contains("IM") {
                dict.set("BitsPerComponent", Object::Integer(1));
            }
            packed
        }
        Source::Jpeg { quality } if matches!(samples.components, 1 | 3) => {
            let color = if samples.components == 1 {
                ::image::ExtendedColorType::L8
            } else {
                ::image::ExtendedColorType::Rgb8
            };
            let mut jpeg = Vec::new();
            ::image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality)
                .encode(&samples.data[..samples.row_bytes() * samples.height as usize], samples.width, samples.height, color)
                .map_err(|error| CoreError::Encode(format!("a cut picture could not be saved: {error}")))?;
            keep_or_set_space(document, &mut dict, samples.components);
            dict.set("BitsPerComponent", Object::Integer(8));
            dict.set("Filter", Object::Name("DCTDecode".to_string()));
            jpeg
        }
        Source::Jpeg { .. } => {
            keep_or_set_space(document, &mut dict, samples.components);
            dict.set("BitsPerComponent", Object::Integer(8));
            samples.data
        }
        Source::Jpx { space } => {
            dict.remove("SMaskInData");
            dict.remove("Decode");
            dict.set("ColorSpace", Object::Name(space.to_string()));
            dict.set("BitsPerComponent", Object::Integer(i64::from(samples.bits)));
            samples.data
        }
    };
    // Set here, not left to the writer: it deflates only what has no filter
    // and gets smaller, and sets the length only when it does.
    dict.set("Length", Object::Integer(raw.len() as i64));
    Ok(Stream { dict, raw })
}

/// Keep the picture's colour space when it has the decoded number of
/// components, which a JPEG's own header may not agree with.
fn keep_or_set_space(document: &PdfDocument, dict: &mut Dictionary, components: usize) {
    if color_space(document, dict).is_some_and(|space| space.components == components) {
        return;
    }
    let name = match components {
        1 => "DeviceGray",
        3 => "DeviceRGB",
        _ => "DeviceCMYK",
    };
    dict.set("ColorSpace", Object::Name(name.to_string()));
    dict.remove("Decode");
}

struct ColorSpace {
    components: usize,
    indexed: bool,
    /// Decoded values that make the darkest colour of this space.
    black: Vec<f64>,
    /// The range a sample maps onto when there is no `/Decode`.
    ranges: Vec<(f64, f64)>,
}

fn color_space(document: &PdfDocument, dict: &Dictionary) -> Option<ColorSpace> {
    let object = dict.get("ColorSpace").or_else(|| dict.get("CS"))?;
    space_of(document, document.resolve(object))
}

fn space_of(document: &PdfDocument, object: &Object) -> Option<ColorSpace> {
    let plain = |components: usize, black: Vec<f64>| ColorSpace {
        components,
        indexed: false,
        black,
        ranges: vec![(0.0, 1.0); components],
    };
    let (family, rest): (&str, &[Object]) = match object {
        Object::Name(name) => (name.as_str(), &[]),
        Object::Array(items) => (items.first().and_then(Object::as_name)?, &items[1..]),
        _ => return None,
    };
    Some(match family {
        "DeviceGray" | "G" | "CalGray" => plain(1, vec![0.0]),
        "DeviceRGB" | "RGB" | "CalRGB" => plain(3, vec![0.0; 3]),
        "DeviceCMYK" | "CMYK" => plain(4, vec![0.0, 0.0, 0.0, 1.0]),
        "ICCBased" => {
            let profile = rest.first().map(|value| document.resolve(value))?.as_dict()?;
            let count = profile.get("N").map(|value| document.resolve(value)).and_then(Object::as_i64)? as usize;
            if count == 4 {
                plain(4, vec![0.0, 0.0, 0.0, 1.0])
            } else {
                plain(count, vec![0.0; count])
            }
        }
        "Lab" => {
            let range = rest
                .first()
                .map(|value| document.resolve(value))
                .and_then(Object::as_dict)
                .and_then(|params| params.get("Range"))
                .map(|value| document.resolve(value))
                .and_then(Object::as_array)
                .map(|values| values.iter().filter_map(|value| document.resolve(value).as_f64()).collect::<Vec<_>>())
                .filter(|values| values.len() == 4)
                .unwrap_or_else(|| vec![-100.0, 100.0, -100.0, 100.0]);
            ColorSpace {
                components: 3,
                indexed: false,
                black: vec![0.0, 0.0, 0.0],
                ranges: vec![(0.0, 100.0), (range[0], range[1]), (range[2], range[3])],
            }
        }
        "Separation" => plain(1, vec![1.0]),
        "DeviceN" => {
            let count = rest.first().map(|value| document.resolve(value)).and_then(Object::as_array)?.len();
            plain(count, vec![1.0; count])
        }
        "Indexed" | "I" => {
            let base = space_of(document, document.resolve(rest.first()?))?;
            let high = rest.get(1).map(|value| document.resolve(value)).and_then(Object::as_i64)?.max(0) as usize;
            let table = match rest.get(2).map(|value| document.resolve(value)) {
                Some(Object::String(bytes, _)) => bytes.clone(),
                Some(Object::Stream(_)) => document.stream_data(rest.get(2)?)?,
                _ => Vec::new(),
            };
            let darkest = (0..=high)
                .filter_map(|index| {
                    let entry = table.get(index * base.components..(index + 1) * base.components)?;
                    let lightness: f64 = match base.components {
                        1 => f64::from(entry[0]),
                        3 => entry.iter().map(|value| f64::from(*value)).sum(),
                        4 => 255.0 * 4.0 - entry.iter().map(|value| f64::from(*value)).sum::<f64>(),
                        _ => return None,
                    };
                    Some((index, lightness))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(0, |(index, _)| index);
            ColorSpace {
                components: 1,
                indexed: true,
                black: vec![darkest as f64],
                ranges: Vec::new(),
            }
        }
        _ => return None,
    })
}

/// The sample values `fill` writes, after `/Decode`.
fn fill_values(document: &PdfDocument, dict: &Dictionary, samples: &Samples, fill: Fill) -> Vec<u32> {
    // Fax and JBIG2 come back a byte per pixel, but their file samples, and
    // so their `/Decode`, are one bit.
    let (bits, scale) = match samples.source {
        Source::Bilevel => (1u8, 255u32),
        _ => (samples.bits, 1),
    };
    let max = ((1u64 << bits) - 1) as f64;
    let (wanted, ranges): (Vec<f64>, Vec<(f64, f64)>) = match (fill, &samples.source) {
        (Fill::Opaque, _) => (vec![1.0], vec![(0.0, 1.0)]),
        (Fill::Paint, _) => (vec![0.0], vec![(0.0, 1.0)]),
        (Fill::Black, Source::Jpx { space }) => match *space {
            "DeviceCMYK" => (vec![0.0, 0.0, 0.0, 1.0], vec![(0.0, 1.0); 4]),
            _ => (vec![0.0; samples.components], vec![(0.0, 1.0); samples.components]),
        },
        (Fill::Black, _) => match color_space(document, dict).filter(|space| space.components == samples.components) {
            // A palette's samples are its indices: without a `/Decode` the
            // darkest entry's index is the sample itself.
            Some(space) if space.indexed => (space.black, vec![(0.0, max)]),
            Some(space) => (space.black, space.ranges),
            None if samples.components == 4 => (vec![0.0, 0.0, 0.0, 1.0], vec![(0.0, 1.0); 4]),
            None => (vec![0.0; samples.components], vec![(0.0, 1.0); samples.components]),
        },
    };
    let decode: Option<Vec<f64>> = match samples.source {
        Source::Jpx { .. } => None,
        _ => dict
            .get("Decode")
            .or_else(|| dict.get("D"))
            .map(|value| document.resolve(value))
            .and_then(Object::as_array)
            .map(|values| values.iter().filter_map(|value| document.resolve(value).as_f64()).collect())
            .filter(|values: &Vec<f64>| values.len() >= 2 * wanted.len()),
    };
    wanted
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let (low, high) = match &decode {
                Some(values) => (values[2 * index], values[2 * index + 1]),
                None => ranges.get(index).copied().unwrap_or((0.0, 1.0)),
            };
            let sample = if (high - low).abs() < f64::EPSILON {
                0.0
            } else {
                ((value - low) / (high - low) * max).round().clamp(0.0, max)
            };
            sample as u32 * scale
        })
        .collect()
}

fn bool_key(document: &PdfDocument, dict: &Dictionary, keys: &[&str]) -> bool {
    keys.iter()
        .find_map(|key| dict.get(key))
        .map(|value| document.resolve(value))
        .is_some_and(|value| matches!(value, Object::Boolean(true)))
}

fn unreadable(why: &str) -> CoreError {
    CoreError::Encode(format!("a picture under the box can't be cut ({why}); draw the box over the whole picture"))
}

/// The quality a JPEG was saved at, estimated from its luminance table the way
/// the reference encoder derives the table from the quality.
fn jpeg_quality(jpeg: &[u8]) -> u8 {
    const STANDARD: [u16; 64] = [
        16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69,
        56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81,
        104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
    ];
    let standard: f64 = STANDARD.iter().map(|value| f64::from(*value)).sum();
    let mut at = 2;
    while at + 4 <= jpeg.len() && jpeg[at] == 0xFF {
        let marker = jpeg[at + 1];
        let length = usize::from(u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]));
        if marker == 0xDA || length < 2 {
            break;
        }
        if marker == 0xDB {
            let mut table = at + 4;
            let end = (at + 2 + length).min(jpeg.len());
            while table < end {
                let precision = jpeg[table] >> 4;
                let number = jpeg[table] & 0x0F;
                let size = if precision == 0 { 64 } else { 128 };
                let Some(values) = jpeg.get(table + 1..table + 1 + size) else {
                    break;
                };
                if number == 0 {
                    let sum: f64 = if precision == 0 {
                        values.iter().map(|value| f64::from(*value)).sum()
                    } else {
                        values.chunks(2).map(|pair| f64::from(u16::from_be_bytes([pair[0], pair[1]]))).sum()
                    };
                    let scale = sum / standard * 100.0;
                    let quality = if scale <= 100.0 { (200.0 - scale) / 2.0 } else { 5000.0 / scale };
                    return quality.round().clamp(30.0, 98.0) as u8;
                }
                table += 1 + size;
            }
        }
        at += 2 + length;
    }
    90
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_of_a_tilted_box_are_clipped_to_their_strip() {
        let diamond = [(5.0, 0.0), (10.0, 5.0), (5.0, 10.0), (0.0, 5.0)];
        let strip = clip_rows(&diamond, 0.0, 1.0);
        let right = strip.iter().map(|point| point.0).fold(f64::NEG_INFINITY, f64::max);
        let left = strip.iter().map(|point| point.0).fold(f64::INFINITY, f64::min);
        assert!((left - 4.0).abs() < 1e-3 && (right - 6.0).abs() < 1e-3, "{strip:?}");
    }

    #[test]
    fn samples_narrower_than_a_byte_are_set_in_place() {
        let mut samples = Samples {
            width: 5,
            height: 1,
            components: 1,
            bits: 2,
            data: vec![0b1111_1111, 0b1100_0000],
            source: Source::Plain,
        };
        samples.set(1, 0, &[0]);
        samples.set(4, 0, &[1]);
        assert_eq!(samples.data, vec![0b1100_1111, 0b0100_0000]);
    }
}
