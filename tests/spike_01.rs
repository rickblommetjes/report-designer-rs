//! Spike 1 experiments against genuine Business Central layouts (see `tests/fixtures/README.md`).
//!
//! Tests A to C follow `docs/spike-01-wordcraft.md`. Where WordCraft loses something, the test
//! asserts the loss, so the documented findings stay true to the pinned revision and a
//! WordCraft update that changes them shows up here.

use std::path::PathBuf;
use std::process::Command;

use report_designer_rs::compare::Comparison;
use report_designer_rs::inventory::{Inventory, Severity};
use report_designer_rs::{engine, paragraph_run_sizes};

const INVOICE: &str = "tests/fixtures/bcapps/StandardSalesInvoice.docx";
const NESTED_REPEATERS: &str = "tests/fixtures/bcapps/SubcontractorDispatchListBody.docx";
const CRITICAL: [&str; 7] = [
    "package-parts",
    "custom-xml-parts",
    "relationships",
    "content-control-identity",
    "dataset-bindings",
    "repeating-sections",
    "visible-text",
];

fn fixture(path: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

fn inventory(bytes: &[u8]) -> Inventory {
    Inventory::of(bytes).unwrap()
}

fn failed(comparison: &Comparison) -> Vec<&str> {
    comparison
        .checks
        .iter()
        .filter(|c| !c.passed)
        .map(|c| c.name)
        .collect()
}

#[test]
fn a_inventory_lists_the_business_central_structures() {
    let inv = inventory(&fixture(INVOICE));

    assert!(inv.summary.business_central_layout);
    assert_eq!(
        (
            inv.summary.entries,
            inv.summary.relationships,
            inv.summary.custom_xml_parts
        ),
        (34, 27, 2)
    );
    // Microsoft ships this layout with a reference Business Central refuses on import.
    let codes: Vec<&str> = inv.warnings.iter().map(|w| w.code.as_str()).collect();
    assert_eq!(codes, ["external-template"], "{:?}", inv.warnings);
    assert_eq!(inv.warnings[0].severity, Severity::Error);

    let dataset = inv
        .custom_xml_parts
        .iter()
        .find(|p| p.business_central.is_some())
        .unwrap();
    let report = dataset.business_central.as_ref().unwrap();
    assert_eq!(
        (report.report_name.as_str(), report.report_id.as_str()),
        ("Standard_Sales_Invoice", "1306")
    );
    assert_eq!(dataset.part, "customXml/item1.xml");
    assert_eq!(
        dataset.item_id.as_deref(),
        Some("{AF7A6226-6056-400F-ADDA-E1ADA7C08250}")
    );
    assert_eq!(
        dataset.properties_part.as_deref(),
        Some("customXml/itemProps1.xml")
    );
    assert_eq!(dataset.referenced_from, ["word/document.xml"]);

    let roles: Vec<&str> = inv.stories.iter().map(|s| s.role.as_str()).collect();
    assert_eq!(
        roles,
        [
            "document",
            "footnotes",
            "endnotes",
            "section 1 header default",
            "section 1 footer default",
            "section 1 header first",
            "section 1 footer first",
            "glossary"
        ]
    );

    let body: Vec<_> = inv
        .content_controls
        .iter()
        .filter(|c| c.part == "word/document.xml")
        .collect();
    assert_eq!(body.len(), 80);
    let bound: Vec<_> = body.iter().filter_map(|c| c.binding.as_ref()).collect();
    assert_eq!(bound.len(), 74);
    assert!(
        bound
            .iter()
            .all(|b| b.resolves && b.store_part.as_deref() == Some("customXml/item1.xml")),
        "every binding selects an element of the dataset"
    );
    assert_eq!(
        bound
            .iter()
            .filter(|b| b.element == "w15:dataBinding")
            .count(),
        10
    );

    let lines = body
        .iter()
        .find(|c| c.alias.as_deref() == Some("#Nav: /Header/Line"))
        .unwrap();
    assert_eq!(
        (lines.kind.as_str(), lines.level.as_str()),
        ("repeatingSection", "row")
    );
    assert_eq!(
        lines.tag.as_deref(),
        Some("#Nav: Standard_Sales_Invoice/1306")
    );
    assert_eq!(
        lines.binding.as_ref().unwrap().xpath,
        "/ns0:NavWordReportXmlPart[1]/ns0:Header[1]/ns0:Line"
    );
    let item = body.iter().find(|c| c.parent == Some(lines.index)).unwrap();
    assert_eq!(item.kind, "repeatingSectionItem");

    let json = serde_json::to_value(&inv).unwrap();
    for key in [
        "entries",
        "content_types",
        "relationships",
        "custom_xml_parts",
        "stories",
        "content_controls",
        "warnings",
    ] {
        assert!(
            json[key].is_array() || json[key].is_object(),
            "inventory JSON has `{key}`"
        );
    }
}

#[test]
fn b_round_trip_keeps_report_structures_but_is_not_lossless() {
    let original = fixture(INVOICE);
    let saved = engine::round_trip(&original).unwrap();
    assert_eq!(
        saved,
        engine::round_trip(&original).unwrap(),
        "saving is deterministic"
    );

    let comparison = Comparison::of(&inventory(&original), &inventory(&saved));
    for name in CRITICAL {
        assert!(
            comparison.check(name).passed,
            "{name}: {}",
            comparison.check(name).detail
        );
    }
    assert!(comparison.report_structures_preserved);

    // What the pinned WordCraft revision does not preserve.
    assert!(!comparison.lossless);
    assert_eq!(
        failed(&comparison),
        [
            "content-control-properties",
            "markup-elements",
            "markup-properties"
        ]
    );
    assert_eq!(
        comparison.entries.renamed.len(),
        2,
        "pictures are renamed: {:?}",
        comparison.entries.renamed
    );
    let body = comparison
        .markup
        .iter()
        .find(|m| m.part == "word/document.xml")
        .unwrap();
    assert_eq!(
        body.elements_lost["w:jc"],
        (32, 21),
        "row alignment is dropped"
    );
    assert_eq!(body.properties_lost["w:jc w:val=\"right\""], (32, 21));
    assert_eq!(
        body.elements_lost["a:ln"],
        (1, 0),
        "the picture outline is dropped"
    );
    let footer = comparison
        .markup
        .iter()
        .find(|m| m.part == "word/footer1.xml")
        .unwrap();
    assert_eq!(footer.elements_lost["w:tblCellSpacing"], (2, 0));
}

#[test]
fn b_round_trip_loses_the_innermost_of_five_nested_repeating_sections() {
    let original = fixture(NESTED_REPEATERS);
    let before = inventory(&original);
    assert_eq!(
        (
            before.summary.business_central_layout,
            before.summary.repeating_sections
        ),
        (true, 5)
    );

    let after = inventory(&engine::round_trip(&original).unwrap());
    let comparison = Comparison::of(&before, &after);

    assert!(!comparison.report_structures_preserved);
    assert_eq!(after.summary.repeating_sections, 4);
    assert_eq!(
        before.summary.content_controls - after.summary.content_controls,
        6
    );
    assert!(
        !after
            .content_controls
            .iter()
            .any(|c| c.alias.as_deref() == Some("Repeater: Prod_Order_Component"))
    );
    assert!(!comparison.check("repeating-sections").passed);
    assert!(!comparison.check("content-control-identity").passed);
    assert!(!comparison.check("visible-text").passed);
}

#[test]
fn c_font_size_change_touches_nothing_else() {
    const PARAGRAPH: &str = "CustomerAddress1";
    let original = fixture(INVOICE);
    let modified = engine::set_paragraph_font_size(&original, PARAGRAPH, 14.0).unwrap();

    // The intended change occurred: 14 pt is 28 half-points.
    assert_eq!(paragraph_run_sizes(&original, PARAGRAPH).unwrap(), [[None]]);
    assert_eq!(
        paragraph_run_sizes(&modified, PARAGRAPH).unwrap(),
        [[Some("28".to_string())]]
    );

    // Bindings, custom XML parts and relationships are intact.
    let against_original = Comparison::of(&inventory(&original), &inventory(&modified));
    for name in CRITICAL {
        assert!(
            against_original.check(name).passed,
            "{name}: {}",
            against_original.check(name).detail
        );
    }

    // Unrelated content: next to an unmodified save, the size is the only difference.
    let unmodified = engine::round_trip(&original).unwrap();
    let isolated = Comparison::of(&inventory(&unmodified), &inventory(&modified));
    assert_eq!(isolated.entries.changed, ["word/document.xml"]);
    assert!(
        isolated.entries.removed.is_empty()
            && isolated.entries.added.is_empty()
            && isolated.entries.renamed.is_empty()
    );
    assert!(
        isolated.control_differences.is_empty(),
        "{:?}",
        isolated.control_differences
    );
    let [body] = isolated.markup.as_slice() else {
        panic!("one part differs: {:?}", isolated.markup)
    };
    assert!(body.elements_lost.is_empty() && body.properties_lost.is_empty());
    assert_eq!(
        body.elements_gained.iter().collect::<Vec<_>>(),
        [(&"w:sz".to_string(), &(74, 75))]
    );
    assert_eq!(
        body.properties_gained.iter().collect::<Vec<_>>(),
        [(&"w:sz w:val=\"28\"".to_string(), &(0, 1))]
    );
}

#[test]
fn c_an_ambiguous_or_missing_paragraph_is_refused() {
    let original = fixture(INVOICE);
    assert!(engine::set_paragraph_font_size(&original, "No such paragraph", 14.0).is_err());
    assert!(
        engine::set_paragraph_font_size(&original, "", 14.0).is_err(),
        "many paragraphs are empty"
    );
}

#[test]
fn cli_never_writes_the_input_and_reports_by_exit_status() {
    let dir = std::env::temp_dir().join(format!("rdrs-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("layout.docx");
    let output = dir.join("saved.docx");
    let original = fixture(INVOICE);
    std::fs::write(&input, &original).unwrap();
    let rdrs = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_rdrs"))
            .args(args)
            .output()
            .unwrap()
    };
    let (input_arg, output_arg) = (input.to_str().unwrap(), output.to_str().unwrap());

    let in_place = rdrs(&["roundtrip", input_arg, input_arg, "--force"]);
    assert_eq!(
        in_place.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&in_place.stderr)
    );

    let saved = rdrs(&["roundtrip", input_arg, output_arg]);
    assert_eq!(
        saved.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&saved.stdout)
    );
    assert!(
        String::from_utf8_lossy(&saved.stdout)
            .contains("report structures preserved: yes; lossless: no")
    );
    assert_eq!(
        rdrs(&["roundtrip", input_arg, output_arg]).status.code(),
        Some(2),
        "an existing output needs --force"
    );

    let nested = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(NESTED_REPEATERS);
    assert_eq!(
        rdrs(&["roundtrip", nested.to_str().unwrap(), output_arg, "--force"])
            .status
            .code(),
        Some(1)
    );

    let inspected = rdrs(&["inspect", input_arg]);
    let json: serde_json::Value = serde_json::from_slice(&inspected.stdout).unwrap();
    assert_eq!(json["summary"]["content_controls"], 108);

    assert_eq!(
        std::fs::read(&input).unwrap(),
        original,
        "the input is untouched"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
