//! A small owned XML tree with namespace-resolved names.
//!
//! Names are reported by namespace, not by the prefix a writer happened to choose, so two
//! serializations of the same markup compare equal.

use std::collections::BTreeMap;

use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::name::ResolveResult;
use quick_xml::reader::NsReader;

use crate::Error;

/// Namespaces that get a conventional prefix in reported names. Anything else is `{uri}local`.
const PREFIXES: &[(&str, &str)] = &[
    (
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
        "w",
    ),
    (
        "http://schemas.microsoft.com/office/word/2010/wordml",
        "w14",
    ),
    (
        "http://schemas.microsoft.com/office/word/2012/wordml",
        "w15",
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
        "r",
    ),
    ("http://schemas.openxmlformats.org/drawingml/2006/main", "a"),
    (
        "http://schemas.openxmlformats.org/drawingml/2006/picture",
        "pic",
    ),
    (
        "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
        "wp",
    ),
    (
        "http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing",
        "wp14",
    ),
    (
        "http://schemas.microsoft.com/office/drawing/2010/main",
        "a14",
    ),
    (
        "http://schemas.openxmlformats.org/markup-compatibility/2006",
        "mc",
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/math",
        "m",
    ),
    ("urn:schemas-microsoft-com:vml", "v"),
    ("urn:schemas-microsoft-com:office:office", "o"),
    ("urn:schemas-microsoft-com:office:word", "w10"),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/customXml",
        "ds",
    ),
    (
        "http://schemas.openxmlformats.org/package/2006/relationships",
        "rel",
    ),
    (
        "http://schemas.openxmlformats.org/package/2006/content-types",
        "ct",
    ),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// `prefix:local` for a known namespace, `{uri}local` for an unknown one, `local` for none.
    pub name: String,
    pub namespace: Option<String>,
    pub local: String,
    /// Attributes in document order, namespace declarations excluded.
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Element(Element),
    Text(String),
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }

    /// Text of every descendant, in document order.
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.collect_text(&mut out);
        out
    }

    fn collect_text(&self, out: &mut String) {
        for node in &self.children {
            match node {
                Node::Text(t) => out.push_str(t),
                Node::Element(e) => e.collect_text(out),
            }
        }
    }

    /// Visits this element and every descendant, parents first.
    pub fn walk<'a>(&'a self, visit: &mut dyn FnMut(&'a Element)) {
        visit(self);
        for e in self.elements() {
            e.walk(visit);
        }
    }

    /// A serialization that depends only on content: attributes sorted, whitespace-only text
    /// dropped. Two elements are equivalent markup exactly when their canonical forms match.
    pub fn canonical(&self) -> String {
        let mut out = String::new();
        self.write_canonical(&mut out);
        out
    }

    fn write_canonical(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.name);
        let mut attrs: Vec<_> = self.attrs.iter().collect();
        attrs.sort();
        for (k, v) in attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            out.push_str(
                &v.replace('&', "&amp;")
                    .replace('"', "&quot;")
                    .replace('<', "&lt;"),
            );
            out.push('"');
        }
        if self
            .children
            .iter()
            .all(|n| matches!(n, Node::Text(t) if t.trim().is_empty()))
        {
            out.push_str("/>");
            return;
        }
        out.push('>');
        for node in &self.children {
            match node {
                Node::Text(t) if t.trim().is_empty() => {}
                Node::Text(t) => out.push_str(&t.replace('&', "&amp;").replace('<', "&lt;")),
                Node::Element(e) => e.write_canonical(out),
            }
        }
        out.push_str("</");
        out.push_str(&self.name);
        out.push('>');
    }
}

fn qualified(namespace: Option<&str>, local: &str) -> String {
    match namespace {
        None => local.to_string(),
        Some(ns) => match PREFIXES.iter().find(|(uri, _)| *uri == ns) {
            Some((_, prefix)) => format!("{prefix}:{local}"),
            None => format!("{{{ns}}}{local}"),
        },
    }
}

pub(crate) fn namespace_of(result: ResolveResult) -> Result<Option<String>, Error> {
    match result {
        ResolveResult::Unbound => Ok(None),
        ResolveResult::Bound(ns) => Ok(Some(String::from_utf8_lossy(ns.as_ref()).into_owned())),
        ResolveResult::Unknown(prefix) => Err(Error::Xml(format!(
            "undeclared namespace prefix `{}`",
            String::from_utf8_lossy(&prefix)
        ))),
    }
}

pub(crate) fn open(
    reader: &NsReader<&[u8]>,
    namespace: Option<String>,
    start: &BytesStart,
) -> Result<Element, Error> {
    let local = String::from_utf8_lossy(start.local_name().as_ref()).into_owned();
    let mut attrs = Vec::new();
    for attr in start.attributes() {
        let attr = attr.map_err(|e| Error::Xml(e.to_string()))?;
        let key = attr.key.as_ref();
        if key == b"xmlns" || key.starts_with(b"xmlns:") {
            continue;
        }
        let (result, attr_local) = reader.resolver().resolve_attribute(attr.key);
        let attr_ns = namespace_of(result)?;
        let attr_local = String::from_utf8_lossy(attr_local.as_ref()).into_owned();
        let value = attr
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map_err(|e| Error::Xml(e.to_string()))?
            .into_owned();
        attrs.push((qualified(attr_ns.as_deref(), &attr_local), value));
    }
    Ok(Element {
        name: qualified(namespace.as_deref(), &local),
        namespace,
        local,
        attrs,
        children: Vec::new(),
    })
}

fn reference(r: &BytesRef) -> Result<String, Error> {
    if let Some(c) = r
        .resolve_char_ref()
        .map_err(|e| Error::Xml(e.to_string()))?
    {
        return Ok(c.to_string());
    }
    let name = r.decode().map_err(|e| Error::Xml(e.to_string()))?;
    match name.as_ref() {
        "amp" => Ok("&".into()),
        "lt" => Ok("<".into()),
        "gt" => Ok(">".into()),
        "quot" => Ok("\"".into()),
        "apos" => Ok("'".into()),
        other => Err(Error::Xml(format!("unsupported entity `&{other};`"))),
    }
}

fn push_text(stack: &mut [Element], text: String) {
    if let Some(top) = stack.last_mut() {
        match top.children.last_mut() {
            Some(Node::Text(existing)) => existing.push_str(&text),
            _ => top.children.push(Node::Text(text)),
        }
    }
}

fn close(stack: &mut Vec<Element>, root: &mut Option<Element>) {
    if let Some(done) = stack.pop() {
        match stack.last_mut() {
            Some(parent) => parent.children.push(Node::Element(done)),
            None => *root = Some(done),
        }
    }
}

/// UTF-16 with a byte order mark, as UTF-8. Business Central writes some dataset parts this way.
fn utf16(bytes: &[u8]) -> Option<Result<String, Error>> {
    let (rest, little_endian) = match bytes {
        [0xFF, 0xFE, rest @ ..] => (rest, true),
        [0xFE, 0xFF, rest @ ..] => (rest, false),
        _ => return None,
    };
    let units = rest.as_chunks::<2>().0.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes(*pair)
        } else {
            u16::from_be_bytes(*pair)
        }
    });
    Some(
        char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .map_err(|e| Error::Xml(format!("invalid UTF-16: {e}"))),
    )
}

/// Parses an XML part in UTF-8, or in UTF-16 with a byte order mark.
pub fn parse(bytes: &[u8]) -> Result<Element, Error> {
    let decoded = utf16(bytes).transpose()?;
    let bytes = match &decoded {
        Some(text) => text.as_bytes(),
        None => bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes),
    };
    let mut reader = NsReader::from_reader(bytes);
    let mut stack: Vec<Element> = Vec::new();
    let mut root = None;
    loop {
        let (result, event) = reader
            .read_resolved_event()
            .map_err(|e| Error::Xml(e.to_string()))?;
        match event {
            Event::Start(start) => {
                let namespace = namespace_of(result)?;
                stack.push(open(&reader, namespace, &start)?);
            }
            Event::Empty(start) => {
                let namespace = namespace_of(result)?;
                stack.push(open(&reader, namespace, &start)?);
                close(&mut stack, &mut root);
            }
            Event::End(_) => close(&mut stack, &mut root),
            Event::Text(text) => push_text(
                &mut stack,
                text.decode()
                    .map_err(|e| Error::Xml(e.to_string()))?
                    .into_owned(),
            ),
            Event::CData(data) => {
                push_text(&mut stack, String::from_utf8_lossy(&data).into_owned())
            }
            Event::GeneralRef(r) => push_text(&mut stack, reference(&r)?),
            Event::Eof => break,
            _ => {}
        }
    }
    root.ok_or_else(|| Error::Xml("no root element".into()))
}

/// `xmlns:ns0='urn:a' xmlns:ns1='urn:b'` as prefix → namespace.
pub fn parse_prefix_mappings(mappings: &str) -> BTreeMap<String, String> {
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
/// `prefix:name[n]`. Anything else selects nothing.
pub fn xpath_select<'a>(
    root: &'a Element,
    xpath: &str,
    prefixes: &BTreeMap<String, String>,
) -> Vec<&'a Element> {
    let Some(path) = xpath.strip_prefix('/') else {
        return Vec::new();
    };
    let mut current: Vec<&Element> = Vec::new();
    for (depth, step) in path.split('/').enumerate() {
        let (name, position) = match step.split_once('[') {
            Some((name, rest)) => {
                match rest.strip_suffix(']').and_then(|n| n.parse::<usize>().ok()) {
                    Some(n) if n > 0 => (name, Some(n)),
                    _ => return Vec::new(),
                }
            }
            None => (step, None),
        };
        let (namespace, local) = match name.split_once(':') {
            Some((prefix, local)) => match prefixes.get(prefix) {
                Some(uri) => (Some(uri.as_str()), local),
                None => return Vec::new(),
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
            return current;
        }
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_namespace_not_the_prefix() {
        let a = parse(br#"<x:p xmlns:x="http://schemas.openxmlformats.org/wordprocessingml/2006/main" x:val="1" plain="2"/>"#).unwrap();
        let b = parse(br#"<p xmlns="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:q="http://schemas.openxmlformats.org/wordprocessingml/2006/main" plain="2" q:val="1"></p>"#).unwrap();
        assert_eq!(a.name, "w:p");
        assert_eq!(a.attr("w:val"), Some("1"));
        assert_eq!(a.canonical(), b.canonical());
    }

    #[test]
    fn text_keeps_entities_and_skips_a_byte_order_mark() {
        let e = parse("\u{feff}<a>R&amp;D &#65;<b>!</b></a>".as_bytes()).unwrap();
        assert_eq!(e.text(), "R&D A!");
        assert_eq!(e.canonical(), "<a>R&amp;D A<b>!</b></a>");
    }

    #[test]
    fn utf16_parts_are_read() {
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(
            "<?xml version=\"1.0\" encoding=\"utf-16\"?><a>é</a>"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        assert_eq!(parse(&bytes).unwrap().text(), "é");
    }

    #[test]
    fn unknown_namespaces_are_spelled_out() {
        let e = parse(br#"<n:Part xmlns:n="urn:microsoft-dynamics-nav/reports/X/1/"/>"#).unwrap();
        assert_eq!(e.name, "{urn:microsoft-dynamics-nav/reports/X/1/}Part");
        assert_eq!(e.local, "Part");
    }
}
