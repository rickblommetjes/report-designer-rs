//! Spike 2: WordCraft's layout and rendering used as libraries (see `docs/spike-02-preview.md`).
//!
//! The fonts on the machine decide line breaks and page count, so these tests assert only what
//! holds everywhere. The comparison with Word in the findings was done by hand.

use std::path::PathBuf;

use report_designer_rs::engine;

fn invoice() -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/bcapps/StandardSalesInvoice.docx"),
    )
    .unwrap()
}

#[test]
fn a_layout_page_renders_to_a_png_of_the_paper_size() {
    let layout = invoice();
    let page = engine::render_page(&layout, 1, 2.0).unwrap();

    assert!(page.png.starts_with(b"\x89PNG\r\n\x1a\n"));
    // A4 is 595.35 by 841.95 pt; at two pixels per point that is 1191 by 1684.
    assert_eq!((page.width, page.height), (1191, 1684));
    assert!(page.pages >= 1);
    assert!(
        page.png.len() > 20_000,
        "the page is not blank: {} bytes",
        page.png.len()
    );

    assert_eq!(
        page.png,
        engine::render_page(&layout, 1, 2.0).unwrap().png,
        "rendering is deterministic"
    );
    let half = engine::render_page(&layout, 1, 1.0).unwrap();
    assert_eq!((half.width, half.height), (596, 842));
}

#[test]
fn a_page_that_does_not_exist_is_an_error() {
    let layout = invoice();
    let pages = engine::render_page(&layout, 1, 1.0).unwrap().pages;
    assert!(engine::render_page(&layout, pages + 1, 1.0).is_err());
    assert!(engine::render_page(&layout, 0, 1.0).is_err());
}
