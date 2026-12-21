//! Compares two inventories: what did an operation preserve, and what did it lose?
//!
//! ZIP bytes are expected to differ after any save. The checks here are about structure and
//! meaning. `critical` checks cover what Business Central needs to bind a dataset to the layout;
//! the others cover formatting fidelity.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::inventory::{ContentControl, Inventory, Severity};
use crate::package::Relationship;

/// Markup that records editor state, not document content. Losing it is reported but does not
/// fail the markup check.
const EDITOR_STATE_ELEMENTS: &[&str] = &["w:proofErr", "w:lastRenderedPageBreak"];

#[derive(Debug, Clone, Serialize)]
pub struct Comparison {
    pub before_sha256: String,
    pub after_sha256: String,
    /// Every critical check passed.
    pub report_structures_preserved: bool,
    /// Every check passed.
    pub lossless: bool,
    pub checks: Vec<Check>,
    pub entries: EntryDiff,
    pub control_differences: Vec<ControlDifference>,
    pub markup: Vec<MarkupDiff>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: &'static str,
    pub critical: bool,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct EntryDiff {
    pub unchanged: usize,
    /// Same name, different bytes.
    pub changed: Vec<String>,
    /// Same bytes, different name: `(before, after)`.
    pub renamed: Vec<(String, String)>,
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ControlDifference {
    pub part: String,
    pub index: usize,
    pub control: String,
    pub field: &'static str,
    pub before: String,
    pub after: String,
}

/// Names mapped to how often they occur `(before, after)`.
pub type Counts = BTreeMap<String, (usize, usize)>;

/// Occurrence counts that differ in one story part.
#[derive(Debug, Clone, Default, Serialize)]
pub struct MarkupDiff {
    pub part: String,
    pub elements_lost: Counts,
    pub elements_gained: Counts,
    pub properties_lost: Counts,
    pub properties_gained: Counts,
}

impl MarkupDiff {
    fn is_empty(&self) -> bool {
        self.elements_lost.is_empty()
            && self.elements_gained.is_empty()
            && self.properties_lost.is_empty()
            && self.properties_gained.is_empty()
    }
}

impl Comparison {
    pub fn of(before: &Inventory, after: &Inventory) -> Comparison {
        let roles = role_names(before, after);
        let entries = entry_diff(before, after, &roles);
        let renames: BTreeMap<&str, &str> = entries
            .renamed
            .iter()
            .map(|(old, new)| (new.as_str(), old.as_str()))
            .collect();
        // Names in `after`, spelled the way `before` spells them.
        let original = |name: &str| {
            let name = roles.get(name).map(String::as_str).unwrap_or(name);
            renames.get(name).copied().unwrap_or(name).to_string()
        };

        let control_differences = control_differences(before, after, &original);
        let markup = markup_diff(before, after, &original);
        let differing = |fields: &[&str]| {
            control_differences
                .iter()
                .filter(|d| fields.contains(&d.field))
                .count()
        };

        let mut checks = Vec::new();
        let mut check = |name, critical, problems: Vec<String>, ok: String| {
            checks.push(Check {
                name,
                critical,
                passed: problems.is_empty(),
                detail: if problems.is_empty() {
                    ok
                } else {
                    problems.join("; ")
                },
            });
        };

        let unused: Vec<&String> = entries
            .removed
            .iter()
            .filter(|p| is_unreferenced(before, p))
            .collect();
        check(
            "package-parts",
            true,
            // Relationship parts are judged by the relationships check, not by their presence.
            entries
                .removed
                .iter()
                .filter(|p| !unused.contains(p) && !p.ends_with(".rels"))
                .map(|p| format!("`{p}` is gone"))
                .collect(),
            format!(
                "{} unchanged, {} rewritten, {} renamed, {} added, none removed",
                entries.unchanged,
                entries.changed.len(),
                entries.renamed.len(),
                entries.added.len()
            ),
        );
        check(
            "custom-xml-parts",
            true,
            custom_xml_problems(before, after, &original),
            format!(
                "{} parts byte-identical, with their properties and references",
                before.custom_xml_parts.len()
            ),
        );
        check(
            "relationships",
            true,
            relationship_problems(before, after, &original),
            format!(
                "all {} original relationships present; every reference resolves",
                before.relationships.len()
            ),
        );
        let identity = differing(&["count", "id", "alias", "tag", "kind", "level", "parent"]);
        check(
            "content-control-identity",
            true,
            (identity > 0)
                .then(|| {
                    format!("{identity} differences in id, alias, tag, kind, level or nesting")
                })
                .into_iter()
                .collect(),
            format!(
                "{} controls keep id, alias, tag, kind, level and nesting",
                before.content_controls.len()
            ),
        );
        let bindings = differing(&["binding"]);
        check(
            "dataset-bindings",
            true,
            (bindings > 0)
                .then(|| format!("{bindings} bindings differ or no longer resolve"))
                .into_iter()
                .collect(),
            format!(
                "{} bindings keep element, XPath, prefix mappings and store, and still resolve",
                before.summary.bound_content_controls
            ),
        );
        let repeating = control_differences
            .iter()
            .filter(|d| {
                d.control.starts_with("repeatingSection")
                    && d.field != "properties"
                    && d.field != "text"
            })
            .count();
        // A section that is gone shifts the controls after it; count the sections themselves too.
        let sections = |inv: &Inventory| {
            (
                inv.summary.repeating_sections,
                inv.summary.repeating_section_items,
            )
        };
        let repeating = repeating + usize::from(sections(before) != sections(after));
        check(
            "repeating-sections",
            true,
            (repeating > 0)
                .then(|| format!("{repeating} differences on repeating sections or their items"))
                .into_iter()
                .collect(),
            format!(
                "{} sections and {} items keep their place and binding",
                before.summary.repeating_sections, before.summary.repeating_section_items
            ),
        );
        let text = differing(&["text"]) + story_text_changes(before, after, &original);
        check(
            "visible-text",
            true,
            (text > 0)
                .then(|| format!("{text} controls or stories show different text"))
                .into_iter()
                .collect(),
            "text of every story and control is unchanged".into(),
        );
        check(
            "unreferenced-stories",
            false,
            unused
                .iter()
                .map(|p| format!("`{p}`, which no section uses, is gone"))
                .collect(),
            "no unused header or footer was dropped".into(),
        );
        let properties = differing(&["properties", "placeholder", "showing_placeholder"]);
        check(
            "content-control-properties",
            false,
            (properties > 0)
                .then(|| format!("{properties} controls have different `w:sdtPr` content"))
                .into_iter()
                .collect(),
            "`w:sdtPr` of every control is equivalent".into(),
        );
        let lost: usize = markup
            .iter()
            .flat_map(|m| m.elements_lost.iter())
            .filter(|(name, _)| !EDITOR_STATE_ELEMENTS.contains(&name.as_str()))
            .map(|(_, (b, a))| b - a)
            .sum();
        let state: usize = markup
            .iter()
            .flat_map(|m| m.elements_lost.iter())
            .filter(|(name, _)| EDITOR_STATE_ELEMENTS.contains(&name.as_str()))
            .map(|(_, (b, a))| b - a)
            .sum();
        check(
            "markup-elements",
            false,
            (lost > 0)
                .then(|| {
                    format!(
                        "{lost} elements lost across {} parts ({state} more are editor state)",
                        markup
                            .iter()
                            .filter(|m| !m.elements_lost.is_empty())
                            .count()
                    )
                })
                .into_iter()
                .collect(),
            format!("no element lost ({state} editor-state markers dropped)"),
        );
        let values: usize = markup
            .iter()
            .map(|m| m.properties_lost.len() + m.properties_gained.len())
            .sum();
        check(
            "markup-properties",
            false,
            (values > 0)
                .then(|| {
                    format!("{values} distinct property values occur a different number of times")
                })
                .into_iter()
                .collect(),
            "every childless element occurs as often, with the same attributes".into(),
        );

        Comparison {
            before_sha256: before.sha256.clone(),
            after_sha256: after.sha256.clone(),
            report_structures_preserved: checks.iter().filter(|c| c.critical).all(|c| c.passed),
            lossless: checks.iter().all(|c| c.passed),
            checks,
            entries,
            control_differences,
            markup,
        }
    }

    pub fn check(&self, name: &str) -> &Check {
        self.checks
            .iter()
            .find(|c| c.name == name)
            .expect("known check name")
    }

    /// A plain-text report for a terminal.
    pub fn report(&self) -> String {
        let mut out = String::new();
        for check in &self.checks {
            let status = if check.passed { "pass" } else { "FAIL" };
            let class = if check.critical {
                "critical"
            } else {
                "fidelity"
            };
            out.push_str(&format!(
                "{status}  {:<27} {class}  {}\n",
                check.name, check.detail
            ));
        }
        for diff in self.control_differences.iter().take(20) {
            out.push_str(&format!(
                "  control {}#{} {} {}: {} -> {}\n",
                diff.part,
                diff.index,
                diff.control,
                diff.field,
                clip(&diff.before),
                clip(&diff.after)
            ));
        }
        if self.control_differences.len() > 20 {
            out.push_str(&format!(
                "  … {} more control differences\n",
                self.control_differences.len() - 20
            ));
        }
        for part in &self.markup {
            for (label, counts) in [
                ("lost", &part.elements_lost),
                ("gained", &part.elements_gained),
            ] {
                if !counts.is_empty() {
                    let list: Vec<String> = counts
                        .iter()
                        .map(|(name, (b, a))| format!("{name} {b}->{a}"))
                        .collect();
                    out.push_str(&format!(
                        "  {} elements {label}: {}\n",
                        part.part,
                        list.join(", ")
                    ));
                }
            }
        }
        out.push_str(&format!(
            "report structures preserved: {}; lossless: {}\n",
            if self.report_structures_preserved {
                "yes"
            } else {
                "NO"
            },
            if self.lossless { "yes" } else { "no" }
        ));
        out
    }
}

fn clip(text: &str) -> String {
    let flat = text.replace('\n', "\\n");
    if flat.chars().count() > 90 {
        format!("{}…", flat.chars().take(90).collect::<String>())
    } else {
        flat
    }
}

fn rels_part(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// Part names in `after` that hold a story `before` keeps under another name, mapped to the
/// name `before` uses. A writer may renumber headers and footers; the role says which is which.
fn role_names(before: &Inventory, after: &Inventory) -> BTreeMap<String, String> {
    let mut names = BTreeMap::new();
    for a in &after.stories {
        let name = match before.stories.iter().find(|b| b.role == a.role) {
            Some(b) => b.part.clone(),
            // Not the story `before` has under this name, if it has one.
            None if before.stories.iter().any(|b| b.part == a.part) => format!("{} (new)", a.part),
            None => continue,
        };
        if name != a.part {
            names.insert(rels_part(&a.part), rels_part(&name));
            names.insert(a.part.clone(), name);
        }
    }
    names
}

/// A header or footer no section refers to, or its relationships part.
fn is_unreferenced(before: &Inventory, part: &str) -> bool {
    before
        .stories
        .iter()
        .filter(|s| s.role.starts_with("unreferenced"))
        .any(|s| s.part == part || rels_part(&s.part) == part)
}

fn entry_diff(
    before: &Inventory,
    after: &Inventory,
    roles: &BTreeMap<String, String>,
) -> EntryDiff {
    let mut diff = EntryDiff::default();
    let after: Vec<(&str, &str)> = after
        .entries
        .iter()
        .map(|a| {
            (
                roles.get(&a.name).map(String::as_str).unwrap_or(&a.name),
                a.sha256.as_str(),
            )
        })
        .collect();
    let mut added: Vec<(&str, &str)> = after
        .iter()
        .filter(|(name, _)| !before.entries.iter().any(|b| b.name == *name))
        .copied()
        .collect();
    for b in &before.entries {
        match after.iter().find(|(name, _)| *name == b.name) {
            Some((_, sha)) if *sha == b.sha256 => diff.unchanged += 1,
            Some(_) => diff.changed.push(b.name.clone()),
            None => match added.iter().position(|(_, sha)| *sha == b.sha256) {
                Some(at) => diff
                    .renamed
                    .push((b.name.clone(), added.remove(at).0.to_string())),
                None => diff.removed.push(b.name.clone()),
            },
        }
    }
    diff.added = added
        .into_iter()
        .map(|(name, _)| name.to_string())
        .collect();
    diff
}

fn custom_xml_problems(
    before: &Inventory,
    after: &Inventory,
    original: &dyn Fn(&str) -> String,
) -> Vec<String> {
    let mut problems = Vec::new();
    let sha_of = |inv: &Inventory, part: &str| {
        inv.entries
            .iter()
            .find(|e| e.name == part)
            .map(|e| e.sha256.clone())
    };
    for b in &before.custom_xml_parts {
        let Some(a) = after
            .custom_xml_parts
            .iter()
            .find(|a| original(&a.part) == b.part)
        else {
            problems.push(format!("`{}` is no longer a custom XML part", b.part));
            continue;
        };
        if a.sha256 != b.sha256 {
            problems.push(format!("`{}` has different bytes", b.part));
        }
        if a.item_id != b.item_id || a.schema_refs != b.schema_refs {
            problems.push(format!(
                "`{}` has a different store id or schema references",
                b.part
            ));
        }
        if let Some(props) = &b.properties_part {
            let same = a
                .properties_part
                .as_deref()
                .is_some_and(|p| sha_of(after, p) == sha_of(before, props));
            if !same {
                problems.push(format!("properties of `{}` changed or are gone", b.part));
            }
        }
        let sources = |list: &[String]| -> Vec<String> {
            let mut list: Vec<String> = list.iter().map(|s| original(s)).collect();
            list.sort();
            list
        };
        if sources(&a.referenced_from) != sources(&b.referenced_from) {
            problems.push(format!(
                "`{}` is referenced from {:?}, was {:?}",
                b.part, a.referenced_from, b.referenced_from
            ));
        }
    }
    problems
}

fn relationship_problems(
    before: &Inventory,
    after: &Inventory,
    original: &dyn Fn(&str) -> String,
) -> Vec<String> {
    let key = |r: &Relationship, rename: bool| {
        let name = |s: &str| if rename { original(s) } else { s.to_string() };
        (
            name(&r.source_part),
            r.rel_type.clone(),
            r.external,
            r.resolved
                .as_deref()
                .map(name)
                .unwrap_or_else(|| r.target.clone())
                .to_ascii_lowercase(),
        )
    };
    let kept: Vec<_> = after.relationships.iter().map(|r| key(r, true)).collect();
    let mut problems: Vec<String> = before
        .relationships
        .iter()
        .filter(|r| !kept.contains(&key(r, false)))
        .map(|r| {
            format!(
                "{} lost its relationship to `{}`",
                if r.source_part.is_empty() {
                    "the package"
                } else {
                    &r.source_part
                },
                r.target
            )
        })
        .collect();
    let broken = |inv: &Inventory| {
        inv.warnings
            .iter()
            .filter(|w| {
                w.severity == Severity::Error && w.code.starts_with("dangling-relationship")
            })
            .count()
    };
    if broken(after) > broken(before) {
        problems.push(format!(
            "{} relationship targets or references no longer resolve",
            broken(after) - broken(before)
        ));
    }
    problems
}

fn control_differences(
    before: &Inventory,
    after: &Inventory,
    original: &dyn Fn(&str) -> String,
) -> Vec<ControlDifference> {
    let mut out = Vec::new();
    let mut parts: Vec<&str> = before
        .content_controls
        .iter()
        .map(|c| c.part.as_str())
        .collect();
    parts.dedup();
    for part in parts {
        let b: Vec<&ContentControl> = before
            .content_controls
            .iter()
            .filter(|c| c.part == part)
            .collect();
        let a: Vec<&ContentControl> = after
            .content_controls
            .iter()
            .filter(|c| original(&c.part) == part)
            .collect();
        if a.len() != b.len() {
            out.push(ControlDifference {
                part: part.to_string(),
                index: 0,
                control: "(all)".into(),
                field: "count",
                before: b.len().to_string(),
                after: a.len().to_string(),
            });
        }
        for (b, a) in b.iter().zip(&a) {
            let label = format!(
                "{} `{}`",
                b.kind,
                b.alias.as_deref().or(b.tag.as_deref()).unwrap_or("")
            );
            let mut field = |field: &'static str, before: String, after: String| {
                if before != after {
                    out.push(ControlDifference {
                        part: part.to_string(),
                        index: b.index,
                        control: label.clone(),
                        field,
                        before,
                        after,
                    });
                }
            };
            let option = |v: &Option<String>| v.clone().unwrap_or_else(|| "(none)".into());
            field("id", option(&b.id), option(&a.id));
            field("alias", option(&b.alias), option(&a.alias));
            field("tag", option(&b.tag), option(&a.tag));
            field("kind", b.kind.clone(), a.kind.clone());
            field("level", b.level.clone(), a.level.clone());
            field(
                "parent",
                format!("{:?} depth {}", b.parent, b.depth),
                format!("{:?} depth {}", a.parent, a.depth),
            );
            let binding = |c: &ContentControl| match &c.binding {
                Some(x) => format!(
                    "{} xpath={} prefixes={} store={} resolves={}",
                    x.element, x.xpath, x.prefix_mappings, x.store_item_id, x.resolves
                ),
                None => "(none)".into(),
            };
            field("binding", binding(b), binding(a));
            field(
                "placeholder",
                option(&b.placeholder),
                option(&a.placeholder),
            );
            field(
                "showing_placeholder",
                b.showing_placeholder.to_string(),
                a.showing_placeholder.to_string(),
            );
            field("text", b.text.clone(), a.text.clone());
            field("properties", b.properties.clone(), a.properties.clone());
        }
    }
    out
}

fn story_text_changes(
    before: &Inventory,
    after: &Inventory,
    original: &dyn Fn(&str) -> String,
) -> usize {
    before
        .stories
        .iter()
        .filter(|b| {
            after
                .stories
                .iter()
                .find(|a| original(&a.part) == b.part)
                .is_some_and(|a| a.text_sha256 != b.text_sha256)
        })
        .count()
}

fn count_diff(
    before: &BTreeMap<String, usize>,
    after: &BTreeMap<String, usize>,
) -> (Counts, Counts) {
    let (mut lost, mut gained) = (BTreeMap::new(), BTreeMap::new());
    for name in before.keys().chain(after.keys()) {
        let (b, a) = (
            before.get(name).copied().unwrap_or(0),
            after.get(name).copied().unwrap_or(0),
        );
        if a < b {
            lost.insert(name.clone(), (b, a));
        } else if a > b {
            gained.insert(name.clone(), (b, a));
        }
    }
    (lost, gained)
}

fn markup_diff(
    before: &Inventory,
    after: &Inventory,
    original: &dyn Fn(&str) -> String,
) -> Vec<MarkupDiff> {
    let mut out = Vec::new();
    for b in &before.stories {
        let Some(a) = after.stories.iter().find(|a| original(&a.part) == b.part) else {
            continue;
        };
        let (elements_lost, elements_gained) = count_diff(&b.element_census, &a.element_census);
        let (properties_lost, properties_gained) =
            count_diff(&b.property_census, &a.property_census);
        let diff = MarkupDiff {
            part: b.part.clone(),
            elements_lost,
            elements_gained,
            properties_lost,
            properties_gained,
        };
        if !diff.is_empty() {
            out.push(diff);
        }
    }
    out
}
