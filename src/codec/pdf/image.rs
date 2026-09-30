//! Image validation and normalisation for user-created PDF canvas objects.
//!
//! JPEG bytes can be embedded without touching their compressed samples. PNG
//! scanlines are decoded so alpha can become a PDF soft mask and then deflated
//! again. Unsupported variants are refused before they enter undo history;
//! silently flattening animation, colour depth, or malformed pixels would make
//! the eventual PDF look different from the image the user selected.

use std::io::Write;
use std::sync::Arc;

use flate2::write::ZlibEncoder;
use flate2::Compression;

use super::filter::inflate_zlib_strict_limited;
use super::object::Dictionary;
use crate::core::error::{CoreError, Result};

const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;
const MAX_JPEG_PIXELS: usize = 64_000_000;
const MAX_PNG_PIXELS: usize = 16_000_000;
const MAX_DECODED_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CanvasImageColorSpace {
    Gray,
    Rgb,
    Cmyk,
}

impl CanvasImageColorSpace {
    pub(crate) fn pdf_name(self) -> &'static str {
        match self {
            Self::Gray => "DeviceGray",
            Self::Rgb => "DeviceRGB",
            Self::Cmyk => "DeviceCMYK",
        }
    }

    pub(crate) fn channels(self) -> usize {
        match self {
            Self::Gray => 1,
            Self::Rgb => 3,
            Self::Cmyk => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CanvasImageFilter {
    Dct,
    Flate,
}

impl CanvasImageFilter {
    pub(crate) fn pdf_name(self) -> &'static str {
        match self {
            Self::Dct => "DCTDecode",
            Self::Flate => "FlateDecode",
        }
    }
}

/// What a picture says its colours mean.
///
/// A photograph from a phone and a screenshot both carry this, and dropping it
/// is not a neutral act: the same bytes drawn as raw device colour come out
/// visibly different, usually flatter and cooler, from the same bytes drawn
/// through the profile they were written with. PDF can say all of it, so the
/// engine keeps it rather than refusing the picture or quietly discarding what
/// it knows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CanvasImageProfile {
    /// The file's own ICC profile, written out as `/ICCBased`. Exact.
    Icc(Arc<[u8]>),
    /// Calibrated colour a PNG describes in pieces: `gAMA`, `cHRM`, `sRGB`:
    /// written out as `/CalRGB` or `/CalGray`. `white` and `matrix` are the
    /// CIE XYZ values PDF asks for; `matrix` is `None` for grey.
    Calibrated {
        gamma: [f64; 3],
        white: [f64; 3],
        matrix: Option<[f64; 9]>,
    },
}

/// How a picture is turned upright, as EXIF numbers it (1 through 8).
///
/// A phone writes the sensor's own pixels and a tag saying which way up the
/// camera was. Re-encoding the pixels to match would throw away JPEG quality
/// for nothing, so the tag travels to the placement instead and the page draws
/// the picture through it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CanvasImageOrientation(pub(crate) u16);

impl Default for CanvasImageOrientation {
    fn default() -> Self {
        Self::UPRIGHT
    }
}

impl CanvasImageOrientation {
    pub(crate) const UPRIGHT: Self = Self(1);

    pub(crate) fn is_upright(self) -> bool {
        self.0 == 1
    }

    /// Whether the picture's width and height swap when it is turned upright.
    ///
    /// A phone photograph taken in portrait is *stored* landscape: the sensor
    /// is always the same way round, with a tag saying to turn it. Anything
    /// sizing a page or a box to fit the picture has to ask this first, or it
    /// fits the shape the file happens to store rather than the shape a person
    /// would see.
    pub(crate) fn turns_sideways(self) -> bool {
        matches!(self.0, 5..=8)
    }

    /// The size a picture appears at once it has been turned upright.
    pub(crate) fn upright_size(self, width: u32, height: u32) -> (u32, u32) {
        if self.turns_sideways() {
            (height, width)
        } else {
            (width, height)
        }
    }

    /// The matrix that draws a picture the right way up inside the unit square
    /// a PDF image is placed in: `[a b c d e f]`.
    pub(crate) fn matrix(self) -> [f64; 6] {
        match self.0 {
            2 => [-1.0, 0.0, 0.0, 1.0, 1.0, 0.0],
            3 => [-1.0, 0.0, 0.0, -1.0, 1.0, 1.0],
            4 => [1.0, 0.0, 0.0, -1.0, 0.0, 1.0],
            5 => [0.0, 1.0, 1.0, 0.0, 0.0, 0.0],
            6 => [0.0, 1.0, -1.0, 0.0, 1.0, 0.0],
            7 => [0.0, -1.0, -1.0, 0.0, 1.0, 1.0],
            8 => [0.0, -1.0, 1.0, 0.0, 0.0, 1.0],
            _ => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CanvasImage {
    pub(crate) format: &'static str,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) bits_per_component: u8,
    pub(crate) color_space: CanvasImageColorSpace,
    pub(crate) filter: CanvasImageFilter,
    pub(crate) data: Arc<[u8]>,
    pub(crate) alpha: Option<Arc<[u8]>>,
    pub(crate) invert_components: bool,
    /// What the file says its colours mean, when it says anything.
    pub(crate) profile: Option<CanvasImageProfile>,
    /// Which way up the picture was taken.
    pub(crate) orientation: CanvasImageOrientation,
}

pub(crate) fn decode_canvas_image(bytes: &[u8]) -> Result<CanvasImage> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return Err(CoreError::Decode(format!(
            "an inserted image must contain between 1 byte and {MAX_IMAGE_BYTES} bytes"
        )));
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        return decode_jpeg(bytes);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return decode_png(bytes);
    }
    Err(CoreError::UnsupportedFormat(
        "PDF canvas images currently accept JPEG or non-interlaced PNG bytes; convert BMP, TIFF, HEIF, or animated images before inserting them"
            .to_string(),
    ))
}

/// A one-pixel RGB image used as a resolution-independent page background.
///
/// The PDF placement stretches this sample over the page. Keeping it as an
/// image means backgrounds use the same underlay/resource path as image
/// backgrounds and reopen as one selectable object, while the payload remains
/// only three compressed bytes.
pub(crate) fn solid_color_image(red: u8, green: u8, blue: u8) -> Result<CanvasImage> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&[red, green, blue]).map_err(|error| {
        CoreError::Encode(format!("could not compress a PDF page background: {error}"))
    })?;
    let data = encoder.finish().map_err(|error| {
        CoreError::Encode(format!("could not finish a PDF page background: {error}"))
    })?;
    Ok(CanvasImage {
        format: "solid-rgb",
        width: 1,
        height: 1,
        bits_per_component: 8,
        color_space: CanvasImageColorSpace::Rgb,
        filter: CanvasImageFilter::Flate,
        data: Arc::from(data),
        alpha: None,
        invert_components: false,
        profile: None,
        orientation: CanvasImageOrientation::UPRIGHT,
    })
}

fn decode_jpeg(bytes: &[u8]) -> Result<CanvasImage> {
    let mut cursor = 2usize;
    let mut dimensions = None;
    let mut adobe_transform = None;
    // An ICC profile larger than one marker segment is split across several,
    // each numbered; they are put back together in order.
    let mut icc_chunks: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut orientation = CanvasImageOrientation::UPRIGHT;
    let mut saw_scan = false;
    let mut scan_start = None;

    while cursor < bytes.len() {
        while cursor < bytes.len() && bytes[cursor] != 0xff {
            cursor += 1;
        }
        while cursor < bytes.len() && bytes[cursor] == 0xff {
            cursor += 1;
        }
        let Some(&marker) = bytes.get(cursor) else {
            break;
        };
        cursor += 1;
        if marker == 0xd9 {
            break;
        }
        if marker == 0x00 || marker == 0x01 || (0xd0..=0xd8).contains(&marker) {
            continue;
        }
        let length = read_be_u16(bytes, cursor)? as usize;
        if length < 2 {
            return Err(CoreError::Decode(
                "JPEG contains a segment shorter than its length field".to_string(),
            ));
        }
        let data_start = cursor.checked_add(2).ok_or_else(image_too_large)?;
        let data_end = cursor.checked_add(length).ok_or_else(image_too_large)?;
        let data = bytes
            .get(data_start..data_end)
            .ok_or_else(|| CoreError::Decode("JPEG ends inside a marker segment".to_string()))?;

        if matches!(marker, 0xc0..=0xc2) {
            if data.len() < 6 {
                return Err(CoreError::Decode(
                    "JPEG frame header is truncated".to_string(),
                ));
            }
            let precision = data[0];
            let height = u16::from_be_bytes([data[1], data[2]]) as u32;
            let width = u16::from_be_bytes([data[3], data[4]]) as u32;
            let components = data[5];
            if precision != 8 {
                return Err(CoreError::UnsupportedFormat(format!(
                    "PDF canvas JPEG insertion supports 8-bit samples, not {precision}-bit samples"
                )));
            }
            validate_dimensions(width, height, components as usize, MAX_JPEG_PIXELS)?;
            if !matches!(components, 1 | 3 | 4) {
                return Err(CoreError::UnsupportedFormat(format!(
                    "JPEG uses {components} colour components; only grayscale, RGB, and CMYK are supported"
                )));
            }
            dimensions = Some((width, height, components));
        } else if matches!(marker, 0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            return Err(CoreError::UnsupportedFormat(format!(
                "JPEG frame type 0x{marker:02X} cannot be embedded faithfully by the PDF canvas"
            )));
        } else if marker == 0xee && data.starts_with(b"Adobe") && data.len() >= 12 {
            adobe_transform = Some(data[11]);
        } else if marker == 0xe2 && data.starts_with(b"ICC_PROFILE\0") {
            // `ICC_PROFILE`, a NUL, a sequence number, a count, then bytes.
            let body = data.get(14..).unwrap_or_default();
            let sequence = *data.get(12).unwrap_or(&1);
            icc_chunks.push((sequence, body.to_vec()));
        } else if marker == 0xe1 && data.starts_with(b"Exif\0\0") {
            if let Some(read) = exif_orientation(data)? {
                orientation = CanvasImageOrientation(read);
            }
        } else if marker == 0xda {
            saw_scan = true;
            scan_start = Some(data_end);
            break;
        }
        cursor = data_end;
    }

    let (width, height, components) = dimensions
        .ok_or_else(|| CoreError::Decode("JPEG has no supported frame header".to_string()))?;
    if !saw_scan || !jpeg_has_terminal_eoi(bytes, scan_start.expect("scan start accompanies scan"))?
    {
        return Err(CoreError::Decode(
            "JPEG has no complete image scan".to_string(),
        ));
    }
    let color_space = match components {
        1 => CanvasImageColorSpace::Gray,
        3 => CanvasImageColorSpace::Rgb,
        4 => CanvasImageColorSpace::Cmyk,
        _ => unreachable!("component count was validated"),
    };
    Ok(CanvasImage {
        format: "jpeg",
        width,
        height,
        bits_per_component: 8,
        color_space,
        filter: CanvasImageFilter::Dct,
        data: Arc::from(bytes),
        alpha: None,
        invert_components: components == 4 && adobe_transform.is_some(),
        profile: icc_profile(&icc_chunks)?,
        orientation,
    })
}

/// Every ICC segment of a JPEG, in sequence order, as one profile.
///
/// A profile too short to carry its own header is not one: a truncated tail is
/// worse than none, because a reader would draw the picture through nonsense.
fn icc_profile(chunks: &[(u8, Vec<u8>)]) -> Result<Option<CanvasImageProfile>> {
    if chunks.is_empty() {
        return Ok(None);
    }
    let mut ordered: Vec<&(u8, Vec<u8>)> = chunks.iter().collect();
    ordered.sort_by_key(|(sequence, _)| *sequence);
    let mut profile = Vec::new();
    for (_, body) in ordered {
        profile.extend_from_slice(body);
    }
    if profile.len() < 132 {
        return Err(CoreError::Decode(
            "JPEG carries an ICC colour profile too short to be one".to_string(),
        ));
    }
    Ok(Some(CanvasImageProfile::Icc(Arc::from(profile))))
}

/// The orientation in a bare TIFF header, as a PNG `eXIf` chunk holds it.
fn exif_orientation_in(tiff: &[u8]) -> Result<Option<u16>> {
    let mut segment = vec![0u8; 6];
    segment.extend_from_slice(tiff);
    exif_orientation(&segment)
}

fn exif_orientation(segment: &[u8]) -> Result<Option<u16>> {
    let tiff = segment
        .get(6..)
        .ok_or_else(|| CoreError::Decode("JPEG EXIF metadata is truncated".to_string()))?;
    let little_endian = match tiff.get(..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => {
            return Err(CoreError::Decode(
                "JPEG EXIF metadata has an invalid byte order".to_string(),
            ));
        }
    };
    let read_u16 = |slice: &[u8]| -> Option<u16> {
        let bytes: [u8; 2] = slice.get(..2)?.try_into().ok()?;
        Some(if little_endian {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    };
    let read_u32 = |slice: &[u8]| -> Option<u32> {
        let bytes: [u8; 4] = slice.get(..4)?.try_into().ok()?;
        Some(if little_endian {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    };
    if read_u16(tiff.get(2..).unwrap_or_default()) != Some(42) {
        return Err(CoreError::Decode(
            "JPEG EXIF metadata has an invalid TIFF header".to_string(),
        ));
    }
    let ifd_offset = read_u32(tiff.get(4..).unwrap_or_default())
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| CoreError::Decode("JPEG EXIF directory offset is invalid".to_string()))?;
    let entry_count = read_u16(tiff.get(ifd_offset..).unwrap_or_default())
        .map(usize::from)
        .ok_or_else(|| CoreError::Decode("JPEG EXIF directory is truncated".to_string()))?;
    let entries_start = ifd_offset.checked_add(2).ok_or_else(image_too_large)?;
    for index in 0..entry_count {
        let start = entries_start
            .checked_add(index.checked_mul(12).ok_or_else(image_too_large)?)
            .ok_or_else(image_too_large)?;
        let entry = tiff.get(start..start + 12).ok_or_else(|| {
            CoreError::Decode("JPEG EXIF directory entry is truncated".to_string())
        })?;
        if read_u16(entry) != Some(0x0112) {
            continue;
        }
        if read_u16(&entry[2..]) != Some(3) || read_u32(&entry[4..]) != Some(1) {
            return Err(CoreError::Decode(
                "JPEG EXIF orientation has an invalid type or count".to_string(),
            ));
        }
        return read_u16(&entry[8..])
            .map(Some)
            .ok_or_else(|| CoreError::Decode("JPEG EXIF orientation is truncated".to_string()));
    }
    Ok(None)
}

fn jpeg_has_terminal_eoi(bytes: &[u8], mut cursor: usize) -> Result<bool> {
    while cursor < bytes.len() {
        if bytes[cursor] != 0xff {
            cursor += 1;
            continue;
        }
        while bytes.get(cursor) == Some(&0xff) {
            cursor += 1;
        }
        let Some(&marker) = bytes.get(cursor) else {
            return Ok(false);
        };
        cursor += 1;
        match marker {
            0x00 | 0xd0..=0xd7 => continue,
            0xd9 => {
                return Ok(bytes[cursor..]
                    .iter()
                    .all(|byte| byte.is_ascii_whitespace()));
            }
            0x01 | 0xd8 => continue,
            _ => {
                let length = read_be_u16(bytes, cursor)? as usize;
                if length < 2 {
                    return Err(CoreError::Decode(
                        "JPEG contains a marker shorter than its length field".to_string(),
                    ));
                }
                cursor = cursor.checked_add(length).ok_or_else(image_too_large)?;
                if cursor > bytes.len() {
                    return Err(CoreError::Decode(
                        "JPEG ends inside a marker following its image scan".to_string(),
                    ));
                }
            }
        }
    }
    Ok(false)
}

/// sRGB's own white point and primaries, as PDF wants them.
///
/// A file that says `sRGB` and nothing else is saying exactly this, so it is
/// written out rather than approximated or dropped.
const SRGB_WHITE: [f64; 3] = [0.9505, 1.0, 1.089];
const SRGB_MATRIX: [f64; 9] = [
    0.4124, 0.2126, 0.0193, 0.3576, 0.7152, 0.1192, 0.1805, 0.0722, 0.9505,
];
const SRGB_GAMMA: [f64; 3] = [2.2, 2.2, 2.2];

#[derive(Default)]
struct PngColor {
    /// `iCCP`: the file's own profile, still deflated.
    icc: Option<Vec<u8>>,
    /// `sRGB`: the file says it is sRGB, whatever else it carries.
    srgb: bool,
    /// `gAMA`: the encoding gamma, in hundred-thousandths.
    gama: Option<u32>,
    /// `cHRM`: white point and primaries, in hundred-thousandths.
    chrm: Option<[u32; 8]>,
}

#[derive(Default)]
struct PngChunks {
    header: Option<[u8; 13]>,
    palette: Option<Vec<u8>>,
    transparency: Option<Vec<u8>>,
    compressed: Vec<u8>,
    saw_data: bool,
    saw_end: bool,
    color: PngColor,
    orientation: CanvasImageOrientation,
}

impl PngColor {
    /// What the chunks add up to: the file's own profile if it embeds one,
    /// else the calibration it describes in pieces, else nothing, which means
    /// device colour, as before.
    ///
    /// `grey` decides whether the answer can carry primaries at all: PDF's
    /// `/CalGray` has a white point and a gamma and no matrix.
    fn profile(&self, grey: bool) -> Result<Option<CanvasImageProfile>> {
        if let Some(deflated) = &self.icc {
            // 16 MiB is far beyond any real profile and well short of a
            // decompression bomb.
            let profile =
                inflate_zlib_strict_limited(deflated, 16 * 1024 * 1024).map_err(|_| {
                    CoreError::Decode("PNG iCCP profile could not be decompressed".to_string())
                })?;
            if profile.len() < 132 {
                return Err(CoreError::Decode(
                    "PNG carries an ICC colour profile too short to be one".to_string(),
                ));
            }
            return Ok(Some(CanvasImageProfile::Icc(Arc::from(profile))));
        }
        if self.srgb {
            return Ok(Some(CanvasImageProfile::Calibrated {
                gamma: SRGB_GAMMA,
                white: SRGB_WHITE,
                matrix: (!grey).then_some(SRGB_MATRIX),
            }));
        }
        if self.gama.is_none() && self.chrm.is_none() {
            return Ok(None);
        }
        // PNG stores the *encoding* exponent; PDF wants the decoding one.
        let gamma = match self.gama {
            Some(value) if value > 0 => 100_000.0 / f64::from(value),
            _ => 2.2,
        };
        let (white, matrix) = match self.chrm {
            Some(values) => {
                let at = |index: usize| f64::from(values[index]) / 100_000.0;
                let white = xyz_of(at(0), at(1));
                let matrix = (!grey)
                    .then(|| rgb_matrix(white, [(at(2), at(3)), (at(4), at(5)), (at(6), at(7))]))
                    .transpose()?;
                (white, matrix)
            }
            None => (SRGB_WHITE, (!grey).then_some(SRGB_MATRIX)),
        };
        Ok(Some(CanvasImageProfile::Calibrated {
            gamma: [gamma, gamma, gamma],
            white,
            matrix,
        }))
    }
}

/// A chromaticity as CIE XYZ, normalised so Y is one.
fn xyz_of(x: f64, y: f64) -> [f64; 3] {
    if y.abs() < 1e-9 {
        return SRGB_WHITE;
    }
    [x / y, 1.0, (1.0 - x - y) / y]
}

/// The `/Matrix` a `/CalRGB` needs: each primary's CIE XYZ, scaled so that
/// full red, green and blue together come to the white point.
///
/// This is the standard derivation: the primaries as columns, solved against
/// the white point, not an approximation of it.
fn rgb_matrix(white: [f64; 3], primaries: [(f64, f64); 3]) -> Result<[f64; 9]> {
    let columns: Vec<[f64; 3]> = primaries.iter().map(|(x, y)| xyz_of(*x, *y)).collect();
    let m = [
        [columns[0][0], columns[1][0], columns[2][0]],
        [columns[0][1], columns[1][1], columns[2][1]],
        [columns[0][2], columns[1][2], columns[2][2]],
    ];
    let determinant = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if determinant.abs() < 1e-12 {
        return Err(CoreError::Decode(
            "PNG cHRM primaries do not describe a colour space".to_string(),
        ));
    }
    let cofactor = |row: usize, column: usize| {
        let rows: Vec<usize> = (0..3).filter(|value| *value != row).collect();
        let columns: Vec<usize> = (0..3).filter(|value| *value != column).collect();
        let minor = m[rows[0]][columns[0]] * m[rows[1]][columns[1]]
            - m[rows[0]][columns[1]] * m[rows[1]][columns[0]];
        if (row + column).is_multiple_of(2) {
            minor
        } else {
            -minor
        }
    };
    // The inverse is the transposed cofactors over the determinant, and the
    // scale factors are that inverse applied to the white point.
    let scale: Vec<f64> = (0..3)
        .map(|row| {
            (0..3)
                .map(|column| cofactor(column, row) / determinant * white[column])
                .sum::<f64>()
        })
        .collect();
    let mut out = [0.0f64; 9];
    for (index, column) in columns.iter().enumerate() {
        for axis in 0..3 {
            out[index * 3 + axis] = column[axis] * scale[index];
        }
    }
    Ok(out)
}

fn decode_png(bytes: &[u8]) -> Result<CanvasImage> {
    let chunks = parse_png_chunks(bytes)?;
    let header = chunks
        .header
        .ok_or_else(|| CoreError::Decode("PNG has no IHDR chunk".to_string()))?;
    let width = u32::from_be_bytes(header[0..4].try_into().expect("fixed header slice"));
    let height = u32::from_be_bytes(header[4..8].try_into().expect("fixed header slice"));
    let bit_depth = header[8];
    let color_type = header[9];
    if header[10] != 0 || header[11] != 0 {
        return Err(CoreError::UnsupportedFormat(
            "PNG uses an unknown compression or filter method".to_string(),
        ));
    }
    if header[12] != 0 {
        return Err(CoreError::UnsupportedFormat(
            "interlaced PNG images must be converted before inserting them into a PDF".to_string(),
        ));
    }
    let channels = match color_type {
        0 => 1usize,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => {
            return Err(CoreError::UnsupportedFormat(format!(
                "PNG colour type {color_type} is not defined"
            )))
        }
    };
    let valid_depth = match color_type {
        0 => matches!(bit_depth, 1 | 2 | 4 | 8),
        2 | 4 | 6 => bit_depth == 8,
        3 => matches!(bit_depth, 1 | 2 | 4 | 8),
        _ => false,
    };
    if !valid_depth {
        return Err(CoreError::UnsupportedFormat(format!(
            "PNG colour type {color_type} with {bit_depth}-bit samples cannot be inserted without changing its pixels"
        )));
    }
    validate_dimensions(width, height, channels, MAX_PNG_PIXELS)?;
    if color_type == 3 {
        let palette = chunks
            .palette
            .as_deref()
            .ok_or_else(|| CoreError::Decode("indexed PNG has no palette".to_string()))?;
        if palette.is_empty() || palette.len() % 3 != 0 || palette.len() > 768 {
            return Err(CoreError::Decode(
                "indexed PNG has an invalid palette".to_string(),
            ));
        }
    }
    if !chunks.saw_data || chunks.compressed.is_empty() {
        return Err(CoreError::Decode("PNG has no image data".to_string()));
    }

    let bits_per_row = (width as usize)
        .checked_mul(channels)
        .and_then(|value| value.checked_mul(bit_depth as usize))
        .ok_or_else(image_too_large)?;
    let row_bytes = bits_per_row.checked_add(7).ok_or_else(image_too_large)? / 8;
    let expected = row_bytes
        .checked_add(1)
        .and_then(|value| value.checked_mul(height as usize))
        .ok_or_else(image_too_large)?;
    if expected > MAX_DECODED_BYTES {
        return Err(image_too_large());
    }
    let decoded = inflate_zlib_strict_limited(&chunks.compressed, expected).map_err(|error| {
        CoreError::Decode(format!("PNG image data cannot be inflated: {error}"))
    })?;
    if decoded.len() != expected {
        return Err(CoreError::Decode(format!(
            "PNG image data expands to {} bytes; {expected} bytes were required",
            decoded.len()
        )));
    }
    let bytes_per_pixel = ((channels * bit_depth as usize)
        .checked_add(7)
        .ok_or_else(image_too_large)?
        / 8)
    .max(1);
    let rows = unfilter_png(&decoded, row_bytes, height as usize, bytes_per_pixel)?;
    drop(decoded);
    let (color_space, pixels, alpha) = expand_png_pixels(
        &rows,
        width as usize,
        height as usize,
        bit_depth,
        color_type,
        chunks.palette.as_deref(),
        chunks.transparency.as_deref(),
    )?;
    let expected_pixels = (width as usize)
        .checked_mul(height as usize)
        .and_then(|value| value.checked_mul(color_space.channels()))
        .ok_or_else(image_too_large)?;
    if pixels.len() != expected_pixels {
        return Err(CoreError::Decode(
            "PNG decoder produced an unexpected pixel count".to_string(),
        ));
    }
    drop(rows);
    let data = deflate(&pixels)?;
    drop(pixels);
    let alpha = alpha
        .map(|bytes| deflate(&bytes).map(Arc::from))
        .transpose()?;
    Ok(CanvasImage {
        format: "png",
        width,
        height,
        bits_per_component: 8,
        color_space,
        filter: CanvasImageFilter::Flate,
        data: Arc::from(data),
        alpha,
        invert_components: false,
        profile: chunks
            .color
            .profile(color_space == CanvasImageColorSpace::Gray)?,
        orientation: chunks.orientation,
    })
}

fn parse_png_chunks(bytes: &[u8]) -> Result<PngChunks> {
    let mut out = PngChunks::default();
    let mut cursor = 8usize;
    while cursor < bytes.len() {
        let length = read_be_u32(bytes, cursor)? as usize;
        let kind_start = cursor.checked_add(4).ok_or_else(image_too_large)?;
        let data_start = kind_start.checked_add(4).ok_or_else(image_too_large)?;
        let data_end = data_start.checked_add(length).ok_or_else(image_too_large)?;
        let crc_end = data_end.checked_add(4).ok_or_else(image_too_large)?;
        let kind: [u8; 4] = bytes
            .get(kind_start..data_start)
            .and_then(|value| value.try_into().ok())
            .ok_or_else(|| CoreError::Decode("PNG ends inside a chunk header".to_string()))?;
        let data = bytes
            .get(data_start..data_end)
            .ok_or_else(|| CoreError::Decode("PNG ends inside a chunk".to_string()))?;
        let stored_crc = read_be_u32(bytes, data_end)?;
        let mut crc_input = Vec::with_capacity(4 + data.len());
        crc_input.extend_from_slice(&kind);
        crc_input.extend_from_slice(data);
        if crc32(&crc_input) != stored_crc {
            return Err(CoreError::Decode(format!(
                "PNG chunk {} has a bad checksum",
                String::from_utf8_lossy(&kind)
            )));
        }
        match &kind {
            b"IHDR" => {
                if out.header.is_some() || cursor != 8 || data.len() != 13 {
                    return Err(CoreError::Decode(
                        "PNG has an invalid IHDR chunk".to_string(),
                    ));
                }
                out.header = Some(data.try_into().expect("IHDR length was checked"));
            }
            b"PLTE" => out.palette = Some(data.to_vec()),
            b"tRNS" => out.transparency = Some(data.to_vec()),
            b"IDAT" => {
                out.saw_data = true;
                let combined = out
                    .compressed
                    .len()
                    .checked_add(data.len())
                    .ok_or_else(image_too_large)?;
                if combined > MAX_IMAGE_BYTES {
                    return Err(image_too_large());
                }
                out.compressed.extend_from_slice(data);
            }
            b"IEND" => {
                if !data.is_empty() {
                    return Err(CoreError::Decode("PNG IEND chunk is not empty".to_string()));
                }
                out.saw_end = true;
                if bytes[crc_end..]
                    .iter()
                    .any(|byte| !byte.is_ascii_whitespace())
                {
                    return Err(CoreError::Decode(
                        "PNG contains non-whitespace bytes after IEND".to_string(),
                    ));
                }
                break;
            }
            b"acTL" | b"fcTL" | b"fdAT" => {
                return Err(CoreError::UnsupportedFormat(
                    "animated PNG cannot be inserted as a still image without losing frames"
                        .to_string(),
                ))
            }
            // Colour and orientation are kept, not dropped: see
            // `CanvasImageProfile`. Anything here that cannot be expressed in
            // PDF still refuses rather than changing the picture silently.
            b"iCCP" => {
                // A null-terminated name, one compression byte, then the
                // deflated profile.
                let start = data
                    .iter()
                    .position(|byte| *byte == 0)
                    .map(|at| at + 2)
                    .unwrap_or(data.len());
                if data.get(start.wrapping_sub(1)) != Some(&0) {
                    return Err(CoreError::UnsupportedFormat(
                        "PNG iCCP uses a compression method this build cannot read".to_string(),
                    ));
                }
                out.color.icc = Some(data[start.min(data.len())..].to_vec());
            }
            b"sRGB" => out.color.srgb = true,
            b"gAMA" => out.color.gama = Some(read_be_u32(data, 0)?),
            b"cHRM" => {
                if data.len() < 32 {
                    return Err(CoreError::Decode("PNG cHRM chunk is truncated".to_string()));
                }
                let mut values = [0u32; 8];
                for (index, value) in values.iter_mut().enumerate() {
                    *value = read_be_u32(data, index * 4)?;
                }
                out.color.chrm = Some(values);
            }
            b"eXIf" => {
                if let Some(orientation) = exif_orientation_in(data)? {
                    out.orientation = CanvasImageOrientation(orientation);
                }
            }
            b"cICP" | b"mDCV" | b"cLLI" => {
                return Err(CoreError::UnsupportedFormat(format!(
                    "PNG uses {} high-dynamic-range metadata that PDF cannot carry",
                    String::from_utf8_lossy(&kind)
                )))
            }
            _ if kind[0].is_ascii_uppercase() => {
                return Err(CoreError::UnsupportedFormat(format!(
                    "PNG uses an unsupported critical chunk {}",
                    String::from_utf8_lossy(&kind)
                )))
            }
            _ => {}
        }
        cursor = crc_end;
    }
    if !out.saw_end {
        return Err(CoreError::Decode("PNG has no IEND chunk".to_string()));
    }
    Ok(out)
}

fn unfilter_png(
    encoded: &[u8],
    row_bytes: usize,
    height: usize,
    bytes_per_pixel: usize,
) -> Result<Vec<u8>> {
    let mut out = vec![0u8; row_bytes.checked_mul(height).ok_or_else(image_too_large)?];
    for row_index in 0..height {
        let source_start = row_index * (row_bytes + 1);
        let filter = encoded[source_start];
        let source = &encoded[source_start + 1..source_start + 1 + row_bytes];
        let target_start = row_index * row_bytes;
        for column in 0..row_bytes {
            let left = if column >= bytes_per_pixel {
                out[target_start + column - bytes_per_pixel]
            } else {
                0
            };
            let up = if row_index > 0 {
                out[target_start + column - row_bytes]
            } else {
                0
            };
            let upper_left = if row_index > 0 && column >= bytes_per_pixel {
                out[target_start + column - row_bytes - bytes_per_pixel]
            } else {
                0
            };
            out[target_start + column] = match filter {
                0 => source[column],
                1 => source[column].wrapping_add(left),
                2 => source[column].wrapping_add(up),
                3 => source[column].wrapping_add(((left as u16 + up as u16) / 2) as u8),
                4 => source[column].wrapping_add(paeth(left, up, upper_left)),
                _ => {
                    return Err(CoreError::Decode(format!(
                        "PNG row {} uses unknown filter {filter}",
                        row_index + 1
                    )))
                }
            };
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn expand_png_pixels(
    rows: &[u8],
    width: usize,
    height: usize,
    bit_depth: u8,
    color_type: u8,
    palette: Option<&[u8]>,
    transparency: Option<&[u8]>,
) -> Result<(CanvasImageColorSpace, Vec<u8>, Option<Vec<u8>>)> {
    let source_channels = match color_type {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => unreachable!("colour type was validated"),
    };
    let row_bytes = (width * source_channels * bit_depth as usize).div_ceil(8);
    let output_space = if matches!(color_type, 0 | 4) {
        CanvasImageColorSpace::Gray
    } else {
        CanvasImageColorSpace::Rgb
    };
    let pixel_count = width.checked_mul(height).ok_or_else(image_too_large)?;
    let mut pixels = Vec::with_capacity(
        pixel_count
            .checked_mul(output_space.channels())
            .ok_or_else(image_too_large)?,
    );
    let mut alpha = Vec::with_capacity(pixel_count);
    let mut has_transparency = false;

    for row_index in 0..height {
        let row = &rows[row_index * row_bytes..(row_index + 1) * row_bytes];
        for x in 0..width {
            let (components, opacity): (Vec<u8>, u8) = match color_type {
                0 => {
                    let raw = sample(row, x, bit_depth);
                    let value = scale_sample(raw, bit_depth);
                    let transparent = transparency
                        .filter(|data| data.len() == 2)
                        .map(|data| u16::from_be_bytes([data[0], data[1]]) as u8)
                        .is_some_and(|key| key == raw);
                    (vec![value], if transparent { 0 } else { 255 })
                }
                2 => {
                    let base = x * 3;
                    let rgb = [row[base], row[base + 1], row[base + 2]];
                    let transparent =
                        transparency
                            .filter(|data| data.len() == 6)
                            .is_some_and(|data| {
                                rgb[0] == data[1] && rgb[1] == data[3] && rgb[2] == data[5]
                            });
                    (rgb.to_vec(), if transparent { 0 } else { 255 })
                }
                3 => {
                    let index = sample(row, x, bit_depth) as usize;
                    let palette = palette.expect("indexed palette was validated");
                    let base = index.checked_mul(3).ok_or_else(image_too_large)?;
                    let rgb = palette.get(base..base + 3).ok_or_else(|| {
                        CoreError::Decode(format!(
                            "PNG pixel uses palette index {index}, but the palette is shorter"
                        ))
                    })?;
                    let opacity = transparency
                        .and_then(|data| data.get(index))
                        .copied()
                        .unwrap_or(255);
                    (rgb.to_vec(), opacity)
                }
                4 => {
                    let base = x * 2;
                    (vec![row[base]], row[base + 1])
                }
                6 => {
                    let base = x * 4;
                    (row[base..base + 3].to_vec(), row[base + 3])
                }
                _ => unreachable!("colour type was validated"),
            };
            pixels.extend_from_slice(&components);
            alpha.push(opacity);
            has_transparency |= opacity != 255;
        }
    }
    Ok((output_space, pixels, has_transparency.then_some(alpha)))
}

fn sample(row: &[u8], index: usize, bit_depth: u8) -> u8 {
    if bit_depth == 8 {
        return row[index];
    }
    let samples_per_byte = 8 / bit_depth as usize;
    let shift = (samples_per_byte - 1 - index % samples_per_byte) * bit_depth as usize;
    (row[index / samples_per_byte] >> shift) & ((1u8 << bit_depth) - 1)
}

fn scale_sample(value: u8, bit_depth: u8) -> u8 {
    if bit_depth == 8 {
        value
    } else {
        let maximum = (1u16 << bit_depth) - 1;
        ((value as u16 * 255 + maximum / 2) / maximum) as u8
    }
}

fn deflate(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(bytes)
        .map_err(|error| CoreError::Encode(format!("image compression failed: {error}")))?;
    encoder
        .finish()
        .map_err(|error| CoreError::Encode(format!("image compression failed: {error}")))
}

fn validate_dimensions(width: u32, height: u32, channels: usize, max_pixels: usize) -> Result<()> {
    if width == 0 || height == 0 {
        return Err(CoreError::Decode(
            "image width and height must be non-zero".to_string(),
        ));
    }
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(image_too_large)?;
    if pixels > max_pixels
        || pixels
            .checked_mul(channels)
            .is_none_or(|bytes| bytes > MAX_DECODED_BYTES)
    {
        return Err(image_too_large());
    }
    Ok(())
}

fn paeth(left: u8, up: u8, upper_left: u8) -> u8 {
    let left = left as i32;
    let up = up as i32;
    let upper_left = upper_left as i32;
    let estimate = left + up - upper_left;
    let left_distance = (estimate - left).abs();
    let up_distance = (estimate - up).abs();
    let corner_distance = (estimate - upper_left).abs();
    if left_distance <= up_distance && left_distance <= corner_distance {
        left as u8
    } else if up_distance <= corner_distance {
        up as u8
    } else {
        upper_left as u8
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn read_be_u16(bytes: &[u8], at: usize) -> Result<u16> {
    bytes
        .get(at..at + 2)
        .and_then(|value| value.try_into().ok())
        .map(u16::from_be_bytes)
        .ok_or_else(|| CoreError::Decode("image ends inside a length field".to_string()))
}

fn read_be_u32(bytes: &[u8], at: usize) -> Result<u32> {
    bytes
        .get(at..at + 4)
        .and_then(|value| value.try_into().ok())
        .map(u32::from_be_bytes)
        .ok_or_else(|| CoreError::Decode("image ends inside a length field".to_string()))
}

fn image_too_large() -> CoreError {
    CoreError::Decode(
        "image dimensions or decoded data are too large for a mobile PDF canvas".to_string(),
    )
}

/// An image XObject that came with the file, as bytes a UI can decode.
///
/// Separate from [`preview_bytes`], which serves images Titan itself inserted
/// and still holds decoded. Anything already in the document has to be read
/// back out of its stream, because the canvas keeps geometry rather than
/// pixels: holding every image of every open PDF in memory to serve the
/// occasional thumbnail is the wrong trade.
pub(crate) fn xobject_preview_bytes(
    dict: &Dictionary,
    decoded: &crate::codec::pdf::filter::Decoded,
    document: &crate::codec::pdf::document::PdfDocument,
) -> Result<(&'static str, Vec<u8>, u32, u32)> {
    match xobject_picture(dict, decoded, document)? {
        XObjectPicture::Jpeg {
            data,
            width,
            height,
        } => Ok(("jpeg", data, width, height)),
        XObjectPicture::Samples(image) => {
            let (format, bytes) = preview_bytes(&image)?;
            Ok((format, bytes, image.width, image.height))
        }
    }
}

/// The same image as 8-bit RGB samples, row by row from the top: what a scan's
/// paper and ink are read from.
pub(crate) fn xobject_rgb(
    dict: &Dictionary,
    decoded: &crate::codec::pdf::filter::Decoded,
    document: &crate::codec::pdf::document::PdfDocument,
) -> Result<(u32, u32, Vec<u8>)> {
    match xobject_picture(dict, decoded, document)? {
        XObjectPicture::Jpeg { data, .. } => jpeg_rgb(&data),
        XObjectPicture::Samples(image) => canvas_image_rgb(&image),
    }
}

/// An image XObject read back out of its file: the JPEG it is stored as, or its
/// samples. One reading, so a preview and a sample of the same image cannot
/// disagree about what the image is.
enum XObjectPicture {
    Jpeg {
        data: Vec<u8>,
        width: u32,
        height: u32,
    },
    Samples(CanvasImage),
}

fn xobject_picture(
    dict: &Dictionary,
    decoded: &crate::codec::pdf::filter::Decoded,
    document: &crate::codec::pdf::document::PdfDocument,
) -> Result<XObjectPicture> {
    let number = |key: &str| -> Option<f64> {
        dict.get(key)
            .map(|value| document.resolve(value))
            .and_then(|value| value.as_f64())
    };
    let width = number("Width").or_else(|| number("W")).unwrap_or(0.0) as u32;
    let height = number("Height").or_else(|| number("H")).unwrap_or(0.0) as u32;
    if width == 0 || height == 0 {
        return Err(CoreError::Decode(
            "this image declares no width or height".to_string(),
        ));
    }

    // A DCT stream is already a JPEG. Handing it over untouched is both
    // lossless and free.
    match decoded.image_filter.as_deref() {
        Some("DCTDecode") | Some("DCT") => {
            return Ok(XObjectPicture::Jpeg {
                data: decoded.data.clone(),
                width,
                height,
            })
        }
        Some(other) => {
            return Err(CoreError::Decode(format!(
                "this image uses {other}, which Titan cannot turn into a preview; render the page instead"
            )))
        }
        None => {}
    }

    let bits = number("BitsPerComponent")
        .or_else(|| number("BPC"))
        .unwrap_or(8.0) as u8;
    if bits != 8 {
        return Err(CoreError::Decode(format!(
            "this image stores {bits} bits per component; only 8 can be previewed without resampling"
        )));
    }
    let space = dict
        .get("ColorSpace")
        .or_else(|| dict.get("CS"))
        .map(|value| document.resolve(value))
        .and_then(|value| value.as_name().map(str::to_string));
    let color_space = match space.as_deref() {
        Some("DeviceGray") | Some("G") | Some("CalGray") => CanvasImageColorSpace::Gray,
        Some("DeviceRGB") | Some("RGB") | Some("CalRGB") => CanvasImageColorSpace::Rgb,
        Some("DeviceCMYK") | Some("CMYK") => CanvasImageColorSpace::Cmyk,
        other => {
            return Err(CoreError::Decode(format!(
                "this image uses the {} colour space, which needs the page rendered rather than the image extracted",
                other.unwrap_or("indexed or unnamed")
            )))
        }
    };

    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(image_too_large)?;
    if pixel_count > MAX_PNG_PIXELS {
        return Err(CoreError::Decode(format!(
            "this image is {width} by {height} pixels, larger than the {MAX_PNG_PIXELS}-pixel preview limit"
        )));
    }
    let image = CanvasImage {
        format: "png",
        width,
        height,
        bits_per_component: 8,
        color_space,
        filter: CanvasImageFilter::Flate,
        data: Arc::from(deflate(&decoded.data)?),
        alpha: None,
        invert_components: false,
        profile: None,
        orientation: CanvasImageOrientation::UPRIGHT,
    };
    Ok(XObjectPicture::Samples(image))
}

/// An image's pixels as 8-bit RGB, row by row from the top.
pub(crate) fn canvas_image_rgb(image: &CanvasImage) -> Result<(u32, u32, Vec<u8>)> {
    if image.filter == CanvasImageFilter::Dct {
        return jpeg_rgb(&image.data);
    }
    let pixel_count = (image.width as usize)
        .checked_mul(image.height as usize)
        .ok_or_else(image_too_large)?;
    if pixel_count > MAX_PNG_PIXELS {
        return Err(CoreError::Decode(format!(
            "this image is {} by {} pixels, larger than the {MAX_PNG_PIXELS}-pixel limit",
            image.width, image.height
        )));
    }
    let channels = image.color_space.channels();
    let samples = inflate_zlib_strict_limited(
        &image.data,
        pixel_count
            .checked_mul(channels)
            .ok_or_else(image_too_large)?,
    )?;
    if samples.len() < pixel_count * channels {
        return Err(CoreError::Decode(
            "this image holds fewer samples than its width and height require".to_string(),
        ));
    }
    let mut rgb = Vec::with_capacity(pixel_count * 3);
    for index in 0..pixel_count {
        let at = index * channels;
        let pixel = match image.color_space {
            CanvasImageColorSpace::Gray => [samples[at]; 3],
            CanvasImageColorSpace::Rgb => [samples[at], samples[at + 1], samples[at + 2]],
            CanvasImageColorSpace::Cmyk => {
                let read = |offset: usize| {
                    let value = samples[at + offset];
                    if image.invert_components {
                        255 - value
                    } else {
                        value
                    }
                };
                let black = read(3);
                let combine =
                    |ink: u8| (((255 - ink) as u32 * (255 - black) as u32) / 255).min(255) as u8;
                [combine(read(0)), combine(read(1)), combine(read(2))]
            }
        };
        rgb.extend_from_slice(&pixel);
    }
    Ok((image.width, image.height, rgb))
}

fn jpeg_rgb(data: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    let decoded = ::image::load_from_memory_with_format(data, ::image::ImageFormat::Jpeg)
        .map_err(|error| CoreError::Decode(format!("this JPEG could not be decoded: {error}")))?
        .to_rgb8();
    Ok((decoded.width(), decoded.height(), decoded.into_raw()))
}

/// The embedded image, in bytes a UI can hand straight to an image decoder.
///
/// Returns the format name and the bytes. A DCT image is already a JPEG, so
/// its own bytes are returned untouched: re-encoding a photograph to show a
/// thumbnail of it would cost time and quality for nothing. Anything stored as
/// Flate samples is expanded and written as a PNG, which is the only lossless
/// container both platforms decode natively.
///
/// Deliberately **not** downscaled here. Both Android and iOS decode straight
/// to a requested size, so sending full bytes and letting the platform sample
/// them is cheaper than decoding twice; the element already reports the
/// natural pixel size so a caller can ask for the size it wants.
pub(crate) fn preview_bytes(image: &CanvasImage) -> Result<(&'static str, Vec<u8>)> {
    if image.filter == CanvasImageFilter::Dct {
        return Ok(("jpeg", image.data.to_vec()));
    }

    let pixel_count = (image.width as usize)
        .checked_mul(image.height as usize)
        .ok_or_else(image_too_large)?;
    if pixel_count > MAX_PNG_PIXELS {
        return Err(CoreError::Decode(format!(
            "this image is {} by {} pixels, larger than the {MAX_PNG_PIXELS}-pixel preview limit",
            image.width, image.height
        )));
    }
    let channels = image.color_space.channels();
    let samples = crate::codec::pdf::filter::inflate_zlib_strict_limited(
        &image.data,
        pixel_count
            .checked_mul(channels)
            .ok_or_else(image_too_large)?,
    )?;
    if samples.len() < pixel_count * channels {
        return Err(CoreError::Decode(
            "this image holds fewer samples than its width and height require".to_string(),
        ));
    }
    let alpha = image
        .alpha
        .as_ref()
        .map(|bytes| inflate_zlib_strict_limited(bytes, pixel_count))
        .transpose()?
        .filter(|bytes| bytes.len() >= pixel_count);

    let color_type: u8 = if alpha.is_some() { 6 } else { 2 };
    let out_channels = if alpha.is_some() { 4 } else { 3 };
    let mut raw =
        Vec::with_capacity((image.width as usize * out_channels + 1) * image.height as usize);
    for y in 0..image.height as usize {
        raw.push(0);
        for x in 0..image.width as usize {
            let index = y * image.width as usize + x;
            let at = index * channels;
            let (red, green, blue) = match image.color_space {
                CanvasImageColorSpace::Gray => (samples[at], samples[at], samples[at]),
                CanvasImageColorSpace::Rgb => (samples[at], samples[at + 1], samples[at + 2]),
                CanvasImageColorSpace::Cmyk => {
                    // Adobe CMYK JPEGs store inverted ink; the flag says which.
                    let read = |offset: usize| {
                        let value = samples[at + offset];
                        if image.invert_components {
                            255 - value
                        } else {
                            value
                        }
                    };
                    let (cyan, magenta, yellow, black) = (read(0), read(1), read(2), read(3));
                    let combine = |ink: u8| {
                        (((255 - ink) as u32 * (255 - black) as u32) / 255).min(255) as u8
                    };
                    (combine(cyan), combine(magenta), combine(yellow))
                }
            };
            raw.extend_from_slice(&[red, green, blue]);
            if let Some(alpha) = &alpha {
                raw.push(alpha[index]);
            }
        }
    }

    let compressed = deflate(&raw)?;
    fn chunk(kind: &[u8; 4], data: &[u8], out: &mut Vec<u8>) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc = kind.to_vec();
        crc.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc).to_be_bytes());
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = image.width.to_be_bytes().to_vec();
    header.extend_from_slice(&image.height.to_be_bytes());
    header.extend_from_slice(&[8, color_type, 0, 0, 0]);
    chunk(b"IHDR", &header, &mut out);
    chunk(b"IDAT", &compressed, &mut out);
    chunk(b"IEND", &[], &mut out);
    Ok(("png", out))
}

/// A 2x1 RGBA PNG, for tests elsewhere in the crate that need bytes this
/// module will accept rather than a picture of anything.
#[cfg(test)]
pub(crate) fn rgba_png() -> Vec<u8> {
    fn chunk(kind: &[u8; 4], data: &[u8], out: &mut Vec<u8>) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc = kind.to_vec();
        crc.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc).to_be_bytes());
    }

    let mut compressed = ZlibEncoder::new(Vec::new(), Compression::default());
    compressed
        .write_all(&[0, 10, 20, 30, 128, 40, 50, 60, 255])
        .expect("writing to a vector cannot fail");
    let compressed = compressed.finish().expect("zlib encode");
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend_from_slice(&2u32.to_be_bytes());
    header.extend_from_slice(&1u32.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &header, &mut out);
    chunk(b"IDAT", &compressed, &mut out);
    chunk(b"IEND", &[], &mut out);
    out
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use flate2::read::ZlibDecoder;

    use super::*;

    fn chunk(kind: &[u8; 4], data: &[u8], out: &mut Vec<u8>) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc = kind.to_vec();
        crc.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc).to_be_bytes());
    }

    fn rgba_png_with_metadata(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut compressed = ZlibEncoder::new(Vec::new(), Compression::default());
        compressed
            .write_all(&[0, 10, 20, 30, 128, 40, 50, 60, 255])
            .unwrap();
        let compressed = compressed.finish().unwrap();
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = Vec::new();
        header.extend_from_slice(&2u32.to_be_bytes());
        header.extend_from_slice(&1u32.to_be_bytes());
        header.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(b"IHDR", &header, &mut out);
        chunk(kind, data, &mut out);
        chunk(b"IDAT", &compressed, &mut out);
        chunk(b"IEND", &[], &mut out);
        out
    }

    #[test]
    fn png_alpha_becomes_a_soft_mask() {
        let image = decode_canvas_image(&rgba_png()).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.color_space, CanvasImageColorSpace::Rgb);
        let mut color = Vec::new();
        ZlibDecoder::new(image.data.as_ref())
            .read_to_end(&mut color)
            .unwrap();
        assert_eq!(color, [10, 20, 30, 40, 50, 60]);
        let mut alpha = Vec::new();
        ZlibDecoder::new(image.alpha.unwrap().as_ref())
            .read_to_end(&mut alpha)
            .unwrap();
        assert_eq!(alpha, [128, 255]);
    }

    #[test]
    fn corrupt_png_is_rejected_before_it_enters_the_canvas() {
        let mut png = rgba_png();
        png[29] ^= 1;
        assert!(decode_canvas_image(&png).is_err());
    }

    #[test]
    fn png_colour_metadata_is_kept_rather_than_refused_or_discarded() {
        // A screenshot carries `sRGB` and almost nothing else. Refusing it
        // turned most real pictures away; dropping it drew them flat and cool.
        let image = decode_canvas_image(&rgba_png_with_metadata(b"sRGB", &[0]))
            .expect("a picture that names its colour space is insertable");
        match image.profile {
            Some(CanvasImageProfile::Calibrated {
                gamma,
                white,
                matrix,
            }) => {
                assert_eq!(gamma, SRGB_GAMMA);
                assert_eq!(white, SRGB_WHITE);
                assert_eq!(matrix, Some(SRGB_MATRIX));
            }
            other => panic!("sRGB must come through as calibrated colour: {other:?}"),
        }
    }

    #[test]
    fn png_gamma_is_turned_the_way_pdf_reads_it() {
        // PNG stores the encoding exponent (1/2.2 here); PDF wants 2.2.
        let png = rgba_png_with_metadata(b"gAMA", &45455u32.to_be_bytes());
        let image = decode_canvas_image(&png).expect("gAMA is insertable");
        let Some(CanvasImageProfile::Calibrated { gamma, .. }) = image.profile else {
            panic!("gAMA must come through as calibrated colour");
        };
        assert!((gamma[0] - 2.2).abs() < 0.01, "{gamma:?}");
    }

    #[test]
    fn png_primaries_become_the_matrix_pdf_asks_for() {
        // sRGB's own primaries and white point, in PNG's hundred-thousandths.
        let values: [u32; 8] = [31270, 32900, 64000, 33000, 30000, 60000, 15000, 6000];
        let mut data = Vec::new();
        for value in values {
            data.extend_from_slice(&value.to_be_bytes());
        }
        let image = decode_canvas_image(&rgba_png_with_metadata(b"cHRM", &data))
            .expect("cHRM is insertable");
        let Some(CanvasImageProfile::Calibrated { matrix, white, .. }) = image.profile else {
            panic!("cHRM must come through as calibrated colour");
        };
        let matrix = matrix.expect("colour primaries give a matrix");
        // The three primaries scaled by the solved factors must add back up to
        // the white point, which is what makes the matrix the right one.
        for axis in 0..3 {
            let summed: f64 = (0..3).map(|primary| matrix[primary * 3 + axis]).sum();
            assert!(
                (summed - white[axis]).abs() < 1e-6,
                "axis {axis}: {summed} against {}",
                white[axis]
            );
        }
    }

    #[test]
    fn a_png_saying_nothing_about_colour_stays_device_colour() {
        let image = decode_canvas_image(&rgba_png()).expect("a plain PNG is insertable");
        assert_eq!(image.profile, None);
        assert_eq!(image.orientation, CanvasImageOrientation::UPRIGHT);
    }

    #[test]
    fn a_picture_still_refuses_what_pdf_cannot_carry() {
        // High-dynamic-range metadata has no PDF equivalent, so it refuses
        // rather than being dropped and drawn wrongly.
        let error = decode_canvas_image(&rgba_png_with_metadata(b"cICP", &[9, 16, 0, 1]))
            .expect_err("HDR metadata must refuse");
        assert!(error.to_string().contains("high-dynamic-range"), "{error}");
    }

    #[test]
    fn an_orientation_turns_a_picture_without_touching_its_pixels() {
        // Orientation 6 is a quarter turn: the picture's width and height swap
        // and the matrix maps the unit square through that turn.
        let sideways = CanvasImageOrientation(6);
        assert!(!sideways.is_upright());
        assert!(sideways.turns_sideways());
        assert_eq!(sideways.matrix(), [0.0, 1.0, -1.0, 0.0, 1.0, 0.0]);
        assert_eq!(
            CanvasImageOrientation::UPRIGHT.matrix(),
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
        );
        assert!(!CanvasImageOrientation(2).turns_sideways());
    }

    #[test]
    fn jpeg_eoi_must_be_an_unstuffed_marker_after_the_scan() {
        assert!(!jpeg_has_terminal_eoi(&[0xff, 0x00, 0xd9], 0).unwrap());
        assert!(jpeg_has_terminal_eoi(&[1, 2, 0xff, 0xd9], 0).unwrap());
        assert!(!jpeg_has_terminal_eoi(&[1, 2, 0xff, 0xd9, 0x7f], 0).unwrap());
    }

    #[test]
    fn exif_orientation_is_read_with_its_declared_byte_order() {
        let mut exif = b"Exif\0\0II".to_vec();
        exif.extend_from_slice(&42u16.to_le_bytes());
        exif.extend_from_slice(&8u32.to_le_bytes());
        exif.extend_from_slice(&1u16.to_le_bytes());
        exif.extend_from_slice(&0x0112u16.to_le_bytes());
        exif.extend_from_slice(&3u16.to_le_bytes());
        exif.extend_from_slice(&1u32.to_le_bytes());
        exif.extend_from_slice(&6u16.to_le_bytes());
        exif.extend_from_slice(&0u16.to_le_bytes());
        assert_eq!(exif_orientation(&exif).unwrap(), Some(6));
    }
}
