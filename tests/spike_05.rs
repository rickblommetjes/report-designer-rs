//! Spike 5: editing a layout on its own XML (see `docs/spike-05-direct-edit.md`).
//!
//! The edit is tested on Microsoft's invoice layout. Variations of run structure are covered by
//! the unit tests of `edit`, on small synthetic markup.

use std::path::PathBuf;

use report_designer_rs::bind;
use report_designer_rs::bytediff::{ByteDiff, Hunk};
use report_designer_rs::compare::Comparison;
use report_designer_rs::dataset::Dataset;
use report_designer_rs::inventory::Inventory;
use report_designer_rs::{edit, engine, importable, paragraph_run_sizes};

const INVOICE: &str = "tests/fixtures/bcapps/StandardSalesInvoice.docx";
const NESTED_REPEATERS: &str = "tests/fixtures/bcapps/SubcontractorDispatchListBody.docx";
const DATASET: &str = "tests/fixtures/devsandbox/StandardSalesInvoice-103155.dataset.xml";
const PARAGRAPH: &str = "CustomerAddress1";

fn fixture(path: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

fn inventory(bytes: &[u8]) -> Inventory {
    Inventory::of(bytes).unwrap()
}

#[test]
fn the_edit_adds_two_properties_and_changes_no_other_byte() {
    let original = fixture(INVOICE);
    let edited = edit::set_paragraph_font_size(&original, PARAGRAPH, 14.0).unwrap();

    // What was asked: 14 pt is 28 half-points, for Latin and for complex-script text.
    assert_eq!(
        (
            edited.report.part.as_str(),
            edited.report.paragraph,
            edited.report.runs
        ),
        ("word/document.xml", 1, 1)
    );
    let changes: Vec<_> = edited
        .report
        .changes
        .iter()
        .map(|c| (c.property, c.before.as_deref(), c.after.as_str()))
        .collect();
    assert_eq!(changes, [("w:sz", None, "28"), ("w:szCs", None, "28")]);
    assert_eq!(paragraph_run_sizes(&original, PARAGRAPH).unwrap(), [[None]]);
    assert_eq!(
        paragraph_run_sizes(&edited.docx, PARAGRAPH).unwrap(),
        [[Some("28".to_string())]]
    );

    // Bytes: 33 of 34 entries are identical; the other differs by one insertion of 38 bytes.
    let bytes = ByteDiff::of(&original, &edited.docx).unwrap();
    assert_eq!(
        (bytes.identical, bytes.removed.len(), bytes.added.len()),
        (33, 0, 0)
    );
    let [document] = bytes.changed.as_slice() else {
        panic!("{:?}", bytes.changed)
    };
    assert_eq!(
        (
            document.name.as_str(),
            document.bytes_after - document.bytes_before
        ),
        ("word/document.xml", 38)
    );
    assert_eq!(
        document.hunks,
        [Hunk {
            offset: 4466,
            removed: String::new(),
            added: r#"<w:sz w:val="28"/><w:szCs w:val="28"/>"#.into()
        }]
    );

    // Structure: every check passes but the one that counts property values, and that one
    // reports the two added properties and nothing else.
    let comparison = Comparison::of(&inventory(&original), &inventory(&edited.docx));
    let failed: Vec<_> = comparison
        .checks
        .iter()
        .filter(|c| !c.passed)
        .map(|c| c.name)
        .collect();
    assert_eq!(failed, ["markup-properties"], "{}", comparison.report());
    assert!(comparison.control_differences.is_empty());
    let [markup] = comparison.markup.as_slice() else {
        panic!("{:?}", comparison.markup)
    };
    assert!(markup.elements_lost.is_empty() && markup.properties_lost.is_empty());
    assert_eq!(
        markup.properties_gained.keys().collect::<Vec<_>>(),
        ["w:sz w:val=\"28\"", "w:szCs w:val=\"28\""]
    );
    assert!(
        markup
            .properties_gained
            .values()
            .all(|(before, after)| after - before == 1)
    );

    assert_eq!(original, fixture(INVOICE), "the layout is not written");
}

#[test]
fn the_edit_is_deterministic_and_applying_it_again_changes_nothing() {
    let original = fixture(INVOICE);
    let once = edit::set_paragraph_font_size(&original, PARAGRAPH, 14.0).unwrap();
    assert_eq!(
        once.docx,
        edit::set_paragraph_font_size(&original, PARAGRAPH, 14.0)
            .unwrap()
            .docx
    );

    let twice = edit::set_paragraph_font_size(&once.docx, PARAGRAPH, 14.0).unwrap();
    assert!(twice.report.changes.is_empty());
    assert!(ByteDiff::of(&once.docx, &twice.docx).unwrap().is_empty());
}

#[test]
fn a_target_that_is_missing_or_ambiguous_is_refused() {
    let original = fixture(INVOICE);
    let error = |text: &str| {
        edit::set_paragraph_font_size(&original, text, 14.0)
            .err()
            .unwrap()
            .to_string()
    };
    assert_eq!(
        error("No such paragraph"),
        "edit: 0 paragraphs have the text `No such paragraph`; expected exactly one"
    );
    assert!(
        error("").starts_with("edit: ") && error("").contains("expected exactly one"),
        "many paragraphs are empty"
    );
}

#[test]
fn an_edit_leaves_the_external_template_reference_alone() {
    let original = fixture(INVOICE);
    let references = importable::external_templates(&original).unwrap();
    assert_eq!(references.len(), 1);
    assert_eq!(
        (
            references[0].rels_part.as_str(),
            references[0].id.as_str(),
            references[0].source_part.as_str()
        ),
        ("word/_rels/settings.xml.rels", "rId1", "word/settings.xml")
    );

    let edited = edit::set_paragraph_font_size(&original, PARAGRAPH, 14.0).unwrap();
    assert_eq!(
        importable::external_templates(&edited.docx).unwrap(),
        references
    );
}

#[test]
fn the_import_repair_removes_the_template_reference_and_nothing_else() {
    let original = fixture(INVOICE);
    let repaired = importable::remove_external_templates(&original).unwrap();

    let removed: Vec<_> = repaired
        .removed
        .iter()
        .map(|r| (r.part.as_str(), r.markup.as_str()))
        .collect();
    assert_eq!(
        removed[1],
        ("word/settings.xml", r#"<w:attachedTemplate r:id="rId1"/>"#)
    );
    assert_eq!(removed[0].0, "word/_rels/settings.xml.rels");
    assert!(removed[0].1.starts_with(r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/attachedTemplate""#));
    assert_eq!(removed.len(), 2);

    assert!(
        importable::external_templates(&repaired.docx)
            .unwrap()
            .is_empty()
    );
    assert!(inventory(&repaired.docx).warnings.is_empty());
    let bytes = ByteDiff::of(&original, &repaired.docx).unwrap();
    assert_eq!(bytes.identical, 32);
    let hunks: Vec<_> = bytes
        .changed
        .iter()
        .flat_map(|e| &e.hunks)
        .map(|h| (h.removed.as_str(), h.added.as_str()))
        .collect();
    assert_eq!(hunks, [(removed[1].1, ""), (removed[0].1, "")]);

    // A layout without such a reference comes back as it was.
    let clean = importable::remove_external_templates(&repaired.docx).unwrap();
    assert!(clean.removed.is_empty());
    assert_eq!(clean.docx, repaired.docx);

    // Editing and repairing do not depend on each other: either order gives the same package.
    let edit_then_repair = importable::remove_external_templates(
        &edit::set_paragraph_font_size(&original, PARAGRAPH, 14.0)
            .unwrap()
            .docx,
    )
    .unwrap();
    let repair_then_edit = edit::set_paragraph_font_size(&repaired.docx, PARAGRAPH, 14.0).unwrap();
    assert!(
        ByteDiff::of(&edit_then_repair.docx, &repair_then_edit.docx)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_package_read_and_written_with_no_edit_keeps_every_byte() {
    for layout in [INVOICE, NESTED_REPEATERS] {
        let original = fixture(layout);
        assert_eq!(
            edit::null_edit_problems(&original).unwrap(),
            Vec::<String>::new(),
            "{layout}"
        );
    }
}

#[test]
fn the_edited_layout_fills_and_renders_like_the_original() {
    let original = fixture(INVOICE);
    let edited = edit::set_paragraph_font_size(&original, PARAGRAPH, 14.0).unwrap();
    let dataset = Dataset::parse(&fixture(DATASET)).unwrap();

    let (before, after) = (
        bind::fill(&original, &dataset).unwrap(),
        bind::fill(&edited.docx, &dataset).unwrap(),
    );
    assert_eq!(
        (after.report.bound, after.report.unresolved.len()),
        (before.report.bound, 0)
    );
    assert_eq!(
        paragraph_run_sizes(&after.docx, "School of Fine Art").unwrap(),
        [[Some("28".to_string())]],
        "the value is shown at the new size"
    );
    let comparison = Comparison::of(&inventory(&before.docx), &inventory(&after.docx));
    assert!(comparison.check("visible-text").passed && comparison.check("dataset-bindings").passed);

    assert!(
        !engine::render_pages(&after.docx, 1.0)
            .unwrap()
            .pages
            .is_empty()
    );
}
