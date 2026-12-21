//! A machine-readable inventory of the structures a Business Central Word layout depends on.
//!
//! Built straight from the package bytes. It never goes through the engine under evaluation, so
//! it can serve as the oracle for what that engine preserved.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::Error;
use crate::package::{ContentTypes, Package, Relationship, sha256_hex};
use crate::xml::{self, Element};

const REL_CUSTOM_XML: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
const REL_CUSTOM_XML_PROPS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps";
const BC_NAMESPACE_PREFIX: &str = "urn:microsoft-dynamics-nav/reports/";
const BC_ROOT: &str = "NavWordReportXmlPart";
const BC_TAG_PREFIXES: [&str; 2] = ["#Nav:", "#BC:"];

#[derive(Debug, Clone, Serialize)]
pub struct Inventory {
    pub sha256: String,
    pub size: usize,
    pub summary: Summary,
    pub entries: Vec<EntryInfo>,
    pub content_types: ContentTypes,
    pub relationships: Vec<Relationship>,
    pub custom_xml_parts: Vec<CustomXmlPart>,
    pub stories: Vec<Story>,
    pub content_controls: Vec<ContentControl>,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    /// True when a custom XML part carries a Business Central report dataset.
    pub business_central_layout: bool,
    pub entries: usize,
    pub relationships: usize,
    pub custom_xml_parts: usize,
    pub content_controls: usize,
    pub bound_content_controls: usize,
    pub repeating_sections: usize,
    pub repeating_section_items: usize,
    pub errors: usize,
    pub warnings: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct EntryInfo {
    pub name: String,
    pub size: usize,
    pub sha256: String,
    pub compressed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CustomXmlPart {
    pub part: String,
    pub size: usize,
    pub sha256: String,
    pub root_element: Option<String>,
    pub root_namespace: Option<String>,
    pub business_central: Option<BcDataset>,
    pub element_count: usize,
    pub properties_part: Option<String>,
    /// `ds:itemID` of the properties part: what `w:storeItemID` on a binding refers to.
    pub item_id: Option<String>,
    pub schema_refs: Vec<String>,
    /// Parts holding a `customXml` relationship to this part.
    pub referenced_from: Vec<String>,
    #[serde(skip)]
    pub root: Option<Element>,
}

/// The report a dataset part belongs to, read from its namespace
/// `urn:microsoft-dynamics-nav/reports/<name>/<id>/`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct BcDataset {
    pub report_name: String,
    pub report_id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Story {
    pub part: String,
    /// What the story is for, independent of its part name: `document`, `footnotes`,
    /// `section 1 header first`. A header or footer no section uses is `unreferenced <part>`.
    pub role: String,
    pub root_element: String,
    pub paragraphs: usize,
    pub tables: usize,
    /// SHA-256 of the visible text (`w:t`), one line per paragraph.
    pub text_sha256: String,
    /// Relationship ids used by the markup, with whether the part's relationships define them.
    pub relationship_refs: BTreeMap<String, bool>,
    /// How often each element occurs.
    pub element_census: BTreeMap<String, usize>,
    /// How often each childless element occurs with a given set of attributes. Most formatting
    /// properties are such elements, so this notices a changed value, not only a missing element.
    #[serde(skip)]
    pub property_census: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ContentControl {
    pub part: String,
    /// Position among the content controls of the part, in document order.
    pub index: usize,
    pub id: Option<String>,
    pub alias: Option<String>,
    pub tag: Option<String>,
    pub kind: String,
    /// What the control wraps: `block`, `inline`, `row` or `cell`.
    pub level: String,
    /// `index` of the enclosing control in the same part.
    pub parent: Option<usize>,
    pub depth: usize,
    pub binding: Option<Binding>,
    pub placeholder: Option<String>,
    pub showing_placeholder: bool,
    pub text: String,
    /// Canonical `w:sdtPr`.
    pub properties: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Binding {
    /// `w:dataBinding` or `w15:dataBinding`.
    pub element: String,
    pub xpath: String,
    pub prefix_mappings: String,
    pub store_item_id: String,
    /// Custom XML part whose `ds:itemID` matches `store_item_id`.
    pub store_part: Option<String>,
    /// Whether the XPath selects an element of that part.
    pub resolves: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Warning {
    pub severity: Severity,
    pub code: String,
    pub part: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Inventory {
    pub fn of(bytes: &[u8]) -> Result<Inventory, Error> {
        let package = Package::read(bytes)?;
        let mut warnings = Vec::new();
        let relationships = package.relationships()?;
        for rel in &relationships {
            if rel.target_exists == Some(false) {
                warn(
                    &mut warnings,
                    Severity::Error,
                    "dangling-relationship",
                    &rel.rels_part,
                    format!(
                        "`{}` targets `{}`, which is not in the package",
                        rel.id, rel.target
                    ),
                );
            }
            // Business Central refuses to import a layout that names an external template.
            if rel.external && rel.rel_type.ends_with("/attachedTemplate") {
                warn(
                    &mut warnings,
                    Severity::Error,
                    "external-template",
                    &rel.rels_part,
                    format!(
                        "`{}` names an external template, which Business Central rejects on import: {}",
                        rel.id, rel.target
                    ),
                );
            }
        }
        let custom_xml_parts = custom_xml_parts(&package, &relationships, &mut warnings);
        let mut roots = Vec::new();
        for entry in package.entries.iter().filter(|e| e.name.ends_with(".xml")) {
            match xml::parse(&entry.bytes) {
                Ok(root)
                    if matches!(
                        root.name.as_str(),
                        "w:document"
                            | "w:hdr"
                            | "w:ftr"
                            | "w:footnotes"
                            | "w:endnotes"
                            | "w:glossaryDocument"
                    ) =>
                {
                    roots.push((entry.name.as_str(), root))
                }
                Ok(_) => {}
                Err(_) if custom_xml_parts.iter().any(|p| p.part == entry.name) => {}
                Err(e) => warn(
                    &mut warnings,
                    Severity::Warning,
                    "unparseable-part",
                    &entry.name,
                    e.to_string(),
                ),
            }
        }
        let roles = story_roles(&roots, &relationships);
        let mut stories = Vec::new();
        let mut content_controls = Vec::new();
        for (name, root) in &roots {
            let role = roles
                .get(name)
                .cloned()
                .unwrap_or_else(|| format!("unreferenced {name}"));
            if role.starts_with("unreferenced") {
                warn(
                    &mut warnings,
                    Severity::Info,
                    "unreferenced-story",
                    name,
                    "no section uses this header or footer".into(),
                );
            }
            stories.push(story(name, role, root, &relationships, &mut warnings));
            let first = content_controls.len();
            collect_controls(
                root,
                name,
                Level::Block,
                None,
                0,
                first,
                &custom_xml_parts,
                &mut content_controls,
            );
        }
        control_warnings(&content_controls, &mut warnings);
        let business_central_layout = custom_xml_parts
            .iter()
            .any(|p| p.business_central.is_some());
        if !business_central_layout {
            warn(
                &mut warnings,
                Severity::Warning,
                "no-report-dataset",
                "",
                format!(
                    "no custom XML part has the root `{BC_ROOT}` in a `{BC_NAMESPACE_PREFIX}…` namespace"
                ),
            );
        }
        let summary = Summary {
            business_central_layout,
            entries: package.entries.len(),
            relationships: relationships.len(),
            custom_xml_parts: custom_xml_parts.len(),
            content_controls: content_controls.len(),
            bound_content_controls: content_controls
                .iter()
                .filter(|c| c.binding.is_some())
                .count(),
            repeating_sections: content_controls
                .iter()
                .filter(|c| c.kind == "repeatingSection")
                .count(),
            repeating_section_items: content_controls
                .iter()
                .filter(|c| c.kind == "repeatingSectionItem")
                .count(),
            errors: warnings
                .iter()
                .filter(|w| w.severity == Severity::Error)
                .count(),
            warnings: warnings
                .iter()
                .filter(|w| w.severity == Severity::Warning)
                .count(),
        };
        Ok(Inventory {
            sha256: sha256_hex(bytes),
            size: bytes.len(),
            summary,
            entries: package
                .entries
                .iter()
                .map(|e| EntryInfo {
                    name: e.name.clone(),
                    size: e.bytes.len(),
                    sha256: sha256_hex(&e.bytes),
                    compressed: e.compressed,
                })
                .collect(),
            content_types: package.content_types()?,
            relationships,
            custom_xml_parts,
            stories,
            content_controls,
            warnings,
        })
    }
}

fn warn(warnings: &mut Vec<Warning>, severity: Severity, code: &str, part: &str, message: String) {
    warnings.push(Warning {
        severity,
        code: code.to_string(),
        part: part.to_string(),
        message,
    });
}

fn custom_xml_parts(
    package: &Package,
    relationships: &[Relationship],
    warnings: &mut Vec<Warning>,
) -> Vec<CustomXmlPart> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for rel in relationships
        .iter()
        .filter(|r| r.rel_type == REL_CUSTOM_XML)
    {
        if let Some(entry) = rel.resolved.as_deref().and_then(|part| package.find(part)) {
            names.insert(entry.name.clone());
        }
    }
    let props: BTreeSet<&str> = relationships
        .iter()
        .filter(|r| r.rel_type == REL_CUSTOM_XML_PROPS)
        .filter_map(|r| r.resolved.as_deref())
        .collect();
    for entry in &package.entries {
        let lower = entry.name.to_ascii_lowercase();
        if lower.starts_with("customxml/")
            && lower.ends_with(".xml")
            && !props.contains(entry.name.as_str())
            && !lower.contains("itemprops")
        {
            names.insert(entry.name.clone());
        }
    }
    let mut parts = Vec::new();
    for name in names {
        let Some(entry) = package.find(&name) else {
            continue;
        };
        let root = match xml::parse(&entry.bytes) {
            Ok(root) => Some(root),
            Err(e) => {
                warn(
                    warnings,
                    Severity::Error,
                    "unparseable-custom-xml",
                    &name,
                    e.to_string(),
                );
                None
            }
        };
        let properties_part = relationships
            .iter()
            .find(|r| r.source_part == name && r.rel_type == REL_CUSTOM_XML_PROPS)
            .and_then(|r| r.resolved.clone());
        let properties = properties_part
            .as_deref()
            .and_then(|part| package.xml(part).ok().flatten());
        if properties.is_none() {
            warn(
                warnings,
                Severity::Info,
                "custom-xml-without-properties",
                &name,
                "no item properties part, so no `ds:itemID` for a binding to name".into(),
            );
        }
        let referenced_from: Vec<String> = relationships
            .iter()
            .filter(|r| {
                r.rel_type == REL_CUSTOM_XML
                    && r.resolved
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(&name))
            })
            .map(|r| {
                if r.source_part.is_empty() {
                    "(package)".to_string()
                } else {
                    r.source_part.clone()
                }
            })
            .collect();
        if referenced_from.is_empty() {
            warn(
                warnings,
                Severity::Warning,
                "unreferenced-custom-xml",
                &name,
                "no `customXml` relationship points at this part".into(),
            );
        }
        let mut element_count = 0;
        if let Some(root) = &root {
            root.walk(&mut |_| element_count += 1);
        }
        parts.push(CustomXmlPart {
            size: entry.bytes.len(),
            sha256: sha256_hex(&entry.bytes),
            root_element: root.as_ref().map(|r| r.local.clone()),
            root_namespace: root.as_ref().and_then(|r| r.namespace.clone()),
            business_central: root.as_ref().and_then(bc_dataset),
            element_count,
            item_id: properties
                .as_ref()
                .and_then(|p| p.attr("ds:itemID"))
                .map(str::to_string),
            schema_refs: properties
                .iter()
                .flat_map(|p| {
                    p.elements()
                        .filter(|e| e.name == "ds:schemaRefs")
                        .flat_map(|refs| refs.elements())
                })
                .filter_map(|r| r.attr("ds:uri").map(str::to_string))
                .collect(),
            properties_part,
            referenced_from,
            part: name,
            root,
        });
    }
    parts
}

fn bc_dataset(root: &Element) -> Option<BcDataset> {
    if root.local != BC_ROOT {
        return None;
    }
    let rest = root
        .namespace
        .as_deref()?
        .strip_prefix(BC_NAMESPACE_PREFIX)?
        .trim_end_matches('/');
    let (name, id) = rest.rsplit_once('/')?;
    Some(BcDataset {
        report_name: name.to_string(),
        report_id: id.to_string(),
    })
}

/// Names each story by its use. Headers and footers are named by the first section that refers
/// to them, so a writer that renumbers `headerN.xml` does not change what a story is.
fn story_roles<'a>(
    roots: &[(&'a str, Element)],
    relationships: &[Relationship],
) -> BTreeMap<&'a str, String> {
    let mut roles = BTreeMap::new();
    for (name, root) in roots {
        let role = match root.name.as_str() {
            "w:document" => "document",
            "w:footnotes" => "footnotes",
            "w:endnotes" => "endnotes",
            "w:glossaryDocument" => "glossary",
            _ => continue,
        };
        roles.insert(*name, role.to_string());
        if root.name != "w:document" {
            continue;
        }
        let mut section = 0;
        root.walk(&mut |e| {
            if e.name != "w:sectPr" {
                return;
            }
            section += 1;
            for reference in e
                .elements()
                .filter(|r| matches!(r.name.as_str(), "w:headerReference" | "w:footerReference"))
            {
                let kind = if reference.name == "w:headerReference" {
                    "header"
                } else {
                    "footer"
                };
                let target = reference
                    .attr("r:id")
                    .and_then(|id| {
                        relationships
                            .iter()
                            .find(|r| r.source_part == *name && r.id == id)
                    })
                    .and_then(|r| r.resolved.as_deref());
                if let Some((part, _)) =
                    target.and_then(|t| roots.iter().find(|(n, _)| n.eq_ignore_ascii_case(t)))
                {
                    roles.entry(*part).or_insert_with(|| {
                        format!(
                            "section {section} {kind} {}",
                            reference.attr("w:type").unwrap_or("default")
                        )
                    });
                }
            }
        });
    }
    roles
}

fn story(
    part: &str,
    role: String,
    root: &Element,
    relationships: &[Relationship],
    warnings: &mut Vec<Warning>,
) -> Story {
    let ids: BTreeSet<&str> = relationships
        .iter()
        .filter(|r| r.source_part == part)
        .map(|r| r.id.as_str())
        .collect();
    let mut element_census = BTreeMap::new();
    let mut property_census = BTreeMap::new();
    let mut relationship_refs = BTreeMap::new();
    let (mut paragraphs, mut tables) = (0, 0);
    root.walk(&mut |e| {
        *element_census.entry(e.name.clone()).or_insert(0) += 1;
        match e.name.as_str() {
            "w:p" => paragraphs += 1,
            "w:tbl" => tables += 1,
            _ => {}
        }
        if e.children.is_empty() {
            *property_census.entry(property_key(e)).or_insert(0) += 1;
        }
        for (key, value) in &e.attrs {
            if key.starts_with("r:") {
                relationship_refs.insert(value.clone(), ids.contains(value.as_str()));
            }
        }
    });
    for (id, defined) in &relationship_refs {
        if !defined {
            warn(
                warnings,
                Severity::Error,
                "dangling-relationship-reference",
                part,
                format!("markup uses relationship `{id}`, which the part does not define"),
            );
        }
    }
    Story {
        part: part.to_string(),
        role,
        root_element: root.name.clone(),
        paragraphs,
        tables,
        text_sha256: sha256_hex(visible_text(root).as_bytes()),
        relationship_refs,
        element_census,
        property_census,
    }
}

/// Revision-save and paragraph identifiers say when markup was written, not what it means.
fn is_bookkeeping(attr: &str) -> bool {
    attr.starts_with("w:rsid") || matches!(attr, "w14:paraId" | "w14:textId")
}

fn property_key(e: &Element) -> String {
    let mut attrs: Vec<_> = e.attrs.iter().filter(|(k, _)| !is_bookkeeping(k)).collect();
    attrs.sort();
    let mut key = e.name.clone();
    for (k, v) in attrs {
        key.push_str(&format!(" {k}=\"{v}\""));
    }
    key
}

/// The text Word shows: `w:t` runs, a newline after each paragraph.
pub fn visible_text(e: &Element) -> String {
    let mut out = String::new();
    collect_visible(e, &mut out);
    out
}

fn collect_visible(e: &Element, out: &mut String) {
    match e.name.as_str() {
        "w:t" => out.push_str(&e.text()),
        "w:tab" => out.push('\t'),
        _ => {
            for child in e.elements() {
                collect_visible(child, out);
            }
            if e.name == "w:p" {
                out.push('\n');
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Block,
    Inline,
    Row,
    Cell,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Level::Block => "block",
            Level::Inline => "inline",
            Level::Row => "row",
            Level::Cell => "cell",
        }
    }

    /// What a control directly inside `element` wraps. Other wrappers leave the level as it is.
    fn inside(self, element: &str) -> Level {
        match element {
            "w:p" => Level::Inline,
            "w:tbl" => Level::Row,
            "w:tr" => Level::Cell,
            "w:tc" | "w:body" | "w:hdr" | "w:ftr" | "w:footnote" | "w:endnote"
            | "w:txbxContent" | "w:docPartBody" => Level::Block,
            _ => self,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_controls(
    e: &Element,
    part: &str,
    level: Level,
    parent: Option<usize>,
    depth: usize,
    first: usize,
    stores: &[CustomXmlPart],
    out: &mut Vec<ContentControl>,
) {
    if e.name != "w:sdt" {
        let level = level.inside(&e.name);
        for child in e.elements() {
            collect_controls(child, part, level, parent, depth, first, stores, out);
        }
        return;
    }
    let index = out.len() - first;
    let properties = e.child("w:sdtPr");
    let content = e.child("w:sdtContent");
    let value = |name: &str| {
        properties
            .and_then(|p| p.child(name))
            .and_then(|c| c.attr("w:val"))
            .map(str::to_string)
    };
    out.push(ContentControl {
        part: part.to_string(),
        index,
        id: value("w:id"),
        alias: value("w:alias"),
        tag: value("w:tag"),
        kind: properties
            .map(control_kind)
            .unwrap_or("richText")
            .to_string(),
        level: level.name().to_string(),
        parent,
        depth,
        binding: properties.and_then(|p| binding(p, stores)),
        placeholder: properties
            .and_then(|p| p.child("w:placeholder"))
            .and_then(|p| p.child("w:docPart"))
            .and_then(|d| d.attr("w:val"))
            .map(str::to_string),
        showing_placeholder: properties.is_some_and(|p| p.child("w:showingPlcHdr").is_some()),
        text: content.map(visible_text).unwrap_or_default(),
        properties: properties.map(Element::canonical).unwrap_or_default(),
    });
    if let Some(content) = content {
        for child in content.elements() {
            collect_controls(
                child,
                part,
                level,
                Some(index),
                depth + 1,
                first,
                stores,
                out,
            );
        }
    }
}

fn control_kind(properties: &Element) -> &'static str {
    const KINDS: &[(&str, &str)] = &[
        ("w15:repeatingSection", "repeatingSection"),
        ("w15:repeatingSectionItem", "repeatingSectionItem"),
        ("w:text", "plainText"),
        ("w:picture", "picture"),
        ("w:date", "date"),
        ("w:comboBox", "comboBox"),
        ("w:dropDownList", "dropDownList"),
        ("w14:checkbox", "checkBox"),
        ("w:docPartObj", "buildingBlock"),
        ("w:docPartList", "buildingBlockGallery"),
        ("w:group", "group"),
        ("w:equation", "equation"),
        ("w:citation", "citation"),
        ("w:bibliography", "bibliography"),
        ("w:richText", "richText"),
    ];
    KINDS
        .iter()
        .find(|(element, _)| properties.child(element).is_some())
        .map(|(_, kind)| *kind)
        .unwrap_or("richText")
}

fn binding(properties: &Element, stores: &[CustomXmlPart]) -> Option<Binding> {
    let element = properties
        .child("w:dataBinding")
        .or_else(|| properties.child("w15:dataBinding"))?;
    let xpath = element.attr("w:xpath").unwrap_or_default().to_string();
    let prefix_mappings = element
        .attr("w:prefixMappings")
        .unwrap_or_default()
        .to_string();
    let store_item_id = element
        .attr("w:storeItemID")
        .unwrap_or_default()
        .to_string();
    let store = stores.iter().find(|s| {
        s.item_id
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case(&store_item_id))
    });
    let prefixes = parse_prefix_mappings(&prefix_mappings);
    let selects = |s: &CustomXmlPart| {
        s.root
            .as_ref()
            .is_some_and(|root| xpath_selects(root, &xpath, &prefixes))
    };
    // Word falls back to the namespace of the XPath when no store has the named id.
    let resolves = match store {
        Some(store) => selects(store),
        None => stores.iter().any(selects),
    };
    Some(Binding {
        element: element.name.clone(),
        xpath,
        prefix_mappings,
        store_item_id,
        store_part: store.map(|s| s.part.clone()),
        resolves,
    })
}

/// `xmlns:ns0='urn:a' xmlns:ns1='urn:b'` as prefix → namespace.
fn parse_prefix_mappings(mappings: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut rest = mappings;
    while let Some(start) = rest.find("xmlns:") {
        rest = &rest[start + "xmlns:".len()..];
        let Some((prefix, after)) = rest.split_once('=') else {
            break;
        };
        let after = after.trim_start();
        let Some(quote) = after.chars().next().filter(|c| *c == '\'' || *c == '"') else {
            break;
        };
        let Some((uri, tail)) = after[1..].split_once(quote) else {
            break;
        };
        out.insert(prefix.trim().to_string(), uri.to_string());
        rest = tail;
    }
    out
}

/// Evaluates the XPath subset bindings use: absolute child steps `prefix:name` or
/// `prefix:name[n]`. Anything else counts as not selecting.
fn xpath_selects(root: &Element, xpath: &str, prefixes: &BTreeMap<String, String>) -> bool {
    let Some(path) = xpath.strip_prefix('/') else {
        return false;
    };
    let mut current: Vec<&Element> = Vec::new();
    for (depth, step) in path.split('/').enumerate() {
        let (name, position) = match step.split_once('[') {
            Some((name, rest)) => {
                match rest.strip_suffix(']').and_then(|n| n.parse::<usize>().ok()) {
                    Some(n) if n > 0 => (name, Some(n)),
                    _ => return false,
                }
            }
            None => (step, None),
        };
        let (namespace, local) = match name.split_once(':') {
            Some((prefix, local)) => match prefixes.get(prefix) {
                Some(uri) => (Some(uri.as_str()), local),
                None => return false,
            },
            None => (None, name),
        };
        let matches = |e: &&Element| e.local == local && e.namespace.as_deref() == namespace;
        let candidates: Vec<&Element> = if depth == 0 {
            Some(root).into_iter().filter(matches).collect()
        } else {
            current
                .iter()
                .flat_map(|e| e.elements())
                .filter(matches)
                .collect()
        };
        current = match position {
            Some(n) => candidates.get(n - 1).copied().into_iter().collect(),
            None => candidates,
        };
        if current.is_empty() {
            return false;
        }
    }
    !current.is_empty()
}

fn control_warnings(controls: &[ContentControl], warnings: &mut Vec<Warning>) {
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for control in controls {
        if let Some(id) = control.id.as_deref() {
            *seen.entry(id).or_insert(0) += 1;
        }
        let name = control
            .alias
            .as_deref()
            .or(control.tag.as_deref())
            .unwrap_or("(unnamed)");
        match &control.binding {
            Some(binding) => {
                if binding.store_part.is_none() {
                    warn(
                        warnings,
                        Severity::Warning,
                        "binding-store-not-found",
                        &control.part,
                        format!(
                            "control `{name}` names store {}, which no custom XML part declares",
                            binding.store_item_id
                        ),
                    );
                }
                if !binding.resolves {
                    warn(
                        warnings,
                        Severity::Error,
                        "binding-xpath-unresolved",
                        &control.part,
                        format!(
                            "control `{name}`: `{}` selects nothing in the dataset part",
                            binding.xpath
                        ),
                    );
                }
            }
            None => {
                let tagged = |text: &Option<String>| {
                    text.as_deref()
                        .is_some_and(|t| BC_TAG_PREFIXES.iter().any(|p| t.starts_with(p)))
                };
                let nav = tagged(&control.tag) || tagged(&control.alias);
                if nav && control.kind != "repeatingSectionItem" {
                    warn(
                        warnings,
                        Severity::Warning,
                        "report-control-without-binding",
                        &control.part,
                        format!("control `{name}` is tagged for a report but has no data binding"),
                    );
                }
            }
        }
    }
    for (id, count) in seen.into_iter().filter(|(_, count)| *count > 1) {
        warn(
            warnings,
            Severity::Warning,
            "duplicate-control-id",
            "",
            format!("content control id {id} is used {count} times"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = "urn:microsoft-dynamics-nav/reports/Demo/50100/";

    fn dataset() -> Element {
        xml::parse(format!(r#"<NavWordReportXmlPart xmlns="{NS}"><Header><Name>n</Name><Line><Qty/></Line><Line><Qty/></Line></Header></NavWordReportXmlPart>"#).as_bytes()).unwrap()
    }

    #[test]
    fn dataset_namespace_names_the_report() {
        assert_eq!(
            bc_dataset(&dataset()),
            Some(BcDataset {
                report_name: "Demo".into(),
                report_id: "50100".into()
            })
        );
        assert_eq!(bc_dataset(&xml::parse(b"<Sources xmlns='http://schemas.openxmlformats.org/officeDocument/2006/bibliography'/>").unwrap()), None);
    }

    #[test]
    fn binding_xpaths_are_checked_against_the_dataset() {
        let prefixes = parse_prefix_mappings(&format!("xmlns:ns0='{NS}'"));
        let root = dataset();
        let selects = |xpath: &str| xpath_selects(&root, xpath, &prefixes);
        assert!(selects(
            "/ns0:NavWordReportXmlPart[1]/ns0:Header[1]/ns0:Name[1]"
        ));
        assert!(selects(
            "/ns0:NavWordReportXmlPart[1]/ns0:Header[1]/ns0:Line"
        ));
        assert!(selects(
            "/ns0:NavWordReportXmlPart[1]/ns0:Header[1]/ns0:Line[2]/ns0:Qty[1]"
        ));
        assert!(!selects(
            "/ns0:NavWordReportXmlPart[1]/ns0:Header[1]/ns0:Missing[1]"
        ));
        assert!(!selects(
            "/ns0:NavWordReportXmlPart[1]/ns0:Header[1]/ns0:Line[3]"
        ));
        assert!(!selects("/ns1:NavWordReportXmlPart[1]"));
        assert!(!selects("/NavWordReportXmlPart[1]"));
    }

    #[test]
    fn control_level_follows_what_the_control_wraps() {
        let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
        let doc = format!(
            r#"<w:document xmlns:w="{w}"><w:body><w:tbl><w:sdt><w:sdtPr><w:id w:val="1"/></w:sdtPr><w:sdtContent><w:tr><w:sdt><w:sdtPr><w:id w:val="2"/><w:text/></w:sdtPr><w:sdtContent><w:tc><w:p><w:sdt><w:sdtPr><w:id w:val="3"/></w:sdtPr><w:sdtContent><w:r><w:t>x</w:t></w:r></w:sdtContent></w:sdt></w:p></w:tc></w:sdtContent></w:sdt></w:tr></w:sdtContent></w:sdt></w:tbl><w:sdt><w:sdtPr><w:id w:val="4"/></w:sdtPr><w:sdtContent><w:p/></w:sdtContent></w:sdt></w:body></w:document>"#
        );
        let mut out = Vec::new();
        collect_controls(
            &xml::parse(doc.as_bytes()).unwrap(),
            "word/document.xml",
            Level::Block,
            None,
            0,
            0,
            &[],
            &mut out,
        );
        let seen: Vec<_> = out
            .iter()
            .map(|c| {
                (
                    c.id.as_deref().unwrap(),
                    c.level.as_str(),
                    c.parent,
                    c.kind.as_str(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("1", "row", None, "richText"),
                ("2", "cell", Some(0), "plainText"),
                ("3", "inline", Some(1), "richText"),
                ("4", "block", None, "richText")
            ]
        );
        assert_eq!(out[1].text, "x\n");
    }
}
