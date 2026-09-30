//! The ZIP package every Office file is: its parts, and the relationships
//! that say which part is which.
//!
//! An Office file finds its own pieces through relationships rather than
//! fixed names: `word/document.xml` is where Word puts the body, but the
//! package's `_rels/.rels` is what says so, so every lookup here goes through
//! them, and a file another program laid out differently still opens.

use std::io::{Cursor, Read, Write};

use quick_xml::events::Event;
use quick_xml::Reader;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::codec::limits::{MAX_ARCHIVE_BYTES, MAX_PART_BYTES};
use crate::core::error::{CoreError, Result};

/// One relationship of a part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relationship {
    pub id: String,
    /// The last segment of the relationship type: `image`, `slideLayout`,
    /// `officeDocument`. The namespaces before it differ between strict and
    /// transitional files; the name does not.
    pub kind: String,
    /// The target as a path inside the package, already resolved against the
    /// part that points to it. An external target is kept as written.
    pub target: String,
    pub external: bool,
}

pub struct Package<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    read_so_far: u64,
}

impl<'a> Package<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self> {
        let archive = ZipArchive::new(Cursor::new(bytes)).map_err(|error| {
            CoreError::Decode(format!("this is not an Office file (its ZIP package cannot be read: {error})"))
        })?;
        Ok(Package {
            archive,
            read_so_far: 0,
        })
    }

    pub fn has(&self, name: &str) -> bool {
        self.archive.index_for_name(name).is_some()
    }

    /// A part's bytes, or `None` when the package has no such part.
    ///
    /// Sizes are checked as the part is inflated, not as the archive claims
    /// them: a ZIP says whatever it likes about its sizes, and a small file
    /// that inflates to gigabytes is the oldest trick there is.
    pub fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        let name = name.trim_start_matches('/');
        let Some(index) = self.archive.index_for_name(name) else {
            return Ok(None);
        };
        let file = self
            .archive
            .by_index(index)
            .map_err(|error| CoreError::Decode(format!("the part {name} cannot be read: {error}")))?;
        let mut out = Vec::new();
        let limit = MAX_PART_BYTES.min(MAX_ARCHIVE_BYTES.saturating_sub(self.read_so_far));
        file.take(limit + 1)
            .read_to_end(&mut out)
            .map_err(|error| CoreError::Decode(format!("the part {name} cannot be inflated: {error}")))?;
        if out.len() as u64 > limit {
            return Err(CoreError::Decode(format!(
                "the part {name} inflates to more than this file could reasonably hold, so it was not read"
            )));
        }
        self.read_so_far += out.len() as u64;
        Ok(Some(out))
    }

    /// The relationships of `part` (`""` for the package's own).
    pub fn relationships(&mut self, part: &str) -> Result<Vec<Relationship>> {
        let part = part.trim_start_matches('/');
        let (directory, file) = match part.rfind('/') {
            Some(slash) => (&part[..slash], &part[slash + 1..]),
            None => ("", part),
        };
        let rels = if directory.is_empty() {
            format!("_rels/{file}.rels")
        } else {
            format!("{directory}/_rels/{file}.rels")
        };
        let Some(xml) = self.read(&rels)? else {
            return Ok(Vec::new());
        };
        parse_relationships(&xml, part)
    }

    /// The part a package's relationship of `kind` points to: the document
    /// body of a Word file, the workbook, the presentation.
    pub fn main_part(&mut self, kind: &str) -> Result<Option<String>> {
        Ok(self
            .relationships("")?
            .into_iter()
            .find(|relationship| relationship.kind == kind && !relationship.external)
            .map(|relationship| relationship.target))
    }
}

fn parse_relationships(xml: &[u8], source: &str) -> Result<Vec<Relationship>> {
    let mut reader = Reader::from_reader(xml);
    let mut buffer = Vec::new();
    let mut out = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element) | Event::Empty(element))
                if element.local_name().as_ref() == b"Relationship" =>
            {
                let mut id = String::new();
                let mut kind = String::new();
                let mut target = String::new();
                let mut external = false;
                for attribute in element.attributes().flatten() {
                    let value = attribute
                        .decoded_and_normalized_value(quick_xml::XmlVersion::default(), reader.decoder())
                        .map(|value| value.into_owned())
                        .unwrap_or_else(|_| String::from_utf8_lossy(&attribute.value).into_owned());
                    match attribute.key.local_name().as_ref() {
                        b"Id" => id = value,
                        b"Type" => kind = value.rsplit('/').next().unwrap_or_default().to_string(),
                        b"Target" => target = value,
                        b"TargetMode" => external = value.eq_ignore_ascii_case("External"),
                        _ => {}
                    }
                }
                let target = if external { target } else { resolve(source, &target) };
                out.push(Relationship {
                    id,
                    kind,
                    target,
                    external,
                });
            }
            Ok(Event::Eof) => break,
            Err(error) => {
                return Err(CoreError::Decode(format!(
                    "the relationships of {source} are malformed: {error}"
                )))
            }
            _ => {}
        }
        buffer.clear();
    }
    Ok(out)
}

/// A relationship target resolved against the part that holds it:
/// `../media/image1.png` from `word/document.xml` is `media/image1.png` under
/// `word/`, and a target starting with `/` is from the package root.
pub fn resolve(source: &str, target: &str) -> String {
    let target = target.split('#').next().unwrap_or(target);
    let target = percent_decode(target);
    let mut segments: Vec<&str> = if let Some(absolute) = target.strip_prefix('/') {
        return normalise(absolute.split('/').collect());
    } else {
        source.split('/').collect()
    };
    segments.pop();
    segments.extend(target.split('/'));
    normalise(segments)
}

fn normalise(segments: Vec<&str>) -> String {
    let mut out: Vec<&str> = Vec::new();
    for segment in segments {
        match segment {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.join("/")
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(value) = u8::from_str_radix(&text[index + 1..index + 3], 16) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Writes a package part by part.
pub struct PackageWriter {
    zip: ZipWriter<Cursor<Vec<u8>>>,
}

impl Default for PackageWriter {
    fn default() -> Self {
        Self::new()
    }
}

impl PackageWriter {
    pub fn new() -> Self {
        PackageWriter {
            zip: ZipWriter::new(Cursor::new(Vec::new())),
        }
    }

    pub fn add(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        // Pictures are already compressed; deflating them again only costs time.
        let already_compressed = [".png", ".jpg", ".jpeg"].iter().any(|ending| name.ends_with(ending));
        let options = SimpleFileOptions::default().compression_method(if already_compressed {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        });
        self.zip
            .start_file(name, options)
            .map_err(|error| CoreError::Encode(format!("cannot add {name} to the package: {error}")))?;
        self.zip
            .write_all(bytes)
            .map_err(|error| CoreError::Encode(format!("cannot write {name}: {error}")))
    }

    pub fn finish(self) -> Result<Vec<u8>> {
        self.zip
            .finish()
            .map(Cursor::into_inner)
            .map_err(|error| CoreError::Encode(format!("cannot finish the package: {error}")))
    }
}

/// Text escaped for an XML attribute or element.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // XML 1.0 cannot carry most control characters at all, escaped or
            // not; a tab, a newline and a return are the exceptions.
            '\t' | '\n' | '\r' => out.push(character),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_resolve_against_the_part_that_names_them() {
        assert_eq!(resolve("word/document.xml", "media/image1.png"), "word/media/image1.png");
        assert_eq!(resolve("ppt/slides/slide1.xml", "../slideLayouts/slideLayout2.xml"), "ppt/slideLayouts/slideLayout2.xml");
        assert_eq!(resolve("", "word/document.xml"), "word/document.xml");
        assert_eq!(resolve("xl/workbook.xml", "/xl/worksheets/sheet1.xml"), "xl/worksheets/sheet1.xml");
        assert_eq!(resolve("word/document.xml", "media/my%20picture.png"), "word/media/my picture.png");
    }

    #[test]
    fn a_written_package_reads_back() {
        let mut writer = PackageWriter::new();
        writer.add("a/b.xml", b"<x/>").unwrap();
        writer.add("_rels/.rels", br#"<Relationships><Relationship Id="rId1" Type="http://x/officeDocument" Target="a/b.xml"/></Relationships>"#).unwrap();
        let bytes = writer.finish().unwrap();
        let mut package = Package::open(&bytes).unwrap();
        assert_eq!(package.main_part("officeDocument").unwrap().as_deref(), Some("a/b.xml"));
        assert_eq!(package.read("a/b.xml").unwrap().as_deref(), Some(&b"<x/>"[..]));
        assert!(package.read("missing").unwrap().is_none());
    }
}
