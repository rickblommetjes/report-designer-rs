//! Spike 4: filling a layout with a dataset (see `docs/spike-04-data-preview.md`).
//!
//! No dataset captured from Business Central is in the repository yet. These tests use two
//! kinds of data and keep them apart:
//!
//! - the dataset part Microsoft's layout carries itself: genuine structure, with each column's
//!   name as its value and one record per data item;
//! - **synthetic** variations of it, made here, to exercise repeating and missing values.
//!   They show that the mechanism works. They say nothing about what Business Central exports.

use std::path::PathBuf;

use report_designer_rs::bind::{self, Filled};
use report_designer_rs::compare::Comparison;
use report_designer_rs::dataset::Dataset;
use report_designer_rs::engine;
use report_designer_rs::inventory::Inventory;
use report_designer_rs::package::Package;

const INVOICE: &str = "tests/fixtures/bcapps/StandardSalesInvoice.docx";
const NESTED_REPEATERS: &str = "tests/fixtures/bcapps/SubcontractorDispatchListBody.docx";

fn fixture(path: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

/// The dataset part inside a layout, as text.
fn own_dataset(layout: &[u8]) -> String {
    let package = Package::read(layout).unwrap();
    let part = package.get("customXml/item1.xml").unwrap();
    match part {
        [0xFF, 0xFE, rest @ ..] => String::from_utf16(
            &rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes(*b))
                .collect::<Vec<_>>(),
        )
        .unwrap(),
        _ => String::from_utf8(part.to_vec())
            .unwrap()
            .trim_start_matches('\u{feff}')
            .to_string(),
    }
}

/// SYNTHETIC: the invoice's own dataset with its one `Line` record replaced by `lines`, each
/// given as (item number, description, quantity).
fn synthetic_invoice(layout: &[u8], lines: &[(&str, Option<&str>, &str)]) -> String {
    let own = own_dataset(layout);
    let (start, end) = (
        own.find("<Line>").unwrap(),
        own.find("</Line>").unwrap() + "</Line>".len(),
    );
    let template = &own[start..end];
    let records: String = lines
        .iter()
        .map(|(item, description, quantity)| {
            let record = template
                .replace(
                    "<ItemNo_Line>ItemNo_Line<",
                    &format!("<ItemNo_Line>{item}<"),
                )
                .replace(
                    "<Quantity_Line>Quantity_Line<",
                    &format!("<Quantity_Line>{quantity}<"),
                );
            let description = description
                .map(|d| format!("<Description_Line>{d}</Description_Line>"))
                .unwrap_or_default();
            record.replace(
                "<Description_Line>Description_Line</Description_Line>",
                &description,
            )
        })
        .collect();
    format!("{}{records}{}", &own[..start], &own[end..])
}

fn fill(layout: &[u8], dataset: &str) -> Filled {
    bind::fill(layout, &Dataset::parse(dataset.as_bytes()).unwrap()).unwrap()
}

/// The text of every copy of a control, in document order.
fn texts(docx: &[u8], alias: &str) -> Vec<String> {
    let inventory = Inventory::of(docx).unwrap();
    inventory
        .content_controls
        .iter()
        .filter(|c| c.alias.as_deref() == Some(alias))
        .map(|c| c.text.trim_end().to_string())
        .collect()
}

#[test]
fn filling_a_layout_with_its_own_sample_data_changes_nothing() {
    let layout = fixture(INVOICE);
    let filled = fill(&layout, &own_dataset(&layout));

    assert_eq!(filled.report.bound, 94);
    assert!(
        filled.report.unresolved.is_empty(),
        "{:?}",
        filled.report.unresolved
    );
    assert_eq!(filled.report.repeaters.len(), 6);
    assert!(filled.report.repeaters.iter().all(|r| r.records == 1));
    let pictures: Vec<_> = filled
        .report
        .unsupported
        .iter()
        .map(|i| i.control.as_str())
        .collect();
    assert_eq!(
        pictures,
        [
            "#Nav: /Header/PaymentReportingArgument/PaymentServiceLogo",
            "#Nav: /Header/CompanyPicture"
        ]
    );

    // Every control shows the name of its column, as before, and no markup was lost: the
    // binding engine follows the same XPaths Word used when the layout was made.
    let comparison = Comparison::of(
        &Inventory::of(&layout).unwrap(),
        &Inventory::of(&filled.docx).unwrap(),
    );
    assert!(comparison.lossless, "{}", comparison.report());
    assert_eq!(layout, fixture(INVOICE), "the layout is not written");
    assert_eq!(
        filled.docx,
        fill(&layout, &own_dataset(&layout)).docx,
        "filling is deterministic"
    );
}

#[test]
fn synthetic_invoice_lines_repeat_in_order_with_their_formatting() {
    let layout = fixture(INVOICE);
    let dataset = synthetic_invoice(
        &layout,
        &[
            ("1000", Some("Bicycle"), "2"),
            ("1001", Some("Bell &amp; &lt;light&gt;"), "10"),
            ("1100", Some(""), "1"),
        ],
    );
    let filled = fill(&layout, &dataset);

    let lines = filled
        .report
        .repeaters
        .iter()
        .find(|r| r.control == "#Nav: /Header/Line")
        .unwrap();
    assert_eq!(lines.records, 3);
    assert_eq!(
        texts(&filled.docx, "#Nav: /Header/Line/ItemNo_Line"),
        ["1000", "1001", "1100"]
    );
    assert_eq!(
        texts(&filled.docx, "#Nav: /Header/Line/Description_Line"),
        ["Bicycle", "Bell & <light>", ""]
    );
    assert_eq!(
        texts(&filled.docx, "#Nav: /Header/Line/Quantity_Line"),
        ["2", "10", "1"]
    );
    assert!(
        filled.report.unresolved.is_empty(),
        "an empty value is a value: {:?}",
        filled.report.unresolved
    );

    // Two rows more, each a copy of the layout's row; the table's columns are untouched.
    let (before, after) = (
        Inventory::of(&layout).unwrap(),
        Inventory::of(&filled.docx).unwrap(),
    );
    let body = |inventory: &Inventory, element: &str| {
        inventory.stories[0]
            .element_census
            .get(element)
            .copied()
            .unwrap_or(0)
    };
    assert_eq!(body(&after, "w:tr"), body(&before, "w:tr") + 2);
    assert_eq!(body(&after, "w:gridCol"), body(&before, "w:gridCol"));
    assert_eq!(body(&after, "w:tbl"), body(&before, "w:tbl"));
    let comparison = Comparison::of(&before, &after);
    let markup = comparison
        .markup
        .iter()
        .find(|m| m.part == "word/document.xml")
        .unwrap();
    assert!(
        markup.elements_lost.is_empty(),
        "{:?}",
        markup.elements_lost
    );

    let rendering = engine::render_pages(&filled.docx, 1.0).unwrap();
    assert!(!rendering.pages.is_empty());
}

#[test]
fn a_missing_column_is_reported_and_shown_empty() {
    let layout = fixture(INVOICE);
    let filled = fill(
        &layout,
        &synthetic_invoice(&layout, &[("1000", None, "2"), ("1001", Some("Bell"), "1")]),
    );

    let unresolved: Vec<_> = filled
        .report
        .unresolved
        .iter()
        .map(|i| (i.control.as_str(), i.xpath.as_str()))
        .collect();
    assert_eq!(
        unresolved,
        [(
            "#Nav: /Header/Line/Description_Line",
            "/ns0:NavWordReportXmlPart[1]/ns0:Header[1]/ns0:Line[1]/ns0:Description_Line[1]"
        )]
    );
    assert_eq!(
        texts(&filled.docx, "#Nav: /Header/Line/Description_Line"),
        ["", "Bell"],
        "no value from another record is shown"
    );
}

#[test]
fn an_empty_collection_leaves_no_rows_and_still_renders() {
    let layout = fixture(INVOICE);
    let filled = fill(&layout, &synthetic_invoice(&layout, &[]));

    assert_eq!(
        filled
            .report
            .repeaters
            .iter()
            .find(|r| r.control == "#Nav: /Header/Line")
            .unwrap()
            .records,
        0
    );
    assert!(texts(&filled.docx, "#Nav: /Header/Line/ItemNo_Line").is_empty());
    // The column headings of the table are bound to columns of the first line record, so
    // without a record they have nothing to show. That is reported, not hidden.
    assert!(!filled.report.unresolved.is_empty());
    assert!(
        filled
            .report
            .unresolved
            .iter()
            .all(|i| i.xpath.contains("/ns0:Line[1]/ns0:")),
        "{:?}",
        filled.report.unresolved
    );
    assert!(
        !engine::render_pages(&filled.docx, 1.0)
            .unwrap()
            .pages
            .is_empty()
    );
}

#[test]
fn a_dataset_for_another_report_is_refused() {
    let invoice = fixture(INVOICE);
    let other = own_dataset(&fixture(NESTED_REPEATERS));
    let Err(error) = bind::fill(&invoice, &Dataset::parse(other.as_bytes()).unwrap()) else {
        panic!("accepted")
    };
    assert_eq!(
        error.to_string(),
        "dataset: the dataset is for report 99000789 \"Subcontractor_Dispatch_List\", the layout for report 1306 \"Standard_Sales_Invoice\""
    );
}

#[test]
fn nested_repeating_sections_are_filled_but_the_renderer_still_loses_the_innermost() {
    let layout = fixture(NESTED_REPEATERS);
    let filled = fill(&layout, &own_dataset(&layout));

    // The binding engine handles the five levels.
    assert_eq!(filled.report.repeaters.len(), 5);
    assert!(filled.report.unsupported.is_empty());
    let after = Inventory::of(&filled.docx).unwrap();
    assert_eq!(after.summary.repeating_sections, 5);

    // WordCraft does not: the loss found in Spike 1 applies to the filled document as well.
    let saved = Inventory::of(&engine::round_trip(&filled.docx).unwrap()).unwrap();
    assert_eq!(saved.summary.repeating_sections, 4);
}
