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
use crate::package::{self, Package};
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
    if expected.root_namespace.as_deref() != Some(dataset.namespace()) {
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

    let mut package = Package::read(layout)?;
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
            data: &dataset.root,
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
    Ok(Filled {
        docx: package::write(&package.entries)?,
        report,
    })
}

struct Binder<'a> {
    data: &'a xml::Element,
    part: &'a str,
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
            let issue = self.issue(&bound, "picture controls are not filled");
            self.report.unsupported.push(issue);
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
                    t.add_attr("xml:space", "xml:space", "preserve");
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
