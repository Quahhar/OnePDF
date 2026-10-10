//! Word, Excel and PowerPoint to and from PDF, and a PDF's words as plain
//! text or Markdown.
//!
//! The formats are read and written by open-source libraries wherever a good
//! one exists: `docx-rs` writes Word, `calamine` reads every spreadsheet
//! format, `rust_xlsxwriter` writes Excel, `zip` holds the packages together,
//! and cosmic-text (through [`crate::render`]) sets every line of text. What
//! lives here is the part no library does: mapping between those models and a
//! page.
//!
//! Like [`crate::core::convert`], a conversion is allowed to lose what the
//! target cannot hold, and **says what it lost** in [`Converted::notes`].

pub mod flow;
pub mod package;
pub mod reading;
pub mod sheet;
pub mod slides;
pub mod text;
pub mod typeset;
pub mod word;

use crate::codec::pdf::fontset::{FaceClass, FontSet};
use crate::core::convert::Converted;
use crate::core::document::Document;
use crate::core::error::{CoreError, Result};

/// A document format that can be turned into a PDF here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfficeFormat {
    Word,
    Excel,
    PowerPoint,
}

/// What a PDF can be turned into here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfExport {
    Word,
    Excel,
    PowerPoint,
    PlainText,
    Markdown,
}

/// The compound-file signature of Office 97–2003 files: `.doc`, `.xls`, `.ppt`.
const COMPOUND_FILE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Which format these bytes are, by what the file says about itself: the
/// content type of its main part, or an OpenDocument `mimetype`, never by a
/// file name.
pub fn detect(bytes: &[u8]) -> Option<OfficeFormat> {
    if bytes.starts_with(&COMPOUND_FILE) {
        // Of the three old binary formats, only a workbook can be read.
        return sheet::is_workbook(bytes).then_some(OfficeFormat::Excel);
    }
    if !bytes.starts_with(b"PK") {
        return None;
    }
    let mut package = package::Package::open(bytes).ok()?;
    if let Ok(Some(mimetype)) = package.read("mimetype") {
        let mimetype = String::from_utf8_lossy(&mimetype);
        if mimetype.trim() == "application/vnd.oasis.opendocument.spreadsheet" {
            return Some(OfficeFormat::Excel);
        }
    }
    let main = package.main_part("officeDocument").ok()??;
    let types = package.read("[Content_Types].xml").ok()??;
    let types = String::from_utf8_lossy(&types);
    let declared = declared_type(&types, &main);
    // The OOXML types, then their macro-enabled forms (.docm, .xlsm, .pptm and
    // their templates), whose types are Microsoft's own `vnd.ms-*` names.
    if declared.contains("wordprocessingml") || declared.contains("ms-word.") {
        Some(OfficeFormat::Word)
    } else if declared.contains("spreadsheetml") || declared.contains("sheet.macroEnabled") || declared.contains("ms-excel.") {
        Some(OfficeFormat::Excel)
    } else if declared.contains("presentationml") || declared.contains("slideshow") || declared.contains("ms-powerpoint.") {
        Some(OfficeFormat::PowerPoint)
    } else {
        None
    }
}

/// The content type `[Content_Types].xml` gives the part `main`: its own
/// `Override`, or else the `Default` for its extension (OPC, ECMA-376 part 2
/// §10.1.2.4). Word always writes an override for its main part, but .NET's
/// packaging library writes `<Default Extension="xml" ContentType="…main+xml">`
/// instead, and those files were refused as "not a Word document".
fn declared_type(types: &str, main: &str) -> String {
    if let Some(entry) = types
        .split("<Override")
        .skip(1)
        .find(|entry| entry.to_ascii_lowercase().contains(&format!("\"/{}\"", main.to_ascii_lowercase())))
    {
        return content_type_of(entry);
    }
    let extension = main.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default();
    types
        .split("<Default")
        .skip(1)
        .find(|entry| {
            attribute(entry, "Extension").is_some_and(|value| value.eq_ignore_ascii_case(&extension))
        })
        .map(content_type_of)
        .unwrap_or_default()
}

fn content_type_of(entry: &str) -> String {
    attribute(entry, "ContentType").unwrap_or_default()
}

/// An attribute's value in the opening tag that `entry` starts with.
fn attribute(entry: &str, name: &str) -> Option<String> {
    let tag = &entry[..entry.find('>').unwrap_or(entry.len())];
    let at = tag.find(&format!("{name}="))? + name.len() + 1;
    let rest = &tag[at..];
    let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let value = &rest[1..];
    Some(value[..value.find(quote)?].to_string())
}

/// Whether a compound file holds an encrypted Office package: its directory
/// names a stream `EncryptedPackage`, in UTF-16 as compound files name things.
fn is_encrypted_package(bytes: &[u8]) -> bool {
    let name: Vec<u8> = "EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes).collect();
    bytes.windows(name.len()).any(|window| window == name.as_slice())
}

/// Turn a Word document, a spreadsheet or a slide deck into a PDF, set in the
/// faces `fonts` offers.
pub fn to_pdf(bytes: &[u8], fonts: FontSet) -> Result<Converted> {
    match detect(bytes) {
        Some(OfficeFormat::Word) => word::to_pdf(bytes, fonts),
        Some(OfficeFormat::Excel) => sheet::to_pdf(bytes, fonts),
        Some(OfficeFormat::PowerPoint) => slides::to_pdf(bytes, fonts),
        // A password-protected .docx, .xlsx or .pptx is kept inside the old
        // compound format, as a stream named `EncryptedPackage` (MS-OFFCRYPTO
        // §2.3.4.4). It was refused as an Office 97–2003 file, which sends the
        // person to "save it as .docx" — which it already is.
        None if bytes.starts_with(&COMPOUND_FILE) && is_encrypted_package(bytes) => Err(CoreError::UnsupportedFormat(
            "this file is protected with a password. Open it in Word, Excel or PowerPoint, remove the password (File, Info, Protect), save it, then convert that"
                .to_string(),
        )),
        None if bytes.starts_with(&COMPOUND_FILE) => Err(CoreError::UnsupportedFormat(
            "this is a Word or PowerPoint file from Office 97–2003 (.doc or .ppt). Open it in Word or PowerPoint and save it as .docx or .pptx, then convert that"
                .to_string(),
        )),
        None => Err(CoreError::UnsupportedFormat(
            "this file is not a Word document, an Excel or OpenDocument spreadsheet, or a PowerPoint presentation"
                .to_string(),
        )),
    }
}

/// Turn an open PDF into another format, from what the engine reads on its
/// pages, including words recognised on scanned pages this session.
pub fn from_pdf(document: &Document, export: PdfExport) -> Result<Converted> {
    let pages = reading::read(document)?;
    match export {
        PdfExport::Word => word::from_pdf(&pages),
        PdfExport::Excel => sheet::from_pdf(&pages),
        PdfExport::PowerPoint => slides::from_pdf(&pages),
        PdfExport::PlainText => Ok(text::plain(&pages)),
        PdfExport::Markdown => Ok(text::markdown(&pages)),
    }
}

/// The class a panose number says a face is in, where it says: byte 0 is the
/// family kind (2 is Latin text), byte 1 the serif style, byte 3 the
/// proportion (9 is monospaced).
pub(crate) fn panose_class(hex: &str) -> Option<FaceClass> {
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .filter_map(|index| u8::from_str_radix(hex.get(index * 2..index * 2 + 2)?, 16).ok())
        .collect();
    if bytes.len() < 4 || bytes[0] != 2 {
        return None;
    }
    if bytes[3] == 9 {
        Some(FaceClass::Monospace)
    } else if (11..=13).contains(&bytes[1]) {
        Some(FaceClass::SansSerif)
    } else if (2..=10).contains(&bytes[1]) {
        Some(FaceClass::Serif)
    } else {
        None
    }
}

/// Up to `limit` names from a list, for a note: "Calibri, Cambria and 3 more".
pub(crate) fn name_list(names: &[String], limit: usize) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        count if count <= limit => format!(
            "{} and {}",
            names[..count - 1].join(", "),
            names[count - 1]
        ),
        count => format!("{} and {} more", names[..limit].join(", "), count - limit),
    }
}
