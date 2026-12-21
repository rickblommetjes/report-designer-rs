//! An XML tree that writes back exactly what it read.
//!
//! Every tag, text run, comment and declaration keeps its original bytes, so a part that is
//! parsed, changed in one place and written differs from the original in that place only.
//! [`crate::xml`] is for reading; this is for changing a copy.

use quick_xml::events::Event;
use quick_xml::reader::NsReader;

use crate::Error;
use crate::xml;

#[derive(Debug, Clone)]
pub enum Node {
    Element(Element),
    /// Text, a comment, a processing instruction: the bytes as they are in the file.
    Raw(Vec<u8>),
}

#[derive(Debug, Clone)]
pub struct Element {
    /// Namespace-resolved name, as in [`crate::xml::Element::name`].
    pub name: String,
    attrs: Vec<(String, String)>,
    /// The start tag as written, `<w:p …>` or `<w:p …/>`.
    open: Vec<u8>,
    /// The end tag as written; empty for a self-closing element.
    close: Vec<u8>,
    pub children: Vec<Node>,
}

#[derive(Debug, Clone)]
pub struct Document {
    prolog: Vec<u8>,
    pub root: Element,
    epilog: Vec<u8>,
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
            Node::Raw(_) => None,
        })
    }

    pub fn elements_mut(&mut self) -> impl Iterator<Item = &mut Element> {
        self.children.iter_mut().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Raw(_) => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.elements().find(|e| e.name == name)
    }

    pub fn child_mut(&mut self, name: &str) -> Option<&mut Element> {
        self.elements_mut().find(|e| e.name == name)
    }

    /// The prefix this element's tag is written with, without the colon; empty if none.
    pub fn prefix(&self) -> String {
        let tag = &self.open[1..];
        let end = tag
            .iter()
            .position(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
            .unwrap_or(tag.len());
        let name = String::from_utf8_lossy(&tag[..end]);
        name.split_once(':')
            .map(|(prefix, _)| prefix.to_string())
            .unwrap_or_default()
    }

    /// Gives a self-closing element an end tag, so it can hold content.
    fn open_up(&mut self) {
        if self.close.is_empty() {
            let name_end = self
                .open
                .iter()
                .position(|b| b.is_ascii_whitespace() || *b == b'/')
                .unwrap_or(self.open.len() - 1);
            self.close = [b"</", &self.open[1..name_end], b">"].concat();
            let slash = self.open.len() - 2;
            self.open.remove(slash);
        }
    }

    /// Replaces the content with text.
    pub fn set_text(&mut self, text: &str) {
        self.open_up();
        self.children = vec![Node::Raw(escape(text).into_bytes())];
    }

    /// Adds a node at a position among the children.
    pub fn insert(&mut self, at: usize, node: Node) {
        self.open_up();
        self.children.insert(at, node);
    }

    /// Adds a node after the existing content.
    pub fn append(&mut self, node: Node) {
        self.open_up();
        self.children.push(node);
    }

    /// Adds `name="value"` to the start tag unless the tag already has an attribute written
    /// with that name. `name` must use a prefix the document declares.
    pub fn add_attr(&mut self, name: &str, value: &str) {
        let written = format!(" {name}=");
        if self
            .open
            .windows(written.len())
            .any(|w| w == written.as_bytes())
            || self
                .open
                .windows(name.len() + 1)
                .any(|w| w[0].is_ascii_whitespace() && &w[1..] == name.as_bytes())
        {
            return;
        }
        let at = self.open.len() - if self.close.is_empty() { 2 } else { 1 };
        self.open.splice(
            at..at,
            format!(" {name}=\"{}\"", escape(value).replace('"', "&quot;")).into_bytes(),
        );
    }

    /// Gives an attribute the tag is written with a new value. `name` is the name as written.
    /// Returns false, changing nothing, if the tag has no such attribute.
    pub fn set_attr(&mut self, name: &str, value: &str) -> bool {
        let written = format!(" {name}=");
        let Some(at) = self
            .open
            .windows(written.len())
            .position(|w| w == written.as_bytes())
        else {
            return false;
        };
        let start = at + written.len();
        let Some(quote) = self
            .open
            .get(start)
            .copied()
            .filter(|q| *q == b'"' || *q == b'\'')
        else {
            return false;
        };
        let Some(length) = self.open[start + 1..].iter().position(|b| *b == quote) else {
            return false;
        };
        let escaped = escape(value).replace('"', "&quot;").replace('\'', "&apos;");
        self.open
            .splice(start + 1..start + 1 + length, escaped.into_bytes());
        if let Some(attr) = self
            .attrs
            .iter_mut()
            .find(|(k, _)| k == name || k.rsplit(':').next() == Some(name))
        {
            attr.1 = value.to_string();
        }
        true
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.open);
        for child in &self.children {
            match child {
                Node::Element(e) => e.write(out),
                Node::Raw(bytes) => out.extend_from_slice(bytes),
            }
        }
        out.extend_from_slice(&self.close);
    }
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl Document {
    /// Parses a UTF-8 part.
    pub fn parse(bytes: &[u8]) -> Result<Document, Error> {
        let mut reader = NsReader::from_reader(bytes);
        let mut stack: Vec<Element> = Vec::new();
        let (mut prolog, mut epilog, mut root) = (Vec::new(), Vec::new(), None);
        let mut position = 0;
        loop {
            let (result, event) = reader
                .read_resolved_event()
                .map_err(|e| Error::Xml(e.to_string()))?;
            let namespace = xml::namespace_of(result);
            if matches!(event, Event::Eof) {
                break;
            }
            // The reader hands out slices of `bytes`. An event's own bytes run from where the
            // previous one ended to the end of its content, plus its closing delimiter.
            let content: &[u8] = &event;
            let offset = (content.as_ptr() as usize).wrapping_sub(bytes.as_ptr() as usize);
            let content_end = offset
                .checked_add(content.len())
                .filter(|end| offset >= position && *end <= bytes.len())
                .ok_or_else(|| Error::Xml("unexpected reader state".into()))?;
            let end = match event {
                Event::Text(_) => content_end,
                Event::GeneralRef(_) => content_end + 1,
                _ => bytes[content_end..]
                    .iter()
                    .position(|b| *b == b'>')
                    .map(|at| content_end + at + 1)
                    .ok_or_else(|| Error::Xml("unterminated markup".into()))?,
            };
            let raw = bytes[position..end].to_vec();
            position = end;
            let mut done = None;
            match event {
                Event::Start(start) => {
                    let parsed = xml::open(&reader, namespace?, &start)?;
                    stack.push(Element {
                        name: parsed.name,
                        attrs: parsed.attrs,
                        open: raw,
                        close: Vec::new(),
                        children: Vec::new(),
                    });
                }
                Event::Empty(start) => {
                    let parsed = xml::open(&reader, namespace?, &start)?;
                    done = Some(Element {
                        name: parsed.name,
                        attrs: parsed.attrs,
                        open: raw,
                        close: Vec::new(),
                        children: Vec::new(),
                    });
                }
                Event::End(_) => {
                    let mut element = stack
                        .pop()
                        .ok_or_else(|| Error::Xml("unbalanced end tag".into()))?;
                    element.close = raw;
                    done = Some(element);
                }
                _ => match stack.last_mut() {
                    Some(parent) => parent.children.push(Node::Raw(raw)),
                    None if root.is_none() => prolog.extend_from_slice(&raw),
                    None => epilog.extend_from_slice(&raw),
                },
            }
            if let Some(element) = done {
                match stack.last_mut() {
                    Some(parent) => parent.children.push(Node::Element(element)),
                    None => root = Some(element),
                }
            }
        }
        Ok(Document {
            prolog,
            root: root.ok_or_else(|| Error::Xml("no root element".into()))?,
            epilog,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.prolog.clone();
        self.root.write(&mut out);
        out.extend_from_slice(&self.epilog);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\u{feff}<?xml version='1.0'?>\n<!-- c --><w:a xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"  w:x = 'R&amp;D' ><w:t/>t &lt; &#65;<![CDATA[<]]><?pi?></w:a >\n";

    #[test]
    fn an_unchanged_document_is_written_byte_for_byte() {
        let document = Document::parse(SAMPLE.as_bytes()).unwrap();
        assert_eq!(document.root.name, "w:a");
        assert_eq!(document.root.attr("w:x"), Some("R&D"));
        assert_eq!(document.root.prefix(), "w");
        assert_eq!(String::from_utf8(document.to_bytes()).unwrap(), SAMPLE);
    }

    #[test]
    fn a_change_touches_only_its_element() {
        let mut document = Document::parse(SAMPLE.as_bytes()).unwrap();
        let t = document.root.child_mut("w:t").unwrap();
        t.set_text("a<b");
        t.add_attr("xml:space", "preserve");
        t.add_attr("xml:space", "default");
        let mut kept =
            Document::parse(b"<a><t xml:space=\"preserve\"> x</t><t xml:space = 'preserve'/></a>")
                .unwrap();
        kept.root
            .elements_mut()
            .for_each(|t| t.add_attr("xml:space", "preserve"));
        assert_eq!(
            kept.to_bytes(),
            b"<a><t xml:space=\"preserve\"> x</t><t xml:space = 'preserve'/></a>"
        );
        document
            .root
            .child_mut("w:t")
            .unwrap()
            .append(Node::Raw(b"!".to_vec()));
        let mut sized = Document::parse(b"<a cx='1' cy = \"2\" x=\"3\"/>").unwrap();
        assert!(
            sized.root.set_attr("cx", "10")
                && sized.root.set_attr("x", "30")
                && !sized.root.set_attr("cy", "20")
        );
        assert_eq!(sized.to_bytes(), b"<a cx='10' cy = \"2\" x=\"30\"/>");
        assert_eq!(sized.root.attr("cx"), Some("10"));
        let mut empty = Document::parse(b"<a><b x='1'/></a>").unwrap();
        empty
            .root
            .child_mut("b")
            .unwrap()
            .append(Node::Raw(b"c".to_vec()));
        assert_eq!(empty.to_bytes(), b"<a><b x='1'>c</b></a>");
        assert_eq!(
            String::from_utf8(document.to_bytes()).unwrap(),
            SAMPLE.replace("<w:t/>", "<w:t xml:space=\"preserve\">a&lt;b!</w:t>")
        );
    }
}
