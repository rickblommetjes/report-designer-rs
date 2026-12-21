//! Reads a DOCX as an Open Packaging Conventions ZIP: entries, content types, relationships.

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::Error;
use crate::xml::{self, Element};

/// Largest decompressed part this harness reads. Report layouts are far smaller.
const MAX_PART: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub bytes: Vec<u8>,
    pub compressed: bool,
}

#[derive(Debug, Clone)]
pub struct Package {
    /// Entries in archive order, directories excluded.
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Relationship {
    /// The part that owns the relationship; empty for the package itself.
    pub source_part: String,
    pub rels_part: String,
    pub id: String,
    #[serde(rename = "type")]
    pub rel_type: String,
    pub target: String,
    pub external: bool,
    /// Part name the target resolves to; `None` for external targets.
    pub resolved: Option<String>,
    pub target_exists: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct ContentTypes {
    pub defaults: BTreeMap<String, String>,
    pub overrides: BTreeMap<String, String>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Package {
    pub fn read(bytes: &[u8]) -> Result<Package, Error> {
        let mut archive =
            zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| Error::Zip(e.to_string()))?;
        let mut entries = Vec::new();
        for index in 0..archive.len() {
            let mut file = archive
                .by_index(index)
                .map_err(|e| Error::Zip(e.to_string()))?;
            if file.is_dir() {
                continue;
            }
            let name = file.name().to_string();
            let compressed = file.compression() != zip::CompressionMethod::Stored;
            let mut data = Vec::new();
            (&mut file)
                .take(MAX_PART + 1)
                .read_to_end(&mut data)
                .map_err(|e| Error::Zip(format!("{name}: {e}")))?;
            if data.len() as u64 > MAX_PART {
                return Err(Error::Zip(format!("{name}: larger than {MAX_PART} bytes")));
            }
            entries.push(Entry {
                name,
                bytes: data,
                compressed,
            });
        }
        Ok(Package { entries })
    }

    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.entries
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.bytes.as_slice())
    }

    /// Part lookup the way consumers do it: OPC part names are case-insensitive.
    pub fn find(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.name == name).or_else(|| {
            self.entries
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(name))
        })
    }

    pub fn xml(&self, name: &str) -> Result<Option<Element>, Error> {
        match self.find(name) {
            Some(entry) => xml::parse(&entry.bytes)
                .map(Some)
                .map_err(|e| Error::Part(entry.name.clone(), Box::new(e))),
            None => Ok(None),
        }
    }

    pub fn content_types(&self) -> Result<ContentTypes, Error> {
        let mut types = ContentTypes::default();
        if let Some(root) = self.xml("[Content_Types].xml")? {
            for e in root.elements() {
                let content_type = e.attr("ContentType").unwrap_or_default().to_string();
                match e.local.as_str() {
                    "Default" => types.defaults.insert(
                        e.attr("Extension").unwrap_or_default().to_ascii_lowercase(),
                        content_type,
                    ),
                    "Override" => types.overrides.insert(
                        e.attr("PartName").unwrap_or_default().to_string(),
                        content_type,
                    ),
                    _ => None,
                };
            }
        }
        Ok(types)
    }

    /// Every relationship in the package, in archive order of the `.rels` parts.
    pub fn relationships(&self) -> Result<Vec<Relationship>, Error> {
        let mut out = Vec::new();
        for entry in &self.entries {
            let Some(source_part) = rels_owner(&entry.name) else {
                continue;
            };
            let root = xml::parse(&entry.bytes)
                .map_err(|e| Error::Part(entry.name.clone(), Box::new(e)))?;
            for e in root.elements().filter(|e| e.local == "Relationship") {
                let target = e.attr("Target").unwrap_or_default().to_string();
                let external = e
                    .attr("TargetMode")
                    .is_some_and(|m| m.eq_ignore_ascii_case("External"));
                let resolved = (!external).then(|| resolve(&source_part, &target));
                let target_exists = resolved.as_deref().map(|part| self.find(part).is_some());
                out.push(Relationship {
                    source_part: source_part.clone(),
                    rels_part: entry.name.clone(),
                    id: e.attr("Id").unwrap_or_default().to_string(),
                    rel_type: e.attr("Type").unwrap_or_default().to_string(),
                    target,
                    external,
                    resolved,
                    target_exists,
                });
            }
        }
        Ok(out)
    }
}

/// Writes entries as a ZIP package, in the order given. The same entries give the same bytes.
pub fn write(entries: &[Entry]) -> Result<Vec<u8>, Error> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for entry in entries {
        let method = if entry.compressed {
            zip::CompressionMethod::Deflated
        } else {
            zip::CompressionMethod::Stored
        };
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(method)
            .last_modified_time(zip::DateTime::default());
        writer
            .start_file(entry.name.as_str(), options)
            .map_err(|e| Error::Zip(format!("{}: {e}", entry.name)))?;
        writer
            .write_all(&entry.bytes)
            .map_err(|e| Error::Zip(format!("{}: {e}", entry.name)))?;
    }
    Ok(writer
        .finish()
        .map_err(|e| Error::Zip(e.to_string()))?
        .into_inner())
}

/// `word/_rels/document.xml.rels` belongs to `word/document.xml`; `_rels/.rels` to the package.
fn rels_owner(rels_part: &str) -> Option<String> {
    let rest = rels_part.strip_suffix(".rels")?;
    let (dir, file) = match rest.rsplit_once('/') {
        Some((dir, file)) => (dir, file),
        None => ("", rest),
    };
    let parent = match dir.rsplit_once('/') {
        Some((parent, "_rels")) => parent,
        None if dir == "_rels" => "",
        _ => return None,
    };
    Some(if parent.is_empty() {
        file.to_string()
    } else {
        format!("{parent}/{file}")
    })
}

/// Resolves a relationship target against the part that owns it.
pub fn resolve(source_part: &str, target: &str) -> String {
    let mut segments: Vec<&str> = match target.strip_prefix('/') {
        Some(_) => Vec::new(),
        None => source_part
            .rsplit_once('/')
            .map(|(dir, _)| dir.split('/').collect())
            .unwrap_or_default(),
    };
    for segment in target.trim_start_matches('/').split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    segments.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relationship_parts_name_their_owner() {
        assert_eq!(rels_owner("_rels/.rels").as_deref(), Some(""));
        assert_eq!(
            rels_owner("word/_rels/document.xml.rels").as_deref(),
            Some("word/document.xml")
        );
        assert_eq!(
            rels_owner("customXml/_rels/item1.xml.rels").as_deref(),
            Some("customXml/item1.xml")
        );
        assert_eq!(rels_owner("word/document.xml"), None);
    }

    #[test]
    fn targets_resolve_relative_and_absolute() {
        assert_eq!(
            resolve("word/document.xml", "../customXml/item1.xml"),
            "customXml/item1.xml"
        );
        assert_eq!(
            resolve("word/document.xml", "media/image1.bin"),
            "word/media/image1.bin"
        );
        assert_eq!(
            resolve("word/document.xml", "/customXML/item.xml"),
            "customXML/item.xml"
        );
        assert_eq!(resolve("", "word/document.xml"), "word/document.xml");
        assert_eq!(
            resolve("customXml/item1.xml", "itemProps1.xml"),
            "customXml/itemProps1.xml"
        );
    }
}
