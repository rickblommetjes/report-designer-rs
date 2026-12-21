//! Reads the HTML a report value may hold into text with emphasis, line breaks and lists.
//!
//! Only structure and emphasis are taken from the HTML. Fonts, sizes, colours and alignment are
//! left to the layout. The tags are those RDLC interprets: `b`, `i`, `u`, `s`, `br`, `p`,
//! `div`, `span`, `h1` to `h6`, `ul`, `ol`, `li`, `a` and `font`. The text inside any other tag
//! is kept, and the tag is reported.

use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Text {
        text: String,
        bold: bool,
        italic: bool,
        underline: bool,
        strike: bool,
    },
    Break,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Formatted {
    pub pieces: Vec<Piece>,
    /// Tags outside the supported set, whose text was kept without them.
    pub ignored_tags: BTreeSet<String>,
}

/// A value that holds markup: it starts with a tag and has an end tag or a self-closing one.
pub fn looks_like_html(value: &str) -> bool {
    let trimmed = value.trim_start();
    trimmed.starts_with('<') && (value.contains("</") || value.contains("/>"))
}

#[derive(Default)]
struct State {
    out: Formatted,
    bold: usize,
    italic: usize,
    underline: usize,
    strike: usize,
    /// A block ended or began since the last text: the next text starts on a new line.
    pending_break: bool,
    /// Numbering of the open lists: `None` for a bulleted list.
    lists: Vec<Option<usize>>,
    /// Inside `style` or `script`, whose content is not text.
    hidden: usize,
}

impl State {
    fn block(&mut self) {
        if !self.out.pieces.is_empty() && self.out.pieces.last() != Some(&Piece::Break) {
            self.pending_break = true;
        }
    }

    fn text(&mut self, text: &str) {
        if self.hidden > 0 {
            return;
        }
        // White space collapses to one space, and none at the start of a line.
        let mut collapsed = String::new();
        let at_line_start =
            self.pending_break || matches!(self.out.pieces.last(), None | Some(Piece::Break));
        let mut space = at_line_start
            || matches!(self.out.pieces.last(), Some(Piece::Text { text, .. }) if text.ends_with(' '));
        for c in text.chars() {
            if c.is_whitespace() && c != '\u{a0}' {
                if !space {
                    collapsed.push(' ');
                }
                space = true;
            } else {
                collapsed.push(c);
                space = false;
            }
        }
        if collapsed.is_empty() {
            return;
        }
        if std::mem::take(&mut self.pending_break) {
            self.out.pieces.push(Piece::Break);
        }
        let (bold, italic, underline, strike) = (
            self.bold > 0,
            self.italic > 0,
            self.underline > 0,
            self.strike > 0,
        );
        match self.out.pieces.last_mut() {
            Some(Piece::Text {
                text,
                bold: b,
                italic: i,
                underline: u,
                strike: s,
            }) if (*b, *i, *u, *s) == (bold, italic, underline, strike) => {
                text.push_str(&collapsed)
            }
            _ => self.out.pieces.push(Piece::Text {
                text: collapsed,
                bold,
                italic,
                underline,
                strike,
            }),
        }
    }

    fn tag(&mut self, name: &str, closing: bool) {
        let count = |n: &mut usize| {
            if closing {
                *n = n.saturating_sub(1)
            } else {
                *n += 1
            }
        };
        match name {
            "b" => count(&mut self.bold),
            "i" => count(&mut self.italic),
            "u" => count(&mut self.underline),
            "s" => count(&mut self.strike),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.block();
                count(&mut self.bold);
            }
            "br" => {
                self.pending_break = false;
                self.out.pieces.push(Piece::Break);
            }
            "p" | "div" => self.block(),
            "ul" | "ol" => {
                self.block();
                if closing {
                    self.lists.pop();
                } else {
                    self.lists.push((name == "ol").then_some(0));
                }
            }
            "li" => {
                self.block();
                if !closing {
                    let marker = match self.lists.last_mut() {
                        Some(Some(number)) => {
                            *number += 1;
                            format!("{number}. ")
                        }
                        _ => "\u{2022} ".to_string(),
                    };
                    self.text(&marker);
                }
            }
            "span" | "a" | "font" => {}
            "style" | "script" => count(&mut self.hidden),
            other => {
                self.out.ignored_tags.insert(other.to_string());
            }
        }
    }
}

fn entity(name: &str) -> Option<char> {
    let code = match name {
        "amp" => return Some('&'),
        "lt" => return Some('<'),
        "gt" => return Some('>'),
        "quot" => return Some('"'),
        "apos" => return Some('\''),
        "nbsp" => return Some('\u{a0}'),
        _ => name.strip_prefix('#')?,
    };
    let number = match code.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
        None => code.parse().ok()?,
    };
    char::from_u32(number)
}

/// Text with its character references resolved. An unknown reference stays as written.
fn decode(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let resolved = rest[1..]
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| entity(&rest[1..=end]).map(|c| (c, end + 2)));
        match resolved {
            Some((c, length)) => {
                out.push(c);
                rest = &rest[length..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// Where a tag that starts at the beginning of `markup` ends: after its `>`, not counting one
/// inside a quoted attribute value.
fn tag_end(markup: &str) -> Option<usize> {
    let mut quote = None;
    for (at, c) in markup.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            (None, '>') => return Some(at + 1),
            _ => {}
        }
    }
    None
}

pub fn parse(value: &str) -> Formatted {
    let mut state = State::default();
    let mut rest = value;
    while let Some(at) = rest.find('<') {
        state.text(&decode(&rest[..at]));
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment
                .find("-->")
                .map(|end| &comment[end + 3..])
                .unwrap_or("");
            continue;
        }
        let starts_tag =
            rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        let Some(end) = tag_end(rest).filter(|_| starts_tag) else {
            // A lone `<` is text.
            state.text("<");
            rest = &rest[1..];
            continue;
        };
        let inner = rest[1..end - 1].trim().trim_end_matches('/');
        let closing = inner.starts_with('/');
        let name: String = inner
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        if !name.is_empty() {
            state.tag(&name, closing);
        }
        rest = &rest[end..];
    }
    state.text(&decode(rest));

    // Nothing is shown after the last text: no break, and no line of spaces.
    let pieces = &mut state.out.pieces;
    while let Some(last) = pieces.last_mut() {
        match last {
            Piece::Break => {
                pieces.pop();
            }
            Piece::Text { text, .. } => {
                let kept = text.trim_end_matches([' ', '\u{a0}']).len();
                if kept == 0 {
                    pieces.pop();
                } else {
                    text.truncate(kept);
                    break;
                }
            }
        }
    }
    state.out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pieces in a compact notation: `*bold*`, `/italic/`, `_underline_`, `~strike~`, `|` a break.
    fn show(value: &str) -> String {
        parse(value)
            .pieces
            .iter()
            .map(|piece| match piece {
                Piece::Break => "|".to_string(),
                Piece::Text {
                    text,
                    bold,
                    italic,
                    underline,
                    strike,
                } => {
                    let marks: String = [
                        (*bold, '*'),
                        (*italic, '/'),
                        (*underline, '_'),
                        (*strike, '~'),
                    ]
                    .iter()
                    .filter(|(on, _)| *on)
                    .map(|(_, mark)| *mark)
                    .collect();
                    format!("{marks}{text}{}", marks.chars().rev().collect::<String>())
                }
            })
            .collect()
    }

    #[test]
    fn emphasis_and_breaks_are_read() {
        assert_eq!(
            show("<b>H225</b> Highly flammable.<br/><b>H319</b>  Causes\n irritation.<br/><br/>"),
            "*H225* Highly flammable.|*H319* Causes irritation."
        );
        assert_eq!(
            show("a <i>b <u>c</u></i> <s>d</s> <B>E</B>"),
            "a /b //_c_/ ~d~ *E*"
        );
        assert_eq!(show("x<br>y<BR />z"), "x|y|z");
    }

    #[test]
    fn blocks_start_a_new_line_once() {
        assert_eq!(
            show("<div><p>One</p><p>Two</p></div><div>Three</div>"),
            "One|Two|Three"
        );
        assert_eq!(show("<h2>Title</h2><p>Text</p>"), "*Title*|Text");
        assert_eq!(show("<p>One<br></p><p>Two</p>"), "One|Two");
    }

    #[test]
    fn lists_get_markers() {
        assert_eq!(
            show(
                "Use:<ul><li>gloves</li><li>mask</li></ul><ol><li>open</li><li><b>stir</b></li></ol>"
            ),
            "Use:|\u{2022} gloves|\u{2022} mask|1. open|2. *stir*"
        );
    }

    #[test]
    fn styles_are_not_formatting_and_entities_are_text() {
        let editor = r#"<div style="font-family: &quot;Segoe UI&quot;; line-height: 20px"><span style="font-size: 13.3333px; color: rgba(0, 0, 0, 1)"><b style="box-sizing: border-box">PAINT</b><br style="x"></span><span>Stir &amp; apply &lt;3% at 610 g/m&#178;.</span><span style="font-size: 10.5pt">&nbsp;</span></div>"#;
        assert_eq!(show(editor), "*PAINT*|Stir & apply <3% at 610 g/m\u{b2}.");
        assert_eq!(
            show("<a href=\"http://x/?a>b\">link</a> <font color=red>red</font> a < b &unknown; &"),
            "link red a < b &unknown; &"
        );
    }

    #[test]
    fn other_tags_are_reported_and_their_text_kept() {
        let formatted = parse(
            "<table><tr><td>cell</td></tr></table><strong>strong</strong><style>p{}</style><!-- note -->",
        );
        assert_eq!(
            formatted
                .ignored_tags
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["strong", "table", "td", "tr"]
        );
        assert_eq!(
            formatted.pieces,
            [Piece::Text {
                text: "cellstrong".into(),
                bold: false,
                italic: false,
                underline: false,
                strike: false
            }]
        );
    }

    #[test]
    fn markup_is_told_from_text() {
        assert!(
            looks_like_html(" <div style=\"x\">a</div>")
                && looks_like_html("<b>H225</b> text<br/>")
        );
        assert!(
            !looks_like_html("a < b") && !looks_like_html("<none>") && !looks_like_html("1 </ 2")
        );
    }
}
