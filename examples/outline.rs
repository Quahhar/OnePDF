//! What the engine makes of a document's outline.
//!
//!   cargo run --example outline -- <file.pdf> [password]
//!
//! Reads the bookmark tree and says what is there, or, more usefully, why it
//! refuses to edit it. A refusal reaches the user as one line in a panel, and
//! one line is rarely enough to tell which bookmark in a file of two hundred
//! is the problem.

use one_pdf::codec::pdf::document::PdfDocument;
use one_pdf::codec::pdf::navigation::PdfNavigation;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: outline <file.pdf> [password]");
        std::process::exit(2);
    };
    let password = args.next().unwrap_or_default();
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
        eprintln!("{path}: {error}");
        std::process::exit(1);
    });

    let document = match PdfDocument::parse_with_password(&bytes, &password) {
        Ok(document) => document,
        Err(error) => {
            eprintln!("could not open {path}: {error}");
            std::process::exit(1);
        }
    };

    let navigation = PdfNavigation::read(&document);
    println!("{} bookmark(s)", navigation.bookmarks.len());
    for bookmark in &navigation.bookmarks {
        let depth = depth_of(&navigation, bookmark.parent_id);
        println!(
            "{:indent$}{} [{}] -> {:?}",
            "",
            bookmark.title,
            bookmark.id,
            bookmark.target,
            indent = depth * 2
        );
    }
    match navigation.outline_refusal() {
        Some(reason) => println!("\nthe outline cannot be edited: {reason}"),
        None => println!("\nthe outline can be edited"),
    }
    match navigation.destination_refusal() {
        Some(reason) => println!("named destinations cannot be edited: {reason}"),
        None => println!("named destinations can be edited"),
    }
}

fn depth_of(navigation: &PdfNavigation, parent: Option<u32>) -> usize {
    let mut depth = 0;
    let mut current = parent;
    while let Some(id) = current {
        depth += 1;
        current = navigation
            .bookmarks
            .iter()
            .find(|bookmark| bookmark.id == id)
            .and_then(|bookmark| bookmark.parent_id);
        if depth > 64 {
            break;
        }
    }
    depth
}
