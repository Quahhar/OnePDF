//! Stream filters: turning a stream's stored bytes into its content.
//!
//! Almost every stream in a modern PDF is `FlateDecode`d, so a parser that
//! cannot inflate can read essentially nothing: not the page tree in a
//! cross-reference stream, not a content stream, not a `ToUnicode` map.
//!
//! # Image filters are left alone
//!
//! `DCTDecode` is a JPEG, `JPXDecode` is a JPEG 2000, `CCITTFaxDecode` and
//! `JBIG2Decode` are fax codecs. Decoding those here would be pointless: they
//! are pixels, not structure, and lossy to re-encode. They stop the chain and
//! report themselves, so the caller knows it holds compressed image data rather
//! than believing it has garbage text.

use std::io::Read;

use flate2::read::ZlibDecoder;
use flate2::{Decompress, FlushDecompress, Status};

use super::object::{Dictionary, Object, Stream};
use crate::core::error::{CoreError, Result};

const MAX_STRICT_STREAM_BYTES: usize = 512 * 1024 * 1024;

/// What came out of a filter chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub data: Vec<u8>,
    /// The filter that stopped the chain because it produces pixels, if any.
    /// `Some` means `data` is still encoded image bytes.
    pub image_filter: Option<String>,
}

impl Decoded {
    pub fn is_image(&self) -> bool {
        self.image_filter.is_some()
    }
}

/// Filters whose output is an image, not something to parse further.
fn is_image_filter(name: &str) -> bool {
    matches!(
        name,
        "DCTDecode" | "DCT" | "JPXDecode" | "CCITTFaxDecode" | "CCF" | "JBIG2Decode"
    )
}

/// Apply a stream's whole filter chain.
pub fn decode_stream(stream: &Stream) -> Result<Decoded> {
    let filters = stream.filters();
    let parms = stream.decode_parms();
    let mut data = stream.raw.clone();

    for (index, filter) in filters.iter().enumerate() {
        if is_image_filter(filter) {
            return Ok(Decoded {
                data,
                image_filter: Some(filter.clone()),
            });
        }
        let parm = parms.get(index).and_then(|p| p.as_ref());
        data = apply_filter(filter, &data, parm)?;
    }

    Ok(Decoded {
        data,
        image_filter: None,
    })
}

/// Decode a stream only when the complete encoded program can be proven
/// intact. The tolerant decoder above is deliberately useful for viewing a
/// damaged file, but an editor must not replace a stream reconstructed from a
/// truncated tail, padded predictor row, or missing end marker.
pub fn decode_stream_strict(stream: &Stream) -> Result<Decoded> {
    let filters = stream.filters();
    let parms = stream.decode_parms();
    let mut data = stream.raw.clone();

    for (index, filter) in filters.iter().enumerate() {
        if is_image_filter(filter) {
            return Ok(Decoded {
                data,
                image_filter: Some(filter.clone()),
            });
        }
        let parm = parms.get(index).and_then(|p| p.as_ref());
        data = apply_filter_strict(filter, &data, parm)?;
    }

    Ok(Decoded {
        data,
        image_filter: None,
    })
}

fn apply_filter(name: &str, data: &[u8], parms: Option<&Dictionary>) -> Result<Vec<u8>> {
    let out = match name {
        "FlateDecode" | "Fl" => inflate(data)?,
        "LZWDecode" | "LZW" => {
            let early = parms
                .and_then(|p| p.get("EarlyChange"))
                .and_then(Object::as_i64)
                .unwrap_or(1);
            lzw_decode(data, early != 0)
        }
        "ASCIIHexDecode" | "AHx" => ascii_hex_decode(data),
        "ASCII85Decode" | "A85" => ascii85_decode(data),
        "RunLengthDecode" | "RL" => run_length_decode(data),
        // A stream may declare no filter at all, or `/Crypt` with an identity
        // handler. Passing the bytes through is correct for both.
        "Crypt" => data.to_vec(),
        other => {
            return Err(CoreError::Decode(format!(
                "unsupported PDF stream filter /{other}"
            )))
        }
    };

    Ok(match parms {
        Some(parms) => apply_predictor(out, parms),
        None => out,
    })
}

fn apply_filter_strict(name: &str, data: &[u8], parms: Option<&Dictionary>) -> Result<Vec<u8>> {
    let out = match name {
        "FlateDecode" | "Fl" => inflate_strict(data)?,
        "LZWDecode" | "LZW" => {
            let early = parms
                .and_then(|p| p.get("EarlyChange"))
                .and_then(Object::as_i64)
                .unwrap_or(1);
            if !matches!(early, 0 | 1) {
                return Err(CoreError::Decode(
                    "a PDF LZW stream has an invalid /EarlyChange value".to_string(),
                ));
            }
            lzw_decode_strict(data, early != 0)?
        }
        "ASCIIHexDecode" | "AHx" => ascii_hex_decode_strict(data)?,
        "ASCII85Decode" | "A85" => ascii85_decode_strict(data)?,
        "RunLengthDecode" | "RL" => run_length_decode_strict(data)?,
        "Crypt" => {
            return Err(CoreError::Decode(
                "a PDF content stream uses an explicit crypt filter Titan cannot verify losslessly"
                    .to_string(),
            ));
        }
        other => {
            return Err(CoreError::Decode(format!(
                "unsupported PDF stream filter /{other}"
            )))
        }
    };

    match parms {
        Some(parms) => apply_predictor_strict(out, parms),
        None => Ok(out),
    }
}

/// Inflate, tolerating a truncated tail.
///
/// A PDF whose last stream was cut off: an interrupted download, a file
/// recovered from a damaged disk: still has readable pages before that point.
/// zlib reports the truncation as an error *after* producing the bytes it did
/// decode, so keeping them is strictly better than discarding the whole file.
fn inflate(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut decoder = ZlibDecoder::new(data);
    match decoder.read_to_end(&mut out) {
        Ok(_) => Ok(out),
        Err(_) if !out.is_empty() => Ok(out),
        Err(_) => {
            // Some producers omit the two-byte zlib header. Retry raw.
            let mut raw = Vec::new();
            let mut decoder = flate2::read::DeflateDecoder::new(data);
            match decoder.read_to_end(&mut raw) {
                Ok(_) => Ok(raw),
                Err(_) if !raw.is_empty() => Ok(raw),
                Err(e) => Err(CoreError::Decode(format!(
                    "a compressed PDF stream could not be inflated: {e}"
                ))),
            }
        }
    }
}

fn inflate_strict(data: &[u8]) -> Result<Vec<u8>> {
    let zlib_header = data.get(..2).is_some_and(|header| {
        header[0] & 0x0f == 8 && (u16::from(header[0]) * 256 + u16::from(header[1])) % 31 == 0
    });
    match inflate_complete(data, zlib_header, MAX_STRICT_STREAM_BYTES) {
        Ok(out) => Ok(out),
        Err(error) if zlib_header => Err(error),
        Err(_) => inflate_complete(data, false, MAX_STRICT_STREAM_BYTES),
    }
}

pub(super) fn inflate_zlib_strict_limited(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    inflate_complete(data, true, limit)
}

fn inflate_complete(data: &[u8], zlib_header: bool, limit: usize) -> Result<Vec<u8>> {
    let mut decoder = Decompress::new(zlib_header);
    let mut out = Vec::new();
    let mut input_offset = 0usize;
    loop {
        let before_in = decoder.total_in();
        let before_out = decoder.total_out();
        let mut buffer = [0u8; 8192];
        let status = decoder
            .decompress(&data[input_offset..], &mut buffer, FlushDecompress::Finish)
            .map_err(|error| {
                CoreError::Decode(format!(
                    "a compressed PDF stream is incomplete or invalid: {error}"
                ))
            })?;
        let consumed = usize::try_from(decoder.total_in() - before_in)
            .map_err(|_| CoreError::Decode("a compressed PDF stream is too large".to_string()))?;
        let produced = usize::try_from(decoder.total_out() - before_out)
            .map_err(|_| CoreError::Decode("a decompressed PDF stream is too large".to_string()))?;
        input_offset = input_offset
            .checked_add(consumed)
            .ok_or_else(|| CoreError::Decode("a compressed PDF stream is too large".to_string()))?;
        if out.len().saturating_add(produced) > limit {
            return Err(CoreError::Decode(
                "a decompressed PDF stream exceeds the safe size limit".to_string(),
            ));
        }
        out.extend_from_slice(&buffer[..produced]);

        if status == Status::StreamEnd {
            // Whitespace after the end is the end-of-line before `endstream`,
            // counted into `/Length` by producers that should not have:
            // Acrobat Distiller 4 writes one `\n` there, and so did the Word
            // export behind the most-downloaded sample PDF on the web. The
            // deflate program finished, and its checksum held, so nothing
            // drawn can be hiding in it. Anything else after the end could be
            // a second program a tolerant reader would draw, and is refused.
            if !data[input_offset..].iter().all(|byte| is_pdf_whitespace(*byte)) {
                return Err(CoreError::Decode(
                    "a compressed PDF stream has unconsumed trailing bytes".to_string(),
                ));
            }
            return Ok(out);
        }
        if consumed == 0 && produced == 0 {
            return Err(CoreError::Decode(
                "a compressed PDF stream ended before the deflate program completed".to_string(),
            ));
        }
    }
}

/// The white-space characters of ISO 32000-1 §7.2.2, table 1.
fn is_pdf_whitespace(byte: u8) -> bool {
    matches!(byte, 0x00 | 0x09 | 0x0a | 0x0c | 0x0d | 0x20)
}

/// PNG and TIFF predictors (§7.4.4.4).
///
/// A predictor stores each byte as a difference from a neighbour, which
/// compresses far better for tabular data, which is exactly what a
/// cross-reference stream is. Skipping this step yields plausible-looking
/// nonsense rather than an error, so it is worth getting right.
fn apply_predictor(data: Vec<u8>, parms: &Dictionary) -> Vec<u8> {
    let predictor = parms.get("Predictor").and_then(Object::as_i64).unwrap_or(1);
    if predictor <= 1 {
        return data;
    }

    let colors = parms.get("Colors").and_then(Object::as_i64).unwrap_or(1) as usize;
    let bpc = parms
        .get("BitsPerComponent")
        .and_then(Object::as_i64)
        .unwrap_or(8) as usize;
    let columns = parms.get("Columns").and_then(Object::as_i64).unwrap_or(1) as usize;

    let bytes_per_pixel = (colors * bpc).div_ceil(8).max(1);
    let row_length = (columns * colors * bpc).div_ceil(8);
    if row_length == 0 {
        return data;
    }

    if predictor == 2 {
        return tiff_predictor(data, colors, bpc, columns);
    }

    // PNG predictors: each row is prefixed with a one-byte filter type.
    let stride = row_length + 1;
    let mut out: Vec<u8> = Vec::with_capacity(data.len());
    let mut previous = vec![0u8; row_length];

    for chunk in data.chunks(stride) {
        if chunk.len() < 2 {
            break;
        }
        let tag = chunk[0];
        let mut row = chunk[1..].to_vec();
        row.resize(row_length, 0);

        for i in 0..row_length {
            let left = if i >= bytes_per_pixel {
                row[i - bytes_per_pixel]
            } else {
                0
            };
            let up = previous[i];
            let up_left = if i >= bytes_per_pixel {
                previous[i - bytes_per_pixel]
            } else {
                0
            };
            row[i] = match tag {
                0 => row[i],
                1 => row[i].wrapping_add(left),
                2 => row[i].wrapping_add(up),
                3 => row[i].wrapping_add(((left as u16 + up as u16) / 2) as u8),
                4 => row[i].wrapping_add(paeth(left, up, up_left)),
                // An unknown tag is a damaged row; leaving it undecoded beats
                // guessing, and the rows after it still decode.
                _ => row[i],
            };
        }

        out.extend_from_slice(&row);
        previous = row;
    }

    out
}

fn apply_predictor_strict(data: Vec<u8>, parms: &Dictionary) -> Result<Vec<u8>> {
    let predictor = parms.get("Predictor").and_then(Object::as_i64).unwrap_or(1);
    if predictor <= 1 {
        return Ok(data);
    }
    if predictor != 2 && !(10..=15).contains(&predictor) {
        return Err(CoreError::Decode(format!(
            "a PDF stream has unsupported predictor {predictor}"
        )));
    }

    let positive = |name: &str, default: i64| -> Result<usize> {
        let value = parms.get(name).and_then(Object::as_i64).unwrap_or(default);
        if value <= 0 {
            return Err(CoreError::Decode(format!(
                "a PDF predictor has an invalid /{name} value"
            )));
        }
        usize::try_from(value)
            .map_err(|_| CoreError::Decode(format!("a PDF predictor /{name} value is too large")))
    };
    let colors = positive("Colors", 1)?;
    let bpc = positive("BitsPerComponent", 8)?;
    let columns = positive("Columns", 1)?;
    if !matches!(bpc, 1 | 2 | 4 | 8 | 16) {
        return Err(CoreError::Decode(
            "a PDF predictor has an unsupported bits-per-component value".to_string(),
        ));
    }
    let row_bits = columns
        .checked_mul(colors)
        .and_then(|value| value.checked_mul(bpc))
        .ok_or_else(|| CoreError::Decode("a PDF predictor row is too large".to_string()))?;
    let row_length = row_bits.div_ceil(8);

    if predictor == 2 {
        if bpc != 8 || !data.len().is_multiple_of(row_length) {
            return Err(CoreError::Decode(
                "a TIFF-predicted PDF stream cannot be decoded completely".to_string(),
            ));
        }
        return Ok(tiff_predictor(data, colors, bpc, columns));
    }

    let bytes_per_pixel = colors
        .checked_mul(bpc)
        .ok_or_else(|| CoreError::Decode("a PDF predictor pixel is too large".to_string()))?
        .div_ceil(8)
        .max(1);
    let stride = row_length
        .checked_add(1)
        .ok_or_else(|| CoreError::Decode("a PDF predictor row is too large".to_string()))?;
    if !data.len().is_multiple_of(stride) {
        return Err(CoreError::Decode(
            "a PNG-predicted PDF stream ends in a partial row".to_string(),
        ));
    }

    let mut out = Vec::with_capacity(data.len().saturating_sub(data.len() / stride));
    let mut previous = vec![0u8; row_length];
    for chunk in data.chunks_exact(stride) {
        let tag = chunk[0];
        if tag > 4 {
            return Err(CoreError::Decode(format!(
                "a PNG-predicted PDF stream has invalid row filter {tag}"
            )));
        }
        let mut row = chunk[1..].to_vec();
        for i in 0..row_length {
            let left = if i >= bytes_per_pixel {
                row[i - bytes_per_pixel]
            } else {
                0
            };
            let up = previous[i];
            let up_left = if i >= bytes_per_pixel {
                previous[i - bytes_per_pixel]
            } else {
                0
            };
            row[i] = match tag {
                0 => row[i],
                1 => row[i].wrapping_add(left),
                2 => row[i].wrapping_add(up),
                3 => row[i].wrapping_add(((left as u16 + up as u16) / 2) as u8),
                4 => row[i].wrapping_add(paeth(left, up, up_left)),
                _ => unreachable!("row tag was validated"),
            };
        }
        out.extend_from_slice(&row);
        previous = row;
    }
    Ok(out)
}

fn tiff_predictor(mut data: Vec<u8>, colors: usize, bpc: usize, columns: usize) -> Vec<u8> {
    if bpc != 8 {
        // Sub-byte TIFF prediction is vanishingly rare in PDFs; leaving the
        // data untouched is more honest than producing a wrong image.
        return data;
    }
    let row_length = columns * colors;
    if row_length == 0 {
        return data;
    }
    for row in data.chunks_mut(row_length) {
        for i in colors..row.len() {
            row[i] = row[i].wrapping_add(row[i - colors]);
        }
    }
    data
}

fn paeth(left: u8, up: u8, up_left: u8) -> u8 {
    let p = left as i16 + up as i16 - up_left as i16;
    let pa = (p - left as i16).abs();
    let pb = (p - up as i16).abs();
    let pc = (p - up_left as i16).abs();
    if pa <= pb && pa <= pc {
        left
    } else if pb <= pc {
        up
    } else {
        up_left
    }
}

fn ascii_hex_decode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut high: Option<u8> = None;
    for &byte in data {
        if byte == b'>' {
            break;
        }
        let value = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => continue,
        };
        match high.take() {
            Some(first) => out.push(first * 16 + value),
            None => high = Some(value),
        }
    }
    // An odd number of digits: the missing one is zero.
    if let Some(first) = high {
        out.push(first * 16);
    }
    out
}

fn ascii_hex_decode_strict(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut high: Option<u8> = None;
    let mut ended = false;
    for &byte in data {
        if byte == b'>' {
            ended = true;
            break;
        }
        let value = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            b'\0' | b'\t' | b'\n' | 0x0c | b'\r' | b' ' => continue,
            _ => {
                return Err(CoreError::Decode(
                    "an ASCIIHex PDF stream contains a non-hexadecimal byte".to_string(),
                ));
            }
        };
        match high.take() {
            Some(first) => out.push(first * 16 + value),
            None => high = Some(value),
        }
    }
    if !ended {
        return Err(CoreError::Decode(
            "an ASCIIHex PDF stream has no end marker".to_string(),
        ));
    }
    if let Some(first) = high {
        out.push(first * 16);
    }
    Ok(out)
}

fn ascii85_decode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut group = [0u8; 5];
    let mut count = 0usize;

    let body = data.strip_prefix(b"<~").unwrap_or(data);

    for byte in body.iter().copied() {
        match byte {
            b'~' => break,
            b'z' if count == 0 => out.extend_from_slice(&[0, 0, 0, 0]),
            b'!'..=b'u' => {
                group[count] = byte - b'!';
                count += 1;
                if count == 5 {
                    push_base85(&mut out, &group, 5);
                    count = 0;
                }
            }
            _ => {}
        }
    }

    if count > 1 {
        // A partial group encodes count-1 bytes; the rest is padding.
        for slot in group.iter_mut().skip(count) {
            *slot = 84;
        }
        push_base85(&mut out, &group, count);
    }
    out
}

fn ascii85_decode_strict(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut group = [0u8; 5];
    let mut count = 0usize;
    let mut index = usize::from(data.starts_with(b"<~")) * 2;
    let mut ended = false;

    while index < data.len() {
        let byte = data[index];
        index += 1;
        match byte {
            b'~' => {
                if data.get(index) != Some(&b'>') {
                    return Err(CoreError::Decode(
                        "an ASCII85 PDF stream has an invalid end marker".to_string(),
                    ));
                }
                ended = true;
                break;
            }
            b'z' if count == 0 => out.extend_from_slice(&[0, 0, 0, 0]),
            b'!'..=b'u' => {
                group[count] = byte - b'!';
                count += 1;
                if count == 5 {
                    push_base85_checked(&mut out, &group, 5)?;
                    count = 0;
                }
            }
            b'\0' | b'\t' | b'\n' | 0x0c | b'\r' | b' ' => {}
            _ => {
                return Err(CoreError::Decode(
                    "an ASCII85 PDF stream contains an invalid byte".to_string(),
                ));
            }
        }
    }
    if !ended {
        return Err(CoreError::Decode(
            "an ASCII85 PDF stream has no end marker".to_string(),
        ));
    }
    if count == 1 {
        return Err(CoreError::Decode(
            "an ASCII85 PDF stream ends with an incomplete group".to_string(),
        ));
    }
    if count > 1 {
        for slot in group.iter_mut().skip(count) {
            *slot = 84;
        }
        push_base85_checked(&mut out, &group, count)?;
    }
    Ok(out)
}

fn push_base85_checked(out: &mut Vec<u8>, group: &[u8; 5], count: usize) -> Result<()> {
    let mut value = 0u64;
    for &digit in group {
        value = value * 85 + u64::from(digit);
    }
    let value = u32::try_from(value).map_err(|_| {
        CoreError::Decode("an ASCII85 PDF stream group exceeds 32 bits".to_string())
    })?;
    out.extend_from_slice(&value.to_be_bytes()[..count - 1]);
    Ok(())
}

fn push_base85(out: &mut Vec<u8>, group: &[u8; 5], count: usize) {
    let mut value: u32 = 0;
    for &digit in group.iter() {
        value = value.wrapping_mul(85).wrapping_add(digit as u32);
    }
    let bytes = value.to_be_bytes();
    out.extend_from_slice(&bytes[..count - 1]);
}

fn run_length_decode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < data.len() {
        let length = data[index];
        index += 1;
        match length {
            // 128 marks the end of the data.
            128 => break,
            0..=127 => {
                let count = length as usize + 1;
                let end = (index + count).min(data.len());
                out.extend_from_slice(&data[index..end]);
                index = end;
            }
            _ => {
                let Some(&byte) = data.get(index) else {
                    break;
                };
                index += 1;
                out.extend(std::iter::repeat_n(byte, 257 - length as usize));
            }
        }
    }
    out
}

fn run_length_decode_strict(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < data.len() {
        let length = data[index];
        index += 1;
        match length {
            128 => return Ok(out),
            0..=127 => {
                let count = usize::from(length) + 1;
                let end = index.checked_add(count).ok_or_else(|| {
                    CoreError::Decode("a RunLength PDF stream is too large".to_string())
                })?;
                if end > data.len() {
                    return Err(CoreError::Decode(
                        "a RunLength PDF stream ends inside a literal run".to_string(),
                    ));
                }
                out.extend_from_slice(&data[index..end]);
                index = end;
            }
            _ => {
                let byte = *data.get(index).ok_or_else(|| {
                    CoreError::Decode(
                        "a RunLength PDF stream ends before a repeated byte".to_string(),
                    )
                })?;
                index += 1;
                out.extend(std::iter::repeat_n(byte, 257 - usize::from(length)));
            }
        }
    }
    Err(CoreError::Decode(
        "a RunLength PDF stream has no end marker".to_string(),
    ))
}

/// LZW as PDF uses it: variable code width from 9 to 12 bits, MSB first.
///
/// `early_change` shifts the width one code sooner, which is what every real
/// encoder does and what the default of 1 means. Getting it wrong desynchronises
/// the code table and produces convincing-looking garbage a few hundred bytes
/// in, so it is worth honouring rather than assuming.
fn lzw_decode(data: &[u8], early_change: bool) -> Vec<u8> {
    const CLEAR: u16 = 256;
    const EOD: u16 = 257;

    let mut out = Vec::new();
    let mut table: Vec<Vec<u8>> = Vec::new();
    let reset = |table: &mut Vec<Vec<u8>>| {
        table.clear();
        for byte in 0..=255u16 {
            table.push(vec![byte as u8]);
        }
        table.push(Vec::new()); // 256, clear
        table.push(Vec::new()); // 257, end of data
    };
    reset(&mut table);

    let mut width = 9u32;
    let mut previous: Option<u16> = None;
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;

    for &byte in data {
        buffer = (buffer << 8) | byte as u32;
        bits += 8;

        while bits >= width {
            let code = ((buffer >> (bits - width)) & ((1 << width) - 1)) as u16;
            bits -= width;

            if code == EOD {
                return out;
            }
            if code == CLEAR {
                reset(&mut table);
                width = 9;
                previous = None;
                continue;
            }

            let entry = if (code as usize) < table.len() {
                table[code as usize].clone()
            } else if let Some(previous) = previous {
                // The "code not yet in the table" case: it is the previous
                // entry plus its own first byte.
                let mut entry = table[previous as usize].clone();
                if let Some(&first) = entry.first() {
                    entry.push(first);
                }
                entry
            } else {
                return out;
            };

            out.extend_from_slice(&entry);

            if let Some(previous_code) = previous {
                let mut new_entry = table[previous_code as usize].clone();
                if let Some(&first) = entry.first() {
                    new_entry.push(first);
                }
                table.push(new_entry);
            }
            previous = Some(code);

            let limit = table.len() + usize::from(early_change);
            width = match limit {
                0..=511 => 9,
                512..=1023 => 10,
                1024..=2047 => 11,
                _ => 12,
            };
        }
    }

    out
}

fn lzw_decode_strict(data: &[u8], early_change: bool) -> Result<Vec<u8>> {
    const CLEAR: u16 = 256;
    const EOD: u16 = 257;

    let mut out = Vec::new();
    let mut table: Vec<Vec<u8>> = Vec::new();
    let reset = |table: &mut Vec<Vec<u8>>| {
        table.clear();
        for byte in 0..=255u16 {
            table.push(vec![byte as u8]);
        }
        table.push(Vec::new());
        table.push(Vec::new());
    };
    reset(&mut table);

    let mut width = 9u32;
    let mut previous: Option<u16> = None;
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for &byte in data {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= width {
            let code = ((buffer >> (bits - width)) & ((1 << width) - 1)) as u16;
            bits -= width;
            if code == EOD {
                return Ok(out);
            }
            if code == CLEAR {
                reset(&mut table);
                width = 9;
                previous = None;
                continue;
            }
            let entry = if let Some(entry) = table.get(code as usize) {
                if entry.is_empty() {
                    return Err(CoreError::Decode(
                        "an LZW PDF stream references an empty dictionary entry".to_string(),
                    ));
                }
                entry.clone()
            } else if usize::from(code) == table.len() {
                let previous = previous.ok_or_else(|| {
                    CoreError::Decode("an LZW PDF stream starts with an invalid code".to_string())
                })?;
                let mut entry = table[usize::from(previous)].clone();
                let first = *entry.first().ok_or_else(|| {
                    CoreError::Decode("an LZW PDF stream has an empty previous code".to_string())
                })?;
                entry.push(first);
                entry
            } else {
                return Err(CoreError::Decode(
                    "an LZW PDF stream references a code beyond its dictionary".to_string(),
                ));
            };

            out.extend_from_slice(&entry);
            if let Some(previous_code) = previous {
                if table.len() < 4096 {
                    let mut new_entry = table[usize::from(previous_code)].clone();
                    new_entry.push(entry[0]);
                    table.push(new_entry);
                }
            }
            previous = Some(code);
            let limit = table.len() + usize::from(early_change);
            width = match limit {
                0..=511 => 9,
                512..=1023 => 10,
                1024..=2047 => 11,
                _ => 12,
            };
        }
    }
    Err(CoreError::Decode(
        "an LZW PDF stream has no end-of-data code".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::write::ZlibEncoder;
    use flate2::Compression;

    use super::*;

    fn stream(filter: &str, raw: Vec<u8>, parms: Option<Dictionary>) -> Stream {
        let mut dict = Dictionary::new();
        dict.set("Filter", Object::Name(filter.to_string()));
        if let Some(parms) = parms {
            dict.set("DecodeParms", Object::Dictionary(parms));
        }
        Stream { dict, raw }
    }

    #[test]
    fn tolerant_flate_reads_a_prefix_but_strict_editing_refuses_it() {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(b"q 1 0 0 1 0 0 cm Q").unwrap();
        let mut compressed = encoder.finish().unwrap();
        compressed.truncate(compressed.len() - 3);
        let stream = stream("FlateDecode", compressed, None);

        assert!(!decode_stream(&stream).unwrap().data.is_empty());
        assert!(decode_stream_strict(&stream).is_err());
    }

    #[test]
    fn strict_flate_takes_an_end_of_line_counted_into_the_length() {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(b"BT /F1 12 Tf (Hi) Tj ET").unwrap();
        let compressed = encoder.finish().unwrap();

        for tail in [&b"\n"[..], b"\r\n", b" \r\n", b"\x00"] {
            let mut raw = compressed.clone();
            raw.extend_from_slice(tail);
            let decoded = decode_stream_strict(&stream("FlateDecode", raw, None)).unwrap();
            assert_eq!(decoded.data, b"BT /F1 12 Tf (Hi) Tj ET");
        }

        // A second program after the first is not an end-of-line.
        let mut raw = compressed.clone();
        raw.extend_from_slice(&compressed);
        assert!(decode_stream_strict(&stream("FlateDecode", raw, None)).is_err());
        let mut raw = compressed;
        raw.extend_from_slice(b"\nq");
        assert!(decode_stream_strict(&stream("FlateDecode", raw, None)).is_err());
    }

    #[test]
    fn strict_png_predictor_refuses_a_partial_or_unknown_row() {
        let mut parms = Dictionary::new();
        parms.set("Predictor", Object::Integer(15));
        parms.set("Colors", Object::Integer(1));
        parms.set("BitsPerComponent", Object::Integer(8));
        parms.set("Columns", Object::Integer(3));

        assert!(apply_predictor_strict(vec![0, 1, 2], &parms).is_err());
        assert!(apply_predictor_strict(vec![9, 1, 2, 3], &parms).is_err());
        assert_eq!(
            apply_predictor_strict(vec![0, 1, 2, 3], &parms).unwrap(),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn strict_text_filters_require_their_end_markers() {
        assert!(decode_stream_strict(&stream("ASCIIHexDecode", b"4142".to_vec(), None)).is_err());
        assert!(decode_stream_strict(&stream("ASCII85Decode", b"87cURD".to_vec(), None)).is_err());
        assert!(
            decode_stream_strict(&stream("RunLengthDecode", vec![1, b'A', b'B'], None)).is_err()
        );
    }
}
