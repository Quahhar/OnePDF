//! Drawing PDF pages to pixels: roadmap item K1.

use one_pdf::codec::pdf::raster::{
    page_count, render_page, render_page_region, to_png, PdfRenderRegion,
};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("missing fixture {path}: {error}"))
}

/// Pixels that are not the white background.
fn ink(page: &one_pdf::codec::pdf::raster::RenderedPage) -> usize {
    page.pixels
        .chunks(4)
        .filter(|pixel| pixel[0] < 200 || pixel[1] < 200 || pixel[2] < 200)
        .count()
}

#[test]
fn a_page_of_text_comes_out_with_ink_on_it() {
    let page = render_page(&fixture("titan-sample.pdf"), 0, 1.0).expect("render");
    assert_eq!((page.width, page.height), (612, 792));
    assert_eq!(page.pixels.len(), 612 * 792 * 4);
    // The bar that matters: a renderer that silently draws nothing returns a
    // perfectly valid, perfectly blank image.
    assert!(
        ink(&page) > 500,
        "the page came out nearly blank: {} inked pixels",
        ink(&page)
    );
}

#[test]
fn the_scale_changes_the_size_and_keeps_the_shape() {
    let full = render_page(&fixture("titan-sample.pdf"), 0, 1.0).expect("render");
    let half = render_page(&fixture("titan-sample.pdf"), 0, 0.5).expect("render");
    assert_eq!((half.width, half.height), (306, 396));
    // Same page, quarter the area, so roughly a quarter of the ink. Wide bounds
    // because anti-aliasing at a smaller scale spreads a stroke over fewer,
    // darker pixels rather than scaling linearly.
    let ratio = ink(&half) as f64 / ink(&full) as f64;
    assert!(
        (0.1..0.6).contains(&ratio),
        "the smaller render is not a smaller version of the same page: ratio {ratio}"
    );
}

#[test]
fn a_tile_holds_exactly_the_pixels_the_whole_page_has_there() {
    // K1. A tile is only useful if it is the *same* picture, offset: an
    // implementation that rendered the page's top-left corner every time would
    // look plausible in isolation and tile a document wrongly.
    let bytes = fixture("titan-sample.pdf");
    let whole = render_page(&bytes, 0, 1.0).expect("whole page");
    let region = PdfRenderRegion {
        left: 40,
        top: 60,
        width: 50,
        height: 30,
    };
    let tile = render_page_region(&bytes, "", 0, 1.0, region).expect("tile");
    assert_eq!((tile.width, tile.height), (50, 30));

    for row in 0..tile.height {
        let from_tile = &tile.pixels[(row * tile.width * 4) as usize..][..tile.width as usize * 4];
        let start = (((region.top + row) * whole.width + region.left) * 4) as usize;
        let from_page = &whole.pixels[start..start + tile.width as usize * 4];
        assert_eq!(
            from_tile, from_page,
            "row {row} of the tile is not the page"
        );
    }
}

#[test]
fn a_tile_at_the_edge_is_clamped_and_one_outside_refuses() {
    // Tiling a page must not need the caller to special-case the last row and
    // column; a gap there is exactly the bug this prevents.
    let bytes = fixture("titan-sample.pdf");
    let whole = render_page(&bytes, 0, 1.0).expect("whole page");
    let clamped = render_page_region(
        &bytes,
        "",
        0,
        1.0,
        PdfRenderRegion {
            left: whole.width - 10,
            top: whole.height - 5,
            width: 400,
            height: 400,
        },
    )
    .expect("an oversized edge tile is clamped, not refused");
    assert_eq!((clamped.width, clamped.height), (10, 5));

    assert!(render_page_region(
        &bytes,
        "",
        0,
        1.0,
        PdfRenderRegion {
            left: whole.width,
            top: 0,
            width: 10,
            height: 10,
        },
    )
    .is_err());
}

#[test]
fn every_page_of_a_document_can_be_drawn() {
    let bytes = fixture("titan-sample.pdf");
    let count = page_count(&bytes).expect("count");
    assert_eq!(count, 3);
    for index in 0..count {
        let page = render_page(&bytes, index, 0.5)
            .unwrap_or_else(|error| panic!("page {index} did not render: {error}"));
        assert!(page.width > 0 && page.height > 0);
    }
    let error = render_page(&bytes, count, 0.5).expect_err("there is no page past the last");
    assert!(error.to_string().contains("no page"), "{error}");
}

#[test]
fn the_awkward_fixtures_all_render() {
    // Every one of these is in the tree because it broke something. A renderer
    // that handles the easy files and not these is not usable on real
    // documents. The two marked below are exactly where the other candidate
    // library failed: see `AGENTS.md` §4b.
    for name in [
        "titan-inherit.pdf",   // /Resources inherited, plus a null and a dangling one
        "titan-sample.pdf",    // an inline image whose data contains `EI`
        "titan-damaged.pdf",   // a broken cross-reference table
        "titan-encrypted.pdf", // password-protected, empty user password
        "titan-forms.pdf",
        "titan-rotated.pdf",
        "titan-xrefstream.pdf",
        "titan-pagetree.pdf",
    ] {
        let page = render_page(&fixture(name), 0, 0.5)
            .unwrap_or_else(|error| panic!("{name} did not render: {error}"));
        assert!(
            page.width > 0 && page.height > 0,
            "{name} rendered to nothing"
        );
    }
}

#[test]
fn a_file_needing_a_password_says_so() {
    let error = render_page(&fixture("titan-encrypted-userpw.pdf"), 0, 1.0)
        .expect_err("a protected page cannot be drawn without the password");
    assert!(
        error.to_string().contains("password"),
        "the refusal should name the password as the reason: {error}"
    );
}

#[test]
fn an_absurd_scale_is_refused_before_it_allocates() {
    // A page may declare itself metres across, and the scale comes from the
    // caller. Multiplying the two without a cap is how one document makes the
    // app die trying to allocate before it draws anything.
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(
            render_page(&fixture("titan-sample.pdf"), 0, scale).is_err(),
            "a scale of {scale} should be refused"
        );
    }
    let error = render_page(&fixture("titan-sample.pdf"), 0, 90.0)
        .expect_err("a page that large should be refused");
    assert!(error.to_string().contains("pixels"), "{error}");
}

#[test]
fn a_rendered_page_encodes_as_a_readable_png() {
    let page = render_page(&fixture("titan-sample.pdf"), 0, 0.25).expect("render");
    let png = to_png(&page).expect("encode");

    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "not a PNG signature");
    assert_eq!(&png[12..16], b"IHDR", "the header chunk is not first");
    // The dimensions are in the header, big-endian, right after the tag.
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
    assert_eq!((width, height), (page.width, page.height));
    assert!(
        png.ends_with(b"IEND\xae\x42\x60\x82"),
        "the file does not end with a well-formed IEND chunk"
    );
}

#[test]
fn a_pattern_meant_to_be_painted_once_is_drawn_once_without_a_giant_tile() {
    // mPDF fills a header with a tiling pattern it means to paint once, and
    // says so with `/XStep 99999 /YStep 99999`. The renderer made the tile's
    // cell as big as the step allowed, 65535 pixels a side: a 17 GB allocation
    // that aborted the process on the first page of a real report.
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R \
         /Resources << /Pattern << /P1 5 0 R >> >> >>"
            .to_string(),
        {
            let data = "/Pattern cs /P1 scn 0 0 200 200 re f";
            format!("<< /Length {} >>\nstream\n{data}\nendstream", data.len())
        },
        {
            let data = "0 0 1 rg 0 0 40 40 re f";
            format!(
                "<< /Type /Pattern /PatternType 1 /PaintType 1 /TilingType 2 \
                 /BBox [0 0 40 40] /XStep 99999 /YStep 99999 /Matrix [1 0 0 1 20 20] \
                 /Resources << >> /Length {} >>\nstream\n{data}\nendstream",
                data.len()
            )
        },
    ];
    let mut pdf = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );

    let page = render_page(&pdf, 0, 2.0).expect("render");
    let blue = |x: usize, y: usize| {
        let at = (y * page.width as usize + x) * 4;
        let pixel = &page.pixels[at..at + 3];
        pixel[2] > 200 && pixel[0] < 60 && pixel[1] < 60
    };
    // The tile, once: 40 points square, 20 in from the bottom-left corner.
    assert!(blue(80, 320), "the tile is not where the pattern puts it");
    let painted = (0..page.height as usize)
        .flat_map(|y| (0..page.width as usize).map(move |x| (x, y)))
        .filter(|&(x, y)| blue(x, y))
        .count();
    assert!(
        (5_900..=6_900).contains(&painted),
        "one 80-pixel tile covers 6400 pixels; {painted} are blue"
    );
}
