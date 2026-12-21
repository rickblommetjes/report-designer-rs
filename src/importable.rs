//! Makes a layout acceptable to Business Central's layout import.
//!
//! This is a repair, kept apart from editing: it is run on request, removes only what the
//! import is known to refuse, and says what it removed. So far that is one thing, a reference
//! to an external template (`UnsupportedExternalContentFields: ExternalRelationship:attachedTemplate`).

use serde::Serialize;

use crate::Error;
use crate::markup::{Document, Element, Node};
use crate::package::{self, Package};

const ATTACHED_TEMPLATE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/attachedTemplate";

/// A reference to an external template: the relationship, and the part that owns it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TemplateReference {
    pub rels_part: String,
    pub id: String,
    pub target: String,
    pub source_part: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Removal {
    pub part: String,
    /// The markup that was taken out, as it was written.
    pub markup: String,
}

pub struct Importable {
    pub docx: Vec<u8>,
    pub removed: Vec<Removal>,
}

/// The external template references of a layout.
pub fn external_templates(docx: &[u8]) -> Result<Vec<TemplateReference>, Error> {
    let package = Package::read(docx)?;
    Ok(package
        .relationships()?
        .into_iter()
        .filter(|r| r.external && r.rel_type == ATTACHED_TEMPLATE)
        .map(|r| TemplateReference {
            rels_part: r.rels_part,
            id: r.id,
            target: r.target,
            source_part: r.source_part,
        })
        .collect())
}

/// Removes every external template reference: the relationship, and the `w:attachedTemplate`
/// element that uses it. Everything else is left byte for byte.
pub fn remove_external_templates(docx: &[u8]) -> Result<Importable, Error> {
    let references = external_templates(docx)?;
    let mut package = Package::read(docx)?;
    let mut removed = Vec::new();
    for reference in &references {
        let relationship = |e: &Element| {
            e.name == "rel:Relationship"
                && e.attr("Id") == Some(reference.id.as_str())
                && e.attr("Type") == Some(ATTACHED_TEMPLATE)
        };
        take_out(
            &mut package,
            &reference.rels_part,
            &relationship,
            &mut removed,
        )?;
        let element = |e: &Element| {
            e.name == "w:attachedTemplate" && e.attr("r:id") == Some(reference.id.as_str())
        };
        take_out(&mut package, &reference.source_part, &element, &mut removed)?;
    }
    let docx = if removed.is_empty() {
        docx.to_vec()
    } else {
        package::write(&package.entries)?
    };
    Ok(Importable { docx, removed })
}

fn take_out(
    package: &mut Package,
    part: &str,
    matches: &dyn Fn(&Element) -> bool,
    removed: &mut Vec<Removal>,
) -> Result<(), Error> {
    let Some(entry) = package.entries.iter_mut().find(|e| e.name == part) else {
        return Ok(());
    };
    let mut document =
        Document::parse(&entry.bytes).map_err(|e| Error::Part(part.to_string(), Box::new(e)))?;
    let before = removed.len();
    remove(&mut document.root, matches, part, removed);
    if removed.len() > before {
        entry.bytes = document.to_bytes();
    }
    Ok(())
}

fn remove(
    element: &mut Element,
    matches: &dyn Fn(&Element) -> bool,
    part: &str,
    removed: &mut Vec<Removal>,
) {
    element.children.retain_mut(|node| {
        let Node::Element(child) = node else {
            return true;
        };
        if matches(child) {
            let mut markup = Vec::new();
            child.write(&mut markup);
            removed.push(Removal {
                part: part.to_string(),
                markup: String::from_utf8_lossy(&markup).into_owned(),
            });
            return false;
        }
        remove(child, matches, part, removed);
        true
    });
}
