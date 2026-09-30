//! Write the font library the engine carries, from faces `tools/fontlibrary`
//! chose and downloaded.
//!
//!     py tools/fontlibrary/build.py <cache-dir>
//!     cargo run --release --example fontlibrary -- <cache-dir>/faces.tsv
//!
//! Every face is checked against its SHA-256, read for the characters it has,
//! and its regular and italic faces drawn letter by letter, as are the twelve
//! standard faces, so printed type can be matched against the whole library
//! without fetching it. Writes `src/codec/pdf/library/catalogue.tsv` and
//! `shapes.bin`, or into the directory given with `--out`.

use std::collections::HashMap;
use std::path::PathBuf;

use one_pdf::codec::pdf::library::{
    measure_for_catalogue, measure_standard_for_catalogue, pack_shapes,
};
use sha2::{Digest, Sha256};

const STANDARD: [&str; 12] = [
    "Helvetica",
    "Helvetica-Bold",
    "Helvetica-Oblique",
    "Helvetica-BoldOblique",
    "Times-Roman",
    "Times-Bold",
    "Times-Italic",
    "Times-BoldItalic",
    "Courier",
    "Courier-Bold",
    "Courier-Oblique",
    "Courier-BoldOblique",
];

fn main() {
    let mut args = std::env::args().skip(1);
    let mut faces: Option<PathBuf> = None;
    let mut out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/codec/pdf/library");
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = PathBuf::from(args.next().expect("--out needs a directory")),
            _ => faces = Some(PathBuf::from(arg)),
        }
    }
    let faces = faces.expect("usage: fontlibrary <faces.tsv> [--out <dir>]");
    let list = std::fs::read_to_string(&faces).expect("read the faces list");

    // Each family's weight nearest the regular, upright and italic: the faces
    // whose letters are pictured. Its bold is fetched with it when chosen.
    let mut pictured: HashMap<(String, bool), u16> = HashMap::new();
    let rows: Vec<Vec<String>> = list
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| line.split('\t').map(str::to_string).collect())
        .collect();
    for row in &rows {
        let weight: u16 = row[4].parse().expect("weight");
        let key = (row[0].clone(), row[5] == "1");
        let entry = pictured.entry(key).or_insert(weight);
        if weight.abs_diff(400) < entry.abs_diff(400) {
            *entry = weight;
        }
    }

    let mut catalogue = String::from(
        "# The font library: a face to a line. Written by examples/fontlibrary.rs from faces\n\
         # tools/fontlibrary chose; do not edit by hand. Columns: family, category, classes,\n\
         # families it stands in for, weight, italic, size, SHA-256, URL, characters (hex ranges).\n",
    );
    let mut shapes: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0u64;
    for row in &rows {
        let [family, category, classes, alike, weight, italic, bytes, sha256, url, file] =
            row.as_slice()
        else {
            panic!("a faces line has {} fields: {row:?}", row.len());
        };
        let program = std::fs::read(file).unwrap_or_else(|error| panic!("{file}: {error}"));
        let digest: String = Sha256::digest(&program)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(
            &digest, sha256,
            "{family} {weight}: the file is not the one listed"
        );
        let (covers, encoded) = match measure_for_catalogue(&program) {
            Ok(measured) => measured,
            Err(error) => {
                eprintln!("{family} {weight}{italic}: left out: {error}");
                continue;
            }
        };
        let weight_value: u16 = weight.parse().expect("weight");
        let is_italic = italic == "1";
        if pictured.get(&(family.clone(), is_italic)) == Some(&weight_value) {
            let id = format!("{family}:{weight}{}", if is_italic { "i" } else { "" });
            shapes.push((id, encoded));
        }
        total += program.len() as u64;
        catalogue.push_str(
            &[
                family.as_str(),
                category,
                classes,
                alike,
                weight,
                italic,
                bytes,
                sha256,
                url,
                &covers,
            ]
            .join("\t"),
        );
        catalogue.push('\n');
    }
    for name in STANDARD {
        let encoded = measure_standard_for_catalogue(name)
            .unwrap_or_else(|| panic!("the standard face {name} could not be drawn"));
        shapes.push((format!("@{name}"), encoded));
    }
    let packed = pack_shapes(&shapes).expect("pack the shapes");
    std::fs::create_dir_all(&out).expect("make the output directory");
    std::fs::write(out.join("catalogue.tsv"), &catalogue).expect("write the catalogue");
    std::fs::write(out.join("shapes.bin"), &packed).expect("write the shapes");
    eprintln!(
        "{} faces ({:.1} MB to fetch in all), {} pictured; catalogue {} KB, shapes {} KB",
        catalogue
            .lines()
            .filter(|line| !line.starts_with('#'))
            .count(),
        total as f64 / 1e6,
        shapes.len(),
        catalogue.len() / 1024,
        packed.len() / 1024
    );
}
