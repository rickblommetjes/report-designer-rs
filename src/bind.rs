//! Fills a copy of a layout with a dataset: the text of bound content controls, and one item
//! per record in repeating sections.
//!
//! Works on the OOXML of the layout, following each control's `w:dataBinding` XPath and prefix
//! mappings. It does not use the renderer, and it never writes the layout it was given.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::Error;
use crate::dataset::Dataset;
use crate::inventory::Inventory;
use crate::markup::{Document, Element, Node, escape};
use crate::package::{self, Package, Relationship};
use crate::xml::{self, parse_prefix_mappings, xpath_select};

/// Repeating sections nested deeper than this are left as they are and reported.
const MAX_REPEATER_DEPTH: usize = 8;

pub struct Filled {
    /// The populated document. A temporary representation for rendering, not a layout.
    pub docx: Vec<u8>,
    pub report: BindReport,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct BindReport {
    /// Controls that received a value from the dataset, counting each repeated copy.
    pub bound: usize,
    pub repeaters: Vec<Repeater>,
    /// Bindings whose XPath selects nothing in the dataset. Their controls are shown empty.
    pub unresolved: Vec<Issue>,
    /// Bound controls this engine does not fill. They keep the content of the layout.
    pub unsupported: Vec<Issue>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Repeater {
    pub part: String,
    pub control: String,
    pub xpath: String,
    pub records: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Issue {
    pub part: String,
    pub control: String,
    pub xpath: String,
    pub reason: String,
}

/// Returns a copy of `layout` with its content controls filled from `dataset`.
pub fn fill(layout: &[u8], dataset: &Dataset) -> Result<Filled, Error> {
    let inventory = Inventory::of(layout)?;
    let expected = inventory
        .custom_xml_parts
        .iter()
        .find(|p| p.business_central.is_some())
        .ok_or_else(|| {
            Error::Data("the layout has no Business Central dataset part to bind to".into())
        })?;
    let layout_report = expected
        .business_central
        .as_ref()
        .map(|r| r.report_id.as_str());
    let layout_namespace = expected.root_namespace.clone().unwrap_or_default();
    let fits = match &dataset.namespace {
        Some(namespace) => *namespace == layout_namespace,
        None => layout_report == Some(dataset.report.report_id.as_str()),
    };
    if !fits {
        let report = expected
            .business_central
            .as_ref()
            .map(|r| format!("{} \"{}\"", r.report_id, r.report_name))
            .unwrap_or_default();
        return Err(Error::Data(format!(
            "the dataset is for report {} \"{}\", the layout for report {report}",
            dataset.report.report_id, dataset.report.report_name
        )));
    }

    let data = dataset.in_namespace(&layout_namespace);
    let mut package = Package::read(layout)?;
    let relationships = package.relationships()?;
    let mut media = Vec::new();
    let mut report = BindReport::default();
    for entry in &mut package.entries {
        let lower = entry.name.to_ascii_lowercase();
        if !lower.starts_with("word/") || !lower.ends_with(".xml") || lower.contains("/glossary/") {
            continue;
        }
        let mut document = Document::parse(&entry.bytes)
            .map_err(|e| Error::Part(entry.name.clone(), Box::new(e)))?;
        if !matches!(
            document.root.name.as_str(),
            "w:document" | "w:hdr" | "w:ftr"
        ) {
            continue;
        }
        let mut binder = Binder {
            data: &data,
            relationships: &relationships,
            media: &mut media,
            part: &entry.name,
            indexes: Vec::new(),
            report: &mut report,
        };
        let before = (
            binder.report.bound,
            binder.report.repeaters.len(),
            binder.report.unresolved.len(),
        );
        binder.walk(&mut document.root);
        if before
            != (
                report.bound,
                report.repeaters.len(),
                report.unresolved.len(),
            )
        {
            entry.bytes = document.to_bytes();
        }
    }
    for (part, bytes) in media {
        if let Some(entry) = package
            .entries
            .iter_mut()
            .find(|e| e.name.eq_ignore_ascii_case(&part))
        {
            entry.bytes = bytes;
        }
    }
    Ok(Filled {
        docx: package::write(&package.entries)?,
        report,
    })
}

struct Binder<'a> {
    data: &'a xml::Element,
    part: &'a str,
    relationships: &'a [Relationship],
    /// Media parts to replace: part name and new bytes.
    media: &'a mut Vec<(String, Vec<u8>)>,
    /// The record each enclosing repeating section is at: its XPath and a position from 1.
    indexes: Vec<(String, usize)>,
    report: &'a mut BindReport,
}

struct Bound {
    label: String,
    xpath: String,
    prefixes: BTreeMap<String, String>,
    repeating: bool,
    picture: bool,
}

fn is_item(node: &Node) -> bool {
    matches!(node, Node::Element(e) if e.name == "w:sdt" && e.child("w:sdtPr").is_some_and(|p| p.child("w15:repeatingSectionItem").is_some()))
}

impl Binder<'_> {
    fn walk(&mut self, element: &mut Element) {
        for child in element.elements_mut() {
            if child.name == "w:sdt" {
                self.control(child);
            } else {
                self.walk(child);
            }
        }
    }

    fn read(&self, sdt: &Element) -> Option<Bound> {
        let properties = sdt.child("w:sdtPr")?;
        let binding = properties
            .child("w:dataBinding")
            .or_else(|| properties.child("w15:dataBinding"))?;
        let value = |name: &str| properties.child(name).and_then(|e| e.attr("w:val"));
        Some(Bound {
            label: value("w:alias")
                .or(value("w:tag"))
                .unwrap_or("(unnamed)")
                .to_string(),
            xpath: self.at_record(binding.attr("w:xpath").unwrap_or_default()),
            prefixes: parse_prefix_mappings(binding.attr("w:prefixMappings").unwrap_or_default()),
            repeating: properties.child("w15:repeatingSection").is_some(),
            picture: properties.child("w:picture").is_some(),
        })
    }

    /// A binding inside a repeating section is written for the first record, `…/Line[1]/Qty[1]`.
    /// In the copy for record n it means `…/Line[n]/Qty[1]`.
    fn at_record(&self, xpath: &str) -> String {
        let mut xpath = xpath.to_string();
        for (section, index) in &self.indexes {
            let first = format!("{section}[1]");
            if let Some(rest) = xpath
                .strip_prefix(&first)
                .filter(|rest| rest.is_empty() || rest.starts_with('/'))
            {
                xpath = format!("{section}[{index}]{rest}");
            }
        }
        xpath
    }

    fn issue(&self, bound: &Bound, reason: &str) -> Issue {
        Issue {
            part: self.part.to_string(),
            control: bound.label.clone(),
            xpath: bound.xpath.clone(),
            reason: reason.to_string(),
        }
    }

    fn control(&mut self, sdt: &mut Element) {
        let Some(bound) = self.read(sdt) else {
            if let Some(content) = sdt.child_mut("w:sdtContent") {
                self.walk(content);
            }
            return;
        };
        if bound.repeating {
            self.repeat(sdt, &bound);
        } else if bound.picture {
            self.picture(sdt, &bound);
        } else {
            let value = match xpath_select(self.data, &bound.xpath, &bound.prefixes).first() {
                Some(element) => {
                    self.report.bound += 1;
                    element.text()
                }
                None => {
                    let issue = self.issue(&bound, "the XPath selects nothing in the dataset");
                    self.report.unresolved.push(issue);
                    String::new()
                }
            };
            set_value(sdt, &value);
        }
    }

    /// Puts the picture the dataset holds, as base64, into the media part the control shows, and
    /// sizes the frame to the picture: as large as fits the frame the layout gives it.
    fn picture(&mut self, sdt: &mut Element, bound: &Bound) {
        let refuse = |binder: &mut Self, reason: &str| {
            let issue = binder.issue(bound, reason);
            binder.report.unsupported.push(issue);
        };
        if !self.indexes.is_empty() {
            return refuse(self, "pictures inside repeating sections are not filled");
        }
        let Some(value) = xpath_select(self.data, &bound.xpath, &bound.prefixes)
            .first()
            .map(|e| e.text())
        else {
            let issue = self.issue(bound, "the XPath selects nothing in the dataset");
            self.report.unresolved.push(issue);
            return;
        };
        let Some(content) = sdt.child_mut("w:sdtContent") else {
            return;
        };
        if value.trim().is_empty() {
            // What Business Central draws for a picture without data was not observed.
            return refuse(
                self,
                "the dataset holds no picture; the placeholder of the layout is kept",
            );
        }
        let Some(bytes) = base64(&value) else {
            return refuse(self, "the value is not base64");
        };
        let Some((width, height)) = image_size(&bytes) else {
            return refuse(self, "the value is not a PNG, JPEG, GIF or BMP picture");
        };
        let mut embed = None;
        find(content, &mut |e| {
            if e.name == "a:blip" && embed.is_none() {
                embed = e.attr("r:embed").map(str::to_string);
            }
        });
        let target = embed
            .and_then(|id| {
                self.relationships
                    .iter()
                    .find(|r| r.source_part == self.part && r.id == id)
            })
            .and_then(|r| r.resolved.clone());
        let Some(target) = target else {
            return refuse(self, "the control has no embedded picture to replace");
        };
        // The frame keeps the picture's proportions inside the box the layout drew.
        find_mut(content, &mut |e| {
            if !matches!(e.name.as_str(), "wp:extent" | "a:ext") {
                return;
            }
            let side = |name: &str| e.attr(name).and_then(|v| v.parse::<u64>().ok());
            if let (Some(cx), Some(cy)) = (side("cx"), side("cy")) {
                let (w, h) = (u64::from(width), u64::from(height));
                let (cx, cy) = if cx * h <= cy * w {
                    (cx, cx * h / w)
                } else {
                    (cy * w / h, cy)
                };
                e.set_attr("cx", &cx.to_string());
                e.set_attr("cy", &cy.to_string());
            }
        });
        self.media.push((target, bytes));
        self.report.bound += 1;
    }

    fn repeat(&mut self, sdt: &mut Element, bound: &Bound) {
        if self.indexes.len() >= MAX_REPEATER_DEPTH {
            let issue = self.issue(
                bound,
                "repeating sections nested this deep are not expanded",
            );
            self.report.unsupported.push(issue);
            return;
        }
        let records = xpath_select(self.data, &bound.xpath, &bound.prefixes).len();
        let Some(content) = sdt.child_mut("w:sdtContent") else {
            return;
        };
        let Some(first) = content.children.iter().position(is_item) else {
            let issue = self.issue(bound, "the repeating section has no item to repeat");
            self.report.unsupported.push(issue);
            return;
        };
        let Node::Element(template) = content.children[first].clone() else {
            return;
        };
        content.children.retain(|node| !is_item(node));
        for index in 1..=records {
            let mut item = template.clone();
            self.indexes.push((bound.xpath.clone(), index));
            if let Some(item_content) = item.child_mut("w:sdtContent") {
                self.walk(item_content);
            }
            self.indexes.pop();
            content
                .children
                .insert(first + index - 1, Node::Element(item));
        }
        self.report.repeaters.push(Repeater {
            part: self.part.to_string(),
            control: bound.label.clone(),
            xpath: bound.xpath.clone(),
            records,
        });
    }
}

/// Makes `value` the text of the control: in its first text run, whose formatting is kept. Other
/// text runs of the control go.
fn set_value(sdt: &mut Element, value: &str) {
    let prefix = sdt.prefix();
    let run_properties = sdt
        .child("w:sdtPr")
        .and_then(|p| p.child("w:rPr"))
        .map(|r| {
            let mut bytes = Vec::new();
            r.write(&mut bytes);
            bytes
        });
    if let Some(properties) = sdt.child_mut("w:sdtPr") {
        properties
            .children
            .retain(|n| !matches!(n, Node::Element(e) if e.name == "w:showingPlcHdr"));
    }
    let Some(content) = sdt.child_mut("w:sdtContent") else {
        return;
    };
    let mut placed = false;
    place(content, value, &mut placed);
    if placed {
        return;
    }
    // The control holds no text run: add one, formatted as the control says.
    let run = [
        format!("<{prefix}:r>").as_bytes(),
        run_properties.as_deref().unwrap_or_default(),
        format!(
            "<{prefix}:t xml:space=\"preserve\">{}</{prefix}:t></{prefix}:r>",
            escape(value)
        )
        .as_bytes(),
    ]
    .concat();
    let mut run = Some(Node::Raw(run));
    append_to_first_paragraph(content, &mut run);
    if let Some(run) = run {
        content.append(run);
    }
}

fn has_text(run: &Element) -> bool {
    run.name == "w:r" && run.child("w:t").is_some()
}

fn place(element: &mut Element, value: &str, placed: &mut bool) {
    element.children.retain_mut(|node| {
        let Node::Element(child) = node else { return true };
        if !has_text(child) {
            place(child, value, placed);
            return true;
        }
        if *placed {
            return false;
        }
        *placed = true;
        let mut first = true;
        child.children.retain_mut(|part| match part {
            Node::Element(t) if t.name == "w:t" => {
                if first {
                    t.set_text(value);
                    t.add_attr("xml:space", "preserve");
                }
                std::mem::take(&mut first)
            }
            _ => true,
        });
        if let Some(properties) = child.child_mut("w:rPr") {
            properties.children.retain(|n| !matches!(n, Node::Element(e) if e.name == "w:rStyle" && e.attr("w:val") == Some("PlaceholderText")));
        }
        true
    });
}

/// Moves `node` to the end of the first paragraph in `element`, if there is one.
fn append_to_first_paragraph(element: &mut Element, node: &mut Option<Node>) {
    if element.name == "w:p" {
        if let Some(node) = node.take() {
            element.append(node);
        }
        return;
    }
    for child in element.elements_mut() {
        if node.is_some() {
            append_to_first_paragraph(child, node);
        }
    }
}

fn find<'a>(element: &'a Element, visit: &mut dyn FnMut(&'a Element)) {
    visit(element);
    for child in element.elements() {
        find(child, visit);
    }
}

fn find_mut(element: &mut Element, visit: &mut dyn FnMut(&mut Element)) {
    visit(element);
    for child in element.elements_mut() {
        find_mut(child, visit);
    }
}

/// Decodes standard base64, ignoring white space. `None` if the text is anything else.
fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in text.bytes().filter(|b| !b.is_ascii_whitespace()) {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => continue,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Width and height in pixels of a PNG, JPEG, GIF or BMP.
fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| {
        bytes
            .get(at..at + 2)
            .map(|b| u32::from(u16::from_be_bytes([b[0], b[1]])))
    };
    let le16 = |at: usize| {
        bytes
            .get(at..at + 2)
            .map(|b| u32::from(u16::from_le_bytes([b[0], b[1]])))
    };
    let be32 = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };
    let le32 = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let size = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        (be32(16)?, be32(20)?)
    } else if bytes.starts_with(b"GIF8") {
        (le16(6)?, le16(8)?)
    } else if bytes.starts_with(b"BM") {
        (le32(18)?, le32(22)?)
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        // Walk the segments to the frame header, which holds the size.
        let mut at = 2;
        loop {
            let marker = *bytes.get(at + 1)?;
            if bytes[at] != 0xFF {
                return None;
            }
            if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
                break (be16(at + 7)?, be16(at + 5)?);
            }
            at += 2 + be16(at + 2)? as usize;
        }
    } else {
        return None;
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_picture_sizes_are_read() {
        assert_eq!(base64("aGVs\nbG8=").as_deref(), Some(b"hello".as_slice()));
        assert_eq!(base64("not base64!"), None);
        assert_eq!(base64(""), None);
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 2, 88, 0, 0, 1, 44]);
        assert_eq!(image_size(&png), Some((600, 300)));
        let jpeg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xC0, 0, 11, 8, 1, 44, 2, 88, 3,
        ];
        assert_eq!(image_size(&jpeg), Some((600, 300)));
        assert_eq!(image_size(b"hello"), None);
    }
}
