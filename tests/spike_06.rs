//! Spike 6: the library behind one function from bytes to bytes (see
//! `docs/spike-06-webassembly.md`).
//!
//! These tests call that function natively. The same function inside the WebAssembly module is
//! tested from `extension/src/test/`, which asserts the same edit and the same checksum.

use std::path::PathBuf;

use report_designer_rs::compare::Comparison;
use report_designer_rs::inventory::Inventory;
use report_designer_rs::{abi, design, edit, engine, package};
use serde_json::{Value, json};

const INVOICE: &str = "tests/fixtures/bcapps/StandardSalesInvoice.docx";
const DATASET: &str = "tests/fixtures/devsandbox/StandardSalesInvoice-103155.dataset.xml";
/// SHA-256 of the invoice layout after `CustomerAddress1` is set to 14 pt. The extension's test
/// asserts the same value for the WebAssembly module.
const EDITED_SHA256: &str = "52523b64f3ae5f7e6fd60a3c1ba6cf79e88ea9baf2587ce2aabc0ba63cbae1c1";

fn fixture(path: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

/// Sends a request and returns the JSON of the answer and its other parts.
fn call(request: Value, parts: &[&[u8]]) -> (Value, Vec<Vec<u8>>) {
    let head = request.to_string();
    let mut all = vec![head.as_bytes()];
    all.extend_from_slice(parts);
    let answer = abi::call(&abi::encode(&all));
    let decoded = abi::decode(&answer).unwrap();
    (
        serde_json::from_slice(decoded[0]).unwrap(),
        decoded[1..].iter().map(|p| p.to_vec()).collect(),
    )
}

#[test]
fn a_frame_gives_back_its_parts_and_a_damaged_one_is_refused() {
    let parts: [&[u8]; 3] = [b"{}", b"", &[0, 255, 7]];
    let frame = abi::encode(&parts);
    assert_eq!(abi::decode(&frame).unwrap(), parts);
    assert_eq!(abi::decode(&abi::encode(&[])).unwrap(), Vec::<&[u8]>::new());

    for damaged in [
        &frame[..frame.len() - 1],
        &frame[..7],
        &[frame.as_slice(), b"x"].concat(),
        &[255, 255, 255, 255],
        &[],
    ] {
        assert!(abi::decode(damaged).is_err(), "{damaged:?}");
        let answer = abi::call(damaged);
        let head: Value = serde_json::from_slice(abi::decode(&answer).unwrap()[0]).unwrap();
        assert_eq!(head["ok"], false);
    }
}

#[test]
fn a_request_that_is_not_understood_is_answered_with_an_error() {
    let layout = fixture(INVOICE);
    let error = |request: Value, parts: &[&[u8]]| {
        let (head, parts) = call(request, parts);
        assert_eq!((head["ok"].as_bool(), parts.len()), (Some(false), 0));
        head["error"].as_str().unwrap().to_string()
    };
    assert!(error(json!({"op": "save"}), &[]).contains("unknown variant `save`"));
    assert!(error(json!({"op": "inspect", "summary": true}), &[&layout]).contains("unknown field"));
    assert_eq!(
        error(json!({"op": "inspect"}), &[]),
        "expected a layout, got 0 part(s)"
    );
    assert_eq!(
        error(json!({"op": "pages", "scale": 9}), &[&layout]),
        "scale: 9 is not between 0.1 and 8"
    );
    assert!(error(json!({"op": "inspect"}), &[b"not a package"]).contains("not a readable DOCX"));
    // The same refusals as the library gives: an ambiguous target, a size Word does not accept.
    assert!(
        error(
            json!({"op": "edit", "paragraph": "", "font_size": 14}),
            &[&layout]
        )
        .contains("expected exactly one")
    );
    assert!(
        error(
            json!({"op": "edit", "paragraph": "CustomerAddress1", "font_size": 0.3}),
            &[&layout]
        )
        .contains("not a size Word accepts")
    );
}

#[test]
fn an_edit_answers_with_the_layout_the_library_makes_and_how_it_differs() {
    let layout = fixture(INVOICE);
    let (head, parts) = call(
        json!({"op": "edit", "paragraph": "CustomerAddress1", "font_size": 14}),
        &[&layout],
    );
    assert_eq!(head["ok"], true, "{head}");
    let expected = edit::set_paragraph_font_size(&layout, "CustomerAddress1", 14.0).unwrap();
    assert_eq!(parts, [expected.docx]);
    assert_eq!(package::sha256_hex(&parts[0]), EDITED_SHA256);

    let result = &head["result"];
    assert_eq!(result["edit"]["changes"].as_array().unwrap().len(), 2);
    assert_eq!(result["comparison"]["report_structures_preserved"], true);
    assert_eq!(
        result["bytes"]["changed"][0]["hunks"],
        json!([{"offset": 4466, "removed": "", "added": "<w:sz w:val=\"28\"/><w:szCs w:val=\"28\"/>"}])
    );
    assert_eq!(layout, fixture(INVOICE), "the layout is not written");
}

#[test]
fn pages_are_the_ones_the_engine_draws_with_and_without_a_dataset() {
    let layout = fixture(INVOICE);
    let (head, pages) = call(json!({"op": "pages", "scale": 1}), &[&layout]);
    assert_eq!(head["ok"], true, "{head}");
    let drawn = engine::render_pages(&layout, 1.0).unwrap();
    assert_eq!(
        pages,
        drawn
            .pages
            .iter()
            .map(|p| p.png.clone())
            .collect::<Vec<_>>()
    );
    let result = &head["result"];
    assert_eq!(result["pages"][0], json!({"width": 596, "height": 842}));
    assert_eq!(result["binding"], Value::Null);
    assert!(result["timings_ms"]["rendering"].as_f64().unwrap() > 0.0);

    let dataset = fixture(DATASET);
    let (head, filled_pages) = call(json!({"op": "pages", "scale": 1}), &[&layout, &dataset]);
    let result = &head["result"];
    assert!(result["binding"]["bound"].as_u64().unwrap() > 0, "{head}");
    assert_eq!(
        filled_pages.len(),
        result["pages"].as_array().unwrap().len()
    );
    assert_ne!(filled_pages[0], pages[0], "the values are drawn");
    assert!(result["timings_ms"]["dataset"].is_number());

    // The same operation without drawing gives the filled layout itself.
    let (head, filled) = call(json!({"op": "fill"}), &[&layout, &dataset]);
    assert_eq!(head["result"]["bound"], result["binding"]["bound"]);
    assert!(filled[0].starts_with(b"PK"));
}

#[test]
fn the_operations_that_judge_a_layout_answer_as_the_library_does() {
    let layout = fixture(INVOICE);
    let (head, _) = call(json!({"op": "inspect"}), &[&layout]);
    assert_eq!(head["result"]["summary"]["business_central_layout"], true);
    let (head, _) = call(json!({"op": "neutral"}), &[&layout]);
    assert_eq!(head["result"]["problems"], json!([]));
    let (head, _) = call(json!({"op": "compare"}), &[&layout, &layout]);
    assert_eq!(head["result"]["report_structures_preserved"], true);
    let (head, _) = call(json!({"op": "compare", "bytes": true}), &[&layout, &layout]);
    assert_eq!(head["result"]["changed"], json!([]));
    let (head, parts) = call(json!({"op": "importable"}), &[&layout]);
    assert_eq!(head["ok"], true);
    assert_eq!(parts.len(), 1);
    let (head, _) = call(json!({"op": "dataset"}), &[&fixture(DATASET)]);
    assert_eq!(head["result"]["report"]["report_id"], "1306");

    // A file that is not a font adds no face and is not an error.
    let (head, _) = call(json!({"op": "fonts"}), &[b"not a font"]);
    assert_eq!(head["result"], json!({"files": 1, "faces": 0}));
}

#[test]
fn the_design_view_can_show_picture_fields_as_boxes_on_a_copy() {
    let layout = fixture(INVOICE);
    let (plain, plain_pages) = call(json!({"op": "pages", "scale": 1}), &[&layout]);
    let (marked, marked_pages) = call(
        json!({"op": "pages", "scale": 1, "mark_picture_fields": true}),
        &[&layout],
    );
    assert_eq!(plain["result"]["picture_fields"], Value::Null);
    // The invoice has a picture field in its body and one in a header.
    assert_eq!(
        marked["result"]["picture_fields"],
        json!({"marked": 2, "skipped": []}),
        "{marked}"
    );
    assert_eq!(plain_pages.len(), marked_pages.len());
    assert_ne!(plain_pages, marked_pages, "the boxes are drawn");

    // What is drawn is a copy with one picture part more per size of box, and the fields of the
    // layout are what they were.
    let copy = design::mark_picture_fields(&layout).unwrap();
    assert_eq!(copy.report.marked, 2);
    let (before, after) = (
        Inventory::of(&layout).unwrap(),
        Inventory::of(&copy.docx).unwrap(),
    );
    assert!(after.summary.entries > before.summary.entries);
    assert!(Comparison::of(&before, &after).report_structures_preserved);
    assert_eq!(
        copy.docx,
        design::mark_picture_fields(&layout).unwrap().docx
    );
    assert_eq!(layout, fixture(INVOICE), "the layout is not written");

    // With a dataset the pictures are the data's, and nothing is marked.
    let (filled, _) = call(
        json!({"op": "pages", "scale": 1, "mark_picture_fields": true}),
        &[&layout, &fixture(DATASET)],
    );
    assert_eq!(filled["result"]["picture_fields"], Value::Null);
}
