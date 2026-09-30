//! What a document says about itself: title, author, dates, and the rest.
//!
//! # Two places say it, and they disagree
//!
//! A PDF records its metadata twice. The `/Info` dictionary in the trailer is
//! the original mechanism and is what most tools write. An **XMP** packet:
//! RDF/XML in a stream hanging off the catalogue: is the newer one, and is
//! what Acrobat *prefers* when both are present.
//!
//! So a reader that only looks at `/Info` shows a different title from the one
//! the user sees in Acrobat, and a writer that only sets `/Info` appears to do
//! nothing. Both halves are handled here:
//!
//! * [`read_pdf_info`] takes XMP first and falls back to `/Info`, field by
//!   field, which is what a reader does.
//! * [`write_pdf_info`] writes `/Info` and, when a packet exists, rewrites the
//!   matching XMP properties so the two cannot drift apart.
//!
//! # What is deliberately not done
//!
//! An XMP packet that does not exist is not created. A document that never had
//! one does not need one to carry a title, and inventing structure a file
//! never had is how a small edit turns into a file other tools read
//! differently.

use std::collections::BTreeMap;

use super::document::PdfDocument;
use super::edit::{append_objects_with_trailer, ensure_incremental_source};
use super::object::{Dictionary, Object, ObjectId, Stream, StringFormat};
use crate::core::error::{CoreError, Result};
use crate::core::time::Utc;

/// The standard `/Info` keys, and nothing else.
///
/// A producer may put anything in `/Info`; everything outside this list is
/// carried in [`PdfDocumentInfo::custom`] rather than dropped, because a
/// rewrite that silently loses a key is a rewrite that loses data.
const STANDARD_KEYS: &[&str] = &[
    "Title",
    "Author",
    "Subject",
    "Keywords",
    "Creator",
    "Producer",
    "CreationDate",
    "ModDate",
    "Trapped",
];

/// What a document says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PdfDocumentInfo {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    /// The application the document was authored in.
    pub creator: Option<String>,
    /// The library that wrote the PDF itself.
    pub producer: Option<String>,
    /// ISO-8601, converted from the PDF's own `D:YYYYMMDDHHmmSS` form.
    pub created: Option<String>,
    pub modified: Option<String>,
    pub trapped: Option<String>,
    /// The document carries an XMP packet as well as (or instead of) `/Info`.
    pub has_xmp: bool,
    /// `/Info` keys outside the standard set, in the order the file lists them.
    pub custom: Vec<(String, String)>,
}

/// A change to a document's metadata.
///
/// `None` leaves a field exactly as it is. `Some("")` removes it. That
/// distinction is the whole reason this is not just another
/// [`PdfDocumentInfo`]: "the user did not touch the author" and "the user
/// cleared the author" are different instructions, and a type that cannot tell
/// them apart wipes fields nobody asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PdfInfoEdit {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub creator: Option<String>,
    pub producer: Option<String>,
    /// Custom keys to set or, with an empty value, to remove.
    pub custom: Vec<(String, String)>,
    /// Stamp `/ModDate` with the current time. On by default in the callers
    /// that edit a document, off for a caller that is only correcting a typo
    /// in the metadata and does not want to claim the content changed.
    pub touch_modified: bool,
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// Read what a document says about itself.
pub fn read_pdf_info(bytes: &[u8], password: &str) -> Result<PdfDocumentInfo> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    Ok(read_info(&document))
}

pub(crate) fn read_info(document: &PdfDocument) -> PdfDocumentInfo {
    let mut info = PdfDocumentInfo::default();

    // `/Info` first, so XMP can override it field by field below.
    if let Some(dict) = info_dictionary(document) {
        for (key, value) in dict.iter() {
            let Some(text) = value
                .as_bytes()
                .and_then(super::annot::read_text_string)
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
            else {
                continue;
            };
            match key {
                "Title" => info.title = Some(text),
                "Author" => info.author = Some(text),
                "Subject" => info.subject = Some(text),
                "Keywords" => info.keywords = Some(text),
                "Creator" => info.creator = Some(text),
                "Producer" => info.producer = Some(text),
                "CreationDate" => info.created = iso_from_pdf_date(&text),
                "ModDate" => info.modified = iso_from_pdf_date(&text),
                "Trapped" => info.trapped = Some(text),
                _ => info.custom.push((key.to_string(), text)),
            }
            // A `/Trapped` written as a name rather than a string reads as
            // nothing above; catch it here.
            if key == "Trapped" && info.trapped.is_none() {
                if let Object::Name(name) = value {
                    info.trapped = Some(name.clone());
                }
            }
        }
    }

    if let Some(packet) = xmp_packet(document) {
        info.has_xmp = true;
        let xmp = read_xmp(&packet);
        // XMP wins where it says anything, because that is what a reader that
        // understands both will show.
        for (target, value) in [
            (&mut info.title, xmp.get("dc:title")),
            (&mut info.author, xmp.get("dc:creator")),
            (&mut info.subject, xmp.get("dc:description")),
            (&mut info.keywords, xmp.get("pdf:Keywords")),
            (&mut info.creator, xmp.get("xmp:CreatorTool")),
            (&mut info.producer, xmp.get("pdf:Producer")),
        ] {
            if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
                *target = Some(value.trim().to_string());
            }
        }
        for (target, key) in [
            (&mut info.created, "xmp:CreateDate"),
            (&mut info.modified, "xmp:ModifyDate"),
        ] {
            if let Some(value) = xmp.get(key).filter(|value| !value.trim().is_empty()) {
                *target = Some(value.trim().to_string());
            }
        }
    }

    info
}

fn info_dictionary(document: &PdfDocument) -> Option<Dictionary> {
    document
        .trailer
        .get("Info")
        .map(|value| document.resolve(value))
        .and_then(|value| value.as_dict().cloned())
}

/// The document's XMP packet, decoded, if it has one.
fn xmp_packet(document: &PdfDocument) -> Option<Vec<u8>> {
    let catalog = document.catalog()?;
    let metadata = catalog.get("Metadata")?;
    document.stream_data(metadata)
}

/// `D:YYYYMMDDHHmmSS...` to `YYYY-MM-DDTHH:MM:SSZ`.
///
/// The zone offset is read and applied where it is present and well formed,
/// because a creation date an hour out is the sort of wrongness nobody
/// notices and everybody is confused by later.
fn iso_from_pdf_date(text: &str) -> Option<String> {
    let body = text.trim().trim_start_matches("D:");
    let digits: String = body.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() < 8 {
        return None;
    }
    let part = |from: usize, len: usize| -> i64 {
        digits
            .get(from..from + len)
            .and_then(|slice| slice.parse::<i64>().ok())
            .unwrap_or(0)
    };
    let (year, month, day) = (part(0, 4), part(4, 2).max(1), part(6, 2).max(1));
    let (hour, minute, second) = (part(8, 2), part(10, 2), part(12, 2));

    // The offset, if any: `+HH'mm'`, `-HH'mm'` or `Z`.
    let rest = &body[digits.len().min(body.len())..];
    let mut seconds = Utc::to_days(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    if let Some(sign) = rest.chars().next() {
        if sign == '+' || sign == '-' {
            let offset_digits: Vec<i64> = rest[1..]
                .split(|c: char| !c.is_ascii_digit())
                .filter(|part| !part.is_empty())
                .filter_map(|part| part.parse().ok())
                .collect();
            let offset = offset_digits.first().copied().unwrap_or(0) * 3_600
                + offset_digits.get(1).copied().unwrap_or(0) * 60;
            // The written time is local; UTC is that time less the offset.
            seconds += if sign == '+' { -offset } else { offset };
        }
    }
    if seconds < 0 {
        return None;
    }
    Some(Utc::from_unix_seconds(seconds as u64).iso8601())
}

/// `YYYY-MM-DDTHH:MM:SSZ` back to the PDF's own spelling.
fn pdf_date_from_unix(seconds: u64) -> String {
    let time = Utc::from_unix_seconds(seconds);
    format!(
        "D:{:04}{:02}{:02}{:02}{:02}{:02}Z",
        time.year, time.month, time.day, time.hour, time.minute, time.second
    )
}

// ---------------------------------------------------------------------------
// XMP
// ---------------------------------------------------------------------------

/// The simple properties an XMP packet holds, by qualified name.
///
/// Deliberately shallow: the six properties this engine writes are either a
/// plain element, or a language alternative / sequence whose first `rdf:li` is
/// the value. Anything more elaborate is left alone rather than half-read.
fn read_xmp(packet: &[u8]) -> BTreeMap<String, String> {
    use quick_xml::events::Event;
    use quick_xml::Reader;

    let mut out = BTreeMap::new();
    let Ok(text) = core::str::from_utf8(packet) else {
        return out;
    };
    let mut reader = Reader::from_str(text);
    // Deliberately *not* `trim_text(true)`. A value holding an entity arrives
    // as several events, "a ", `&lt;`, " b", and trimming each of them
    // separately eats the spaces around the entity, turning "a < b" into
    // "a<b". The whole accumulated value is trimmed once instead, below.

    // The property currently open, what has been read of its text so far, and
    // how deep inside its rdf container we are.
    //
    // The text is *accumulated* rather than taken from the first event, which
    // is the whole reason this is a state machine: a value holding an entity:
    // "a &lt; b": arrives as several events, and keeping only the first one
    // silently truncates the value at the first `&`.
    let mut property: Option<String> = None;
    let mut collected = String::new();
    let mut depth_in_property = 0usize;

    let finish = |property: &mut Option<String>,
                  collected: &mut String,
                  out: &mut BTreeMap<String, String>| {
        if let Some(name) = property.take() {
            let value = collected.trim().to_string();
            if !value.is_empty() {
                out.entry(name).or_insert(value);
            }
        }
        collected.clear();
    };

    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => {
                let name = String::from_utf8_lossy(element.name().as_ref()).to_string();
                if property.is_some() {
                    depth_in_property += 1;
                    continue;
                }
                if is_known_property(&name) {
                    property = Some(name);
                    collected.clear();
                    depth_in_property = 0;
                    continue;
                }
                // An attribute-shorthand property:
                // `<rdf:Description pdf:Producer="x"/>`.
                for attribute in element.attributes().flatten() {
                    let key = String::from_utf8_lossy(attribute.key.as_ref()).to_string();
                    if !is_known_property(&key) {
                        continue;
                    }
                    if let Ok(value) =
                        attribute.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                    {
                        out.entry(key).or_insert_with(|| value.to_string());
                    }
                }
            }
            Ok(Event::Empty(element)) => {
                for attribute in element.attributes().flatten() {
                    let key = String::from_utf8_lossy(attribute.key.as_ref()).to_string();
                    if !is_known_property(&key) {
                        continue;
                    }
                    if let Ok(value) =
                        attribute.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                    {
                        out.entry(key).or_insert_with(|| value.to_string());
                    }
                }
            }
            Ok(Event::Text(text)) => {
                if property.is_some() {
                    collected.push_str(&text.decode().unwrap_or_default());
                }
            }
            // `&lt;`, `&amp;`, `&#38;`: its own event in this parser.
            Ok(Event::GeneralRef(reference)) => {
                if property.is_some() {
                    let name = reference.decode().unwrap_or_default();
                    collected.push_str(&resolve_entity(&name));
                }
            }
            Ok(Event::End(_)) => {
                if property.is_some() {
                    if depth_in_property == 0 {
                        finish(&mut property, &mut collected, &mut out);
                    } else {
                        depth_in_property -= 1;
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// The text one `&name;` stands for.
///
/// Only the five XML predefined entities and numeric references. An XMP packet
/// declaring its own entities is vanishingly rare and would need the DTD read
/// to resolve; leaving such a reference as written beats guessing at it.
fn resolve_entity(name: &str) -> String {
    match name {
        "lt" => "<".to_string(),
        "gt" => ">".to_string(),
        "amp" => "&".to_string(),
        "quot" => "\"".to_string(),
        "apos" => "'".to_string(),
        _ => {
            let numeric =
                name.strip_prefix('#')
                    .and_then(|rest| match rest.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => rest.parse::<u32>().ok(),
                    });
            match numeric.and_then(char::from_u32) {
                Some(character) => character.to_string(),
                None => format!("&{name};"),
            }
        }
    }
}

fn is_known_property(name: &str) -> bool {
    matches!(
        name,
        "dc:title"
            | "dc:creator"
            | "dc:description"
            | "pdf:Keywords"
            | "pdf:Producer"
            | "xmp:CreatorTool"
            | "xmp:CreateDate"
            | "xmp:ModifyDate"
    )
}

/// Replace the given properties in an XMP packet, keeping everything else.
///
/// Surgical rather than regenerating: an XMP packet may carry schemas this
/// engine knows nothing about: a publisher's own, a rights statement, a
/// scanner's settings, and rewriting the packet from the fields modelled here
/// would delete every one of them.
fn rewrite_xmp(packet: &[u8], changes: &BTreeMap<String, Option<String>>) -> Option<Vec<u8>> {
    let text = core::str::from_utf8(packet).ok()?;
    let mut out = text.to_string();

    for (name, value) in changes {
        // The whole element, container and all.
        let open = format!("<{name}");
        let close = format!("</{name}>");
        let replacement = match value {
            None => String::new(),
            Some(value) => {
                let escaped = escape_xml(value);
                match name.as_str() {
                    // A language alternative: a title or a description.
                    "dc:title" | "dc:description" => format!(
                        "<{name}><rdf:Alt><rdf:li xml:lang=\"x-default\">{escaped}</rdf:li></rdf:Alt></{name}>"
                    ),
                    // An ordered list: the authors.
                    "dc:creator" => {
                        format!("<{name}><rdf:Seq><rdf:li>{escaped}</rdf:li></rdf:Seq></{name}>")
                    }
                    _ => format!("<{name}>{escaped}</{name}>"),
                }
            }
        };

        if let Some(start) = out.find(&open) {
            // Either `<name ... />` or `<name ...> ... </name>`.
            let head_end = out[start..].find('>')? + start;
            let self_closing = out[start..head_end].ends_with('/');
            let end = if self_closing {
                head_end + 1
            } else {
                out[start..]
                    .find(&close)
                    .map(|at| start + at + close.len())?
            };
            out.replace_range(start..end, &replacement);
            continue;
        }

        // Not present as an element. It may be an attribute of an
        // `rdf:Description`, which is the other legal spelling.
        let attribute = format!("{name}=\"");
        if let Some(start) = out.find(&attribute) {
            let value_start = start + attribute.len();
            let end = out[value_start..].find('"')? + value_start + 1;
            let attribute_form = match value {
                None => String::new(),
                Some(value) => format!("{name}=\"{}\"", escape_xml(value)),
            };
            out.replace_range(start..end, &attribute_form);
            continue;
        }

        // Absent entirely: add it inside the first `rdf:Description`, which is
        // where every property belongs.
        if replacement.is_empty() {
            continue;
        }
        let description = out.find("<rdf:Description")?;
        let head_end = out[description..].find('>')? + description;
        if out[description..head_end].ends_with('/') {
            // An empty description has to be opened before anything can go in.
            out.replace_range(head_end - 1..head_end + 1, ">");
            out.insert_str(head_end, &format!("{replacement}</rdf:Description>"));
        } else {
            out.insert_str(head_end + 1, &replacement);
        }
    }
    Some(out.into_bytes())
}

fn escape_xml(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(character),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// Apply `edit` to a document's metadata, as an incremental update.
pub fn write_pdf_info(bytes: &[u8], password: &str, edit: &PdfInfoEdit) -> Result<Vec<u8>> {
    let document = PdfDocument::parse_with_password(bytes, password)?;
    ensure_incremental_source(&document)?;

    let next = document.max_object_number().saturating_add(1);
    let mut objects: Vec<(ObjectId, Object)> = Vec::new();
    let mut trailer_extra: Vec<(String, Object)> = Vec::new();

    // ------------------------------------------------------------ `/Info`
    let existing = info_dictionary(&document);
    let mut dict = existing.clone().unwrap_or_default();
    let mut changed: BTreeMap<String, Option<String>> = BTreeMap::new();

    for (key, value, xmp_name) in [
        ("Title", &edit.title, "dc:title"),
        ("Author", &edit.author, "dc:creator"),
        ("Subject", &edit.subject, "dc:description"),
        ("Keywords", &edit.keywords, "pdf:Keywords"),
        ("Creator", &edit.creator, "xmp:CreatorTool"),
        ("Producer", &edit.producer, "pdf:Producer"),
    ] {
        let Some(value) = value else { continue };
        if value.is_empty() {
            dict.remove(key);
            changed.insert(xmp_name.to_string(), None);
        } else {
            dict.set(key, super::annot::text_string(value));
            changed.insert(xmp_name.to_string(), Some(value.clone()));
        }
    }
    for (key, value) in &edit.custom {
        if STANDARD_KEYS.contains(&key.as_str()) {
            return Err(CoreError::Encode(format!(
                "{key} is a standard metadata field and has to be set as one, not as a custom key"
            )));
        }
        if key.is_empty() {
            return Err(CoreError::Encode(
                "a custom metadata key cannot be empty".to_string(),
            ));
        }
        if value.is_empty() {
            dict.remove(key);
        } else {
            dict.set(key.clone(), super::annot::text_string(value));
        }
    }

    if edit.touch_modified {
        if let Some(now) = unix_now() {
            dict.set(
                "ModDate",
                Object::String(pdf_date_from_unix(now).into_bytes(), StringFormat::Literal),
            );
            changed.insert(
                "xmp:ModifyDate".to_string(),
                Some(Utc::from_unix_seconds(now).iso8601()),
            );
        }
    }

    let info_id = match document.trailer.get("Info").and_then(Object::as_reference) {
        Some(id) => id,
        None => {
            // No `/Info` to replace: mint one and point the trailer at it.
            let id = (next, 0);
            trailer_extra.push(("Info".to_string(), Object::Reference(id)));
            id
        }
    };
    objects.push((info_id, Object::Dictionary(dict)));

    // -------------------------------------------------------------- XMP
    if !changed.is_empty() {
        if let Some(reference) = document
            .catalog()
            .and_then(|catalog| catalog.get("Metadata"))
        {
            if let (Some(id), Some(packet)) =
                (reference.as_reference(), document.stream_data(reference))
            {
                if let Some(rewritten) = rewrite_xmp(&packet, &changed) {
                    let mut stream = Dictionary::new();
                    stream.set("Type", Object::Name("Metadata".to_string()));
                    stream.set("Subtype", Object::Name("XML".to_string()));
                    stream.set("Length", Object::Integer(rewritten.len() as i64));
                    objects.push((
                        id,
                        Object::Stream(Stream {
                            dict: stream,
                            raw: rewritten,
                        }),
                    ));
                }
            }
        }
    }

    append_objects_with_trailer(&document, bytes, objects, &trailer_extra)
}

fn unix_now() -> Option<u64> {
    let now = Utc::now()?;
    let days = Utc::to_days(now.year, now.month as i64, now.day as i64);
    if days < 0 {
        return None;
    }
    Some(
        days as u64 * 86_400
            + u64::from(now.hour) * 3_600
            + u64::from(now.minute) * 60
            + u64::from(now.second),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_date_reads_as_an_iso_one() {
        assert_eq!(
            iso_from_pdf_date("D:20260918143000Z").as_deref(),
            Some("2026-09-18T14:30:00Z")
        );
        assert_eq!(
            iso_from_pdf_date("20260918").as_deref(),
            Some("2026-09-18T00:00:00Z")
        );
        assert_eq!(iso_from_pdf_date("nonsense"), None);
    }

    #[test]
    fn a_zone_offset_is_applied_rather_than_ignored() {
        // 14:30 at +01'00' is 13:30 UTC. Ignoring the offset is the kind of
        // wrongness nobody notices and everybody is confused by later.
        assert_eq!(
            iso_from_pdf_date("D:20260918143000+01'00'").as_deref(),
            Some("2026-09-18T13:30:00Z")
        );
        assert_eq!(
            iso_from_pdf_date("D:20260918143000-05'00'").as_deref(),
            Some("2026-09-18T19:30:00Z")
        );
    }

    #[test]
    fn xmp_properties_are_read_as_elements_and_as_attributes() {
        let packet = br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
        <x:xmpmeta xmlns:x="adobe:ns:meta/">
         <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
          <rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"
            xmlns:pdf="http://ns.adobe.com/pdf/1.3/" pdf:Producer="Some Library">
           <dc:title><rdf:Alt><rdf:li xml:lang="x-default">The Title</rdf:li></rdf:Alt></dc:title>
           <dc:creator><rdf:Seq><rdf:li>A Person</rdf:li></rdf:Seq></dc:creator>
          </rdf:Description>
         </rdf:RDF>
        </x:xmpmeta>"#;
        let read = read_xmp(packet);
        assert_eq!(read.get("dc:title").map(String::as_str), Some("The Title"));
        assert_eq!(read.get("dc:creator").map(String::as_str), Some("A Person"));
        assert_eq!(
            read.get("pdf:Producer").map(String::as_str),
            Some("Some Library")
        );
    }

    #[test]
    fn rewriting_xmp_keeps_the_schemas_it_knows_nothing_about() {
        let packet = br#"<rdf:RDF><rdf:Description rdf:about="">
           <dc:title><rdf:Alt><rdf:li>Old</rdf:li></rdf:Alt></dc:title>
           <acme:Ledger>keep me</acme:Ledger>
          </rdf:Description></rdf:RDF>"#;
        let mut changes = BTreeMap::new();
        changes.insert("dc:title".to_string(), Some("New".to_string()));
        let out = rewrite_xmp(packet, &changes).expect("rewritten");
        let text = String::from_utf8(out).expect("utf-8");
        assert!(text.contains("New"), "{text}");
        assert!(!text.contains("Old"), "{text}");
        assert!(
            text.contains("<acme:Ledger>keep me</acme:Ledger>"),
            "a schema this engine does not model was deleted: {text}"
        );
    }

    #[test]
    fn a_property_that_was_not_there_is_added() {
        let packet = br#"<rdf:RDF><rdf:Description rdf:about=""></rdf:Description></rdf:RDF>"#;
        let mut changes = BTreeMap::new();
        changes.insert("pdf:Keywords".to_string(), Some("one two".to_string()));
        let text =
            String::from_utf8(rewrite_xmp(packet, &changes).expect("rewritten")).expect("utf-8");
        assert!(
            text.contains("<pdf:Keywords>one two</pdf:Keywords>"),
            "{text}"
        );
        assert_eq!(
            read_xmp(text.as_bytes())
                .get("pdf:Keywords")
                .map(String::as_str),
            Some("one two")
        );
    }

    #[test]
    fn clearing_a_property_removes_it() {
        let packet = br#"<rdf:RDF><rdf:Description rdf:about="" pdf:Producer="Old"/></rdf:RDF>"#;
        let mut changes = BTreeMap::new();
        changes.insert("pdf:Producer".to_string(), None);
        let text =
            String::from_utf8(rewrite_xmp(packet, &changes).expect("rewritten")).expect("utf-8");
        assert!(!text.contains("Old"), "{text}");
    }

    #[test]
    fn a_value_with_markup_in_it_is_escaped() {
        let packet = br#"<rdf:RDF><rdf:Description rdf:about=""></rdf:Description></rdf:RDF>"#;
        let mut changes = BTreeMap::new();
        changes.insert("pdf:Keywords".to_string(), Some("a < b & c".to_string()));
        let text =
            String::from_utf8(rewrite_xmp(packet, &changes).expect("rewritten")).expect("utf-8");
        assert!(text.contains("a &lt; b &amp; c"), "{text}");
        assert_eq!(
            read_xmp(text.as_bytes())
                .get("pdf:Keywords")
                .map(String::as_str),
            Some("a < b & c"),
            "and it reads back as what was written"
        );
    }
}
