//! Spike 6: a layout is drawn with the fonts it carries inside itself (see
//! `docs/spike-06-webassembly.md`).
//!
//! This is a test program of its own, with one test. Fonts added to the engine stay for the
//! life of the process, so drawing this layout would change what the other tests draw with.

use std::path::PathBuf;

use report_designer_rs::{abi, engine, fonts};
use serde_json::{Value, json};

const EMBEDDING: &str = "tests/fixtures/bcapps/SubcDispatchingList.docx";

#[test]
fn a_layout_is_drawn_with_the_fonts_embedded_in_it() {
    let layout = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(EMBEDDING)).unwrap();

    // What the package holds, read without the engine.
    let embedded = fonts::embedded(&layout).unwrap();
    assert!(embedded.problems.is_empty(), "{:?}", embedded.problems);
    let found: Vec<_> = embedded
        .fonts
        .iter()
        .map(|f| (f.family.as_str(), f.style, f.part.as_str(), f.bytes.len()))
        .collect();
    assert_eq!(
        found,
        [
            ("Calibri", "regular", "word/fonts/font1.odttf", 1_681_220),
            (
                "Times New Roman",
                "regular",
                "word/fonts/font2.odttf",
                1_198_496
            ),
            (
                "Times New Roman",
                "bold",
                "word/fonts/font3.odttf",
                1_177_472
            ),
            ("Arial", "regular", "word/fonts/font4.odttf", 1_047_208),
            ("Arial", "bold", "word/fonts/font5.odttf", 991_572),
            (
                "Calibri Light",
                "regular",
                "word/fonts/font6.odttf",
                1_471_248
            ),
        ]
    );
    // Readable: each is a TrueType file, which its part in the package is not.
    assert!(
        embedded
            .fonts
            .iter()
            .all(|f| f.bytes.starts_with(&[0, 1, 0, 0]))
    );

    // Drawn through the byte interface: the fonts are reported, and none of their families is
    // replaced. Whether each was drawn with depends on the fonts installed on the machine.
    let request = json!({"op": "pages", "scale": 1}).to_string();
    let answer = abi::call(&abi::encode(&[request.as_bytes(), &layout]));
    let head: Value = serde_json::from_slice(abi::decode(&answer).unwrap()[0]).unwrap();
    let result = &head["result"];
    assert_eq!(result["font_problems"], json!([]), "{head}");
    let reported = result["embedded_fonts"].as_array().unwrap();
    assert_eq!(reported.len(), 6);
    assert_eq!(
        reported[0],
        json!({"family": "Calibri", "style": "regular", "part": "word/fonts/font1.odttf", "used": reported[0]["used"]})
    );
    let replaced: Vec<&str> = result["substituted_fonts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["requested"].as_str())
        .collect();
    for family in ["Calibri", "Calibri Light", "Arial", "Times New Roman"] {
        assert!(
            !replaced.contains(&family),
            "{family} was replaced: {replaced:?}"
        );
    }

    // A second drawing in the same process finds the fonts there already.
    let again = engine::render_pages(&layout, 1.0).unwrap();
    assert!(again.embedded_fonts.iter().all(|f| !f.used));
    assert!(
        again
            .substituted_fonts
            .iter()
            .all(|(family, _)| !family.starts_with("Calibri") && family != "Arial")
    );
}
