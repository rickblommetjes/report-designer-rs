//! Targeted edits on the OOXML of a layout.
//!
//! An edit changes the bytes it has to and no others: the part is read into
//! [`crate::markup`], which writes back what it read, and only the touched tags are rewritten.
//! Nothing here uses WordCraft, and nothing here repairs or normalizes a document.

use serde::Serialize;

use crate::Error;
use crate::inventory::visible_text;
use crate::markup::{Document, Element, Node};
use crate::package::{self, Package};
use crate::xml;

const DOCUMENT: &str = "word/document.xml";

/// The children of `w:rPr` in the order the schema requires (ECMA-376 Part 1, CT_RPr).
pub(crate) const RUN_PROPERTY_ORDER: &[&str] = &[
    "w:rStyle",
    "w:rFonts",
    "w:b",
    "w:bCs",
    "w:i",
    "w:iCs",
    "w:caps",
    "w:smallCaps",
    "w:strike",
    "w:dstrike",
    "w:outline",
    "w:shadow",
    "w:emboss",
    "w:imprint",
    "w:noProof",
    "w:snapToGrid",
    "w:vanish",
    "w:webHidden",
    "w:color",
    "w:spacing",
    "w:w",
    "w:kern",
    "w:position",
    "w:sz",
    "w:szCs",
    "w:highlight",
    "w:u",
    "w:effect",
    "w:bdr",
    "w:shd",
    "w:fitText",
    "w:vertAlign",
    "w:rtl",
    "w:cs",
    "w:em",
    "w:lang",
    "w:eastAsianLayout",
    "w:specVanish",
    "w:oMath",
];

pub struct Edited {
    pub docx: Vec<u8>,
    pub report: EditReport,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct EditReport {
    pub part: String,
    /// Position of the paragraph among the paragraphs of the part, from 1.
    pub paragraph: usize,
    /// Text runs of the paragraph.
    pub runs: usize,
    /// What was changed. Empty when the paragraph already had the size.
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Change {
    /// Position of the run among the text runs of the paragraph, from 1.
    pub run: usize,
    pub property: &'static str,
    /// The value before, in half-points; `None` if the run did not have the property.
    pub before: Option<String>,
    pub after: String,
}

/// Sets the font size of the one body paragraph whose visible text is exactly `text`.
///
/// Every text run of the paragraph gets `w:sz` and `w:szCs`, the sizes for Latin and for
/// complex-script text, as Word writes them together. A run that has them gets the new value;
/// one that does not gets them added. Nothing else in the package changes.
pub fn set_paragraph_font_size(docx: &[u8], text: &str, points: f32) -> Result<Edited, Error> {
    let mut package = Package::read(docx)?;
    let entry = package
        .entries
        .iter_mut()
        .find(|e| e.name == DOCUMENT)
        .ok_or_else(|| Error::Edit(format!("the package has no `{DOCUMENT}`")))?;
    let (bytes, report) =
        set_font_size_in_part(&entry.bytes, text, points).map_err(|e| match e {
            Error::Edit(message) => Error::Edit(message),
            other => Error::Part(DOCUMENT.into(), Box::new(other)),
        })?;
    entry.bytes = bytes;
    Ok(Edited {
        docx: package::write(&package.entries)?,
        report: EditReport {
            part: DOCUMENT.into(),
            ..report
        },
    })
}

/// The edit of [`set_paragraph_font_size`] on the bytes of one story part.
pub fn set_font_size_in_part(
    part: &[u8],
    text: &str,
    points: f32,
) -> Result<(Vec<u8>, EditReport), Error> {
    let half_points = points * 2.0;
    if !(2.0..=3276.0).contains(&half_points) || half_points.fract() != 0.0 {
        return Err(Error::Edit(format!(
            "{points} pt is not a size Word accepts (1 to 1638, in half points)"
        )));
    }
    let size = format!("{half_points}");

    // Find the paragraph on the reading tree, which knows text; change it on the writing tree.
    let mut paragraphs = Vec::new();
    xml::parse(part)?.walk(&mut |e| {
        if e.name == "w:p" {
            paragraphs.push(visible_text(e).trim() == text);
        }
    });
    let matches: Vec<usize> = paragraphs
        .iter()
        .enumerate()
        .filter(|(_, hit)| **hit)
        .map(|(index, _)| index)
        .collect();
    let [index] = matches.as_slice() else {
        return Err(Error::Edit(format!(
            "{} paragraphs have the text `{text}`; expected exactly one",
            matches.len()
        )));
    };

    let mut document = Document::parse(part)?;
    let mut remaining = *index;
    let paragraph = nth_paragraph(&mut document.root, &mut remaining)
        .ok_or_else(|| Error::Edit("the paragraph was not found again".into()))?;
    let mut report = EditReport {
        paragraph: index + 1,
        ..Default::default()
    };
    size_runs(paragraph, &size, &mut report);
    if report.runs == 0 {
        return Err(Error::Edit(format!(
            "the paragraph `{text}` has no text run to size"
        )));
    }
    let bytes = if report.changes.is_empty() {
        part.to_vec()
    } else {
        document.to_bytes()
    };
    Ok((bytes, report))
}

/// The paragraph at position `remaining` in document order, parents before children.
fn nth_paragraph<'a>(element: &'a mut Element, remaining: &mut usize) -> Option<&'a mut Element> {
    if element.name == "w:p" {
        if *remaining == 0 {
            return Some(element);
        }
        *remaining -= 1;
    }
    element
        .elements_mut()
        .find_map(|child| nth_paragraph(child, remaining))
}

/// Sizes the text runs of a paragraph, wherever they sit in it: in content controls, links or
/// tracked insertions. Paragraphs inside the paragraph, as in a text box, are left alone.
fn size_runs(element: &mut Element, size: &str, report: &mut EditReport) {
    for child in element.elements_mut() {
        match child.name.as_str() {
            "w:r" if child.child("w:t").is_some() => {
                report.runs += 1;
                size_run(child, size, report);
            }
            "w:r" | "w:p" | "w:pPr" | "w:sdtPr" => {}
            _ => size_runs(child, size, report),
        }
    }
}

fn size_run(run: &mut Element, size: &str, report: &mut EditReport) {
    let prefix = run.prefix();
    let Some(properties) = run.child_mut("w:rPr") else {
        let added = format!(
            "<{prefix}:rPr><{prefix}:sz {prefix}:val=\"{size}\"/><{prefix}:szCs {prefix}:val=\"{size}\"/></{prefix}:rPr>"
        );
        run.insert(0, Node::Raw(added.into_bytes()));
        for property in ["w:sz", "w:szCs"] {
            report.changes.push(Change {
                run: report.runs,
                property,
                before: None,
                after: size.to_string(),
            });
        }
        return;
    };
    for property in ["w:sz", "w:szCs"] {
        let before = properties
            .child(property)
            .and_then(|e| e.attr("w:val"))
            .map(str::to_string);
        if before.as_deref() == Some(size) {
            continue;
        }
        match properties.child_mut(property) {
            Some(existing) => {
                if !existing.set_attr(&format!("{prefix}:val"), size) {
                    existing.add_attr(&format!("{prefix}:val"), size);
                }
            }
            None => {
                let local = property.trim_start_matches("w:");
                let rank = RUN_PROPERTY_ORDER
                    .iter()
                    .position(|p| *p == property)
                    .expect("listed");
                // Before the first property the schema puts after this one; else at the end.
                let at = properties
                    .children
                    .iter()
                    .position(|node| matches!(node, Node::Element(e) if RUN_PROPERTY_ORDER.iter().position(|p| *p == e.name).is_none_or(|r| r > rank)))
                    .unwrap_or(properties.children.len());
                properties.insert(
                    at,
                    Node::Raw(format!("<{prefix}:{local} {prefix}:val=\"{size}\"/>").into_bytes()),
                );
            }
        }
        report.changes.push(Change {
            run: report.runs,
            property,
            before,
            after: size.to_string(),
        });
    }
}

/// Reads a package and writes it with no edit, and says what did not come out as it went in.
/// An empty list means every entry kept its bytes and every XML part survives being read into
/// the editing tree and written back.
pub fn null_edit_problems(docx: &[u8]) -> Result<Vec<String>, Error> {
    let package = Package::read(docx)?;
    let rewritten = Package::read(&package::write(&package.entries)?)?;
    let mut problems = Vec::new();
    if rewritten.entries.len() != package.entries.len() {
        problems.push(format!(
            "{} entries were written for {}",
            rewritten.entries.len(),
            package.entries.len()
        ));
    }
    for (index, entry) in package.entries.iter().enumerate() {
        match rewritten.entries.get(index) {
            Some(written)
                if written.name == entry.name
                    && written.bytes == entry.bytes
                    && written.compressed == entry.compressed => {}
            _ => problems.push(format!(
                "{}: the entry changed when the package was written",
                entry.name
            )),
        }
        let lower = entry.name.to_ascii_lowercase();
        if !(lower.ends_with(".xml") || lower.ends_with(".rels")) {
            continue;
        }
        if matches!(entry.bytes.as_slice(), [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..]) {
            // UTF-16, as some dataset parts are. Edits do not touch these; they are kept as bytes.
            continue;
        }
        match Document::parse(&entry.bytes) {
            Ok(document) if document.to_bytes() == entry.bytes => {}
            Ok(_) => problems.push(format!(
                "{}: the part changed when read and written",
                entry.name
            )),
            Err(e) => problems.push(format!("{}: {e}", entry.name)),
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

    fn part(body: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?>\n<w:document xmlns:w=\"{W}\" xmlns:x=\"urn:x\"><w:body>{body}<w:sectPr/></w:body></w:document>"
        )
    }

    /// Applies the edit and returns the new body, with the report.
    fn edit(body: &str, text: &str, points: f32) -> (String, EditReport) {
        let source = part(body);
        let (bytes, report) = set_font_size_in_part(source.as_bytes(), text, points).unwrap();
        let result = String::from_utf8(bytes).unwrap();
        let (head, tail) = source.split_once(body).unwrap();
        let new_body = result
            .strip_prefix(head)
            .and_then(|r| r.strip_suffix(tail))
            .expect("nothing outside the body changed");
        (new_body.to_string(), report)
    }

    #[test]
    fn a_single_run_without_properties_gets_them() {
        let (body, report) = edit(
            "<w:p><w:r><w:t>Target</w:t></w:r></w:p><w:p><w:r><w:t>Other</w:t></w:r></w:p>",
            "Target",
            14.0,
        );
        assert_eq!(
            body,
            r#"<w:p><w:r><w:rPr><w:sz w:val="28"/><w:szCs w:val="28"/></w:rPr><w:t>Target</w:t></w:r></w:p><w:p><w:r><w:t>Other</w:t></w:r></w:p>"#
        );
        assert_eq!(
            (report.paragraph, report.runs, report.changes.len()),
            (1, 1, 2)
        );
        assert_eq!(
            report.changes[0],
            Change {
                run: 1,
                property: "w:sz",
                before: None,
                after: "28".into()
            }
        );
    }

    #[test]
    fn text_across_runs_with_mixed_formatting_keeps_every_other_property() {
        let source = concat!(
            r#"<w:p w:rsidR="00A1"><w:pPr><w:rPr><w:b/></w:rPr></w:pPr>"#,
            r#"<w:r><w:rPr><w:rFonts w:ascii="Arial" /><w:b /><w:color w:val="FF0000" /><w:lang w:val="da-DK" /></w:rPr><w:t xml:space="preserve">Tar </w:t></w:r>"#,
            r#"<w:proofErr w:type="spellStart"/>"#,
            r#"<w:r><w:rPr><w:i/><w:sz w:val="18" /><w:u w:val="single"/></w:rPr><w:t>g</w:t></w:r>"#,
            "\n  ",
            r#"<w:r><w:rPr><w:szCs w:val='18'/></w:rPr><w:tab/><w:t>et</w:t></w:r>"#,
            r#"<w:r><w:rPr><w:b/></w:rPr><w:br/></w:r>"#,
            r#"</w:p>"#,
        );
        let (body, report) = edit(source, "Tar g\tet", 14.0);
        let expected = concat!(
            r#"<w:p w:rsidR="00A1"><w:pPr><w:rPr><w:b/></w:rPr></w:pPr>"#,
            r#"<w:r><w:rPr><w:rFonts w:ascii="Arial" /><w:b /><w:color w:val="FF0000" /><w:sz w:val="28"/><w:szCs w:val="28"/><w:lang w:val="da-DK" /></w:rPr><w:t xml:space="preserve">Tar </w:t></w:r>"#,
            r#"<w:proofErr w:type="spellStart"/>"#,
            r#"<w:r><w:rPr><w:i/><w:sz w:val="28" /><w:szCs w:val="28"/><w:u w:val="single"/></w:rPr><w:t>g</w:t></w:r>"#,
            "\n  ",
            r#"<w:r><w:rPr><w:sz w:val="28"/><w:szCs w:val='28'/></w:rPr><w:tab/><w:t>et</w:t></w:r>"#,
            r#"<w:r><w:rPr><w:b/></w:rPr><w:br/></w:r>"#,
            r#"</w:p>"#,
        );
        assert_eq!(body, expected);
        assert_eq!(report.runs, 3, "the run without text is not a text run");
        let changes: Vec<_> = report
            .changes
            .iter()
            .map(|c| (c.run, c.property, c.before.as_deref()))
            .collect();
        assert_eq!(
            changes,
            [
                (1, "w:sz", None),
                (1, "w:szCs", None),
                (2, "w:sz", Some("18")),
                (2, "w:szCs", None),
                (3, "w:sz", None),
                (3, "w:szCs", Some("18"))
            ]
        );
    }

    #[test]
    fn text_inside_a_content_control_is_sized_and_the_control_is_untouched() {
        let source = r#"<w:p><w:sdt><w:sdtPr><w:rPr><w:b/></w:rPr><w:id w:val="1"/><w:dataBinding w:xpath="/a"/><w:text/></w:sdtPr><w:sdtContent><w:r><w:rPr><w:b/></w:rPr><w:t>Target</w:t></w:r></w:sdtContent></w:sdt></w:p>"#;
        let (body, report) = edit(source, "Target", 14.0);
        assert_eq!(
            body,
            source.replace(
                "<w:sdtContent><w:r><w:rPr><w:b/>",
                r#"<w:sdtContent><w:r><w:rPr><w:b/><w:sz w:val="28"/><w:szCs w:val="28"/>"#
            )
        );
        assert_eq!(report.runs, 1);
    }

    #[test]
    fn the_same_edit_again_changes_nothing() {
        let source = part(
            r#"<w:p><w:r><w:t>Target</w:t></w:r><w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:t>!</w:t></w:r></w:p>"#,
        );
        let (once, first) = set_font_size_in_part(source.as_bytes(), "Target!", 10.5).unwrap();
        let (twice, second) = set_font_size_in_part(&once, "Target!", 10.5).unwrap();
        assert_eq!(first.changes.len(), 4);
        assert!(second.changes.is_empty());
        assert_eq!(once, twice);
        assert_eq!(
            once,
            set_font_size_in_part(source.as_bytes(), "Target!", 10.5)
                .unwrap()
                .0,
            "deterministic"
        );
        assert!(
            String::from_utf8(once)
                .unwrap()
                .contains(r#"<w:sz w:val="21"/>"#)
        );
    }

    #[test]
    fn a_missing_or_ambiguous_target_and_a_bad_size_are_errors() {
        let source = part(
            "<w:p><w:r><w:t>A</w:t></w:r></w:p><w:p><w:r><w:t>A</w:t></w:r></w:p><w:p><w:r><w:t>B</w:t></w:r></w:p><w:p><w:r><w:br/></w:r></w:p>",
        );
        let error = |text: &str, points: f32| {
            set_font_size_in_part(source.as_bytes(), text, points)
                .unwrap_err()
                .to_string()
        };
        assert_eq!(
            error("Missing", 14.0),
            "edit: 0 paragraphs have the text `Missing`; expected exactly one"
        );
        assert_eq!(
            error("A", 14.0),
            "edit: 2 paragraphs have the text `A`; expected exactly one"
        );
        assert!(error("B", 14.3).contains("not a size Word accepts"));
        assert!(error("B", 0.0).contains("not a size Word accepts"));
        assert!(set_font_size_in_part(b"<w:document", "B", 14.0).is_err());
    }

    #[test]
    fn another_prefix_for_the_namespace_is_followed() {
        let source = format!(
            "<doc:document xmlns:doc=\"{W}\"><doc:body><doc:p><doc:r><doc:t>T</doc:t></doc:r></doc:p></doc:body></doc:document>"
        );
        let (bytes, _) = set_font_size_in_part(source.as_bytes(), "T", 9.0).unwrap();
        assert!(String::from_utf8(bytes).unwrap().contains(
            r#"<doc:r><doc:rPr><doc:sz doc:val="18"/><doc:szCs doc:val="18"/></doc:rPr><doc:t>"#
        ));
    }
}
