//! The fonts a layout carries inside itself.
//!
//! Word can save a document's fonts with it ("Embed fonts in the file"). Each is a part,
//! usually `word/fonts/fontN.odttf`, that `word/fontTable.xml` refers to by relationship. The
//! first 32 bytes of the part are XORed with a key, the `w:fontKey` GUID of the reference
//! (ECMA-376 Part 1, 17.8.1).
//!
//! This reads the package itself and does not use the engine.

use crate::Error;
use crate::package::Package;

const FONT_TABLE: &str = "word/fontTable.xml";
const STYLES: [(&str, &str); 4] = [
    ("w:embedRegular", "regular"),
    ("w:embedBold", "bold"),
    ("w:embedItalic", "italic"),
    ("w:embedBoldItalic", "bold italic"),
];

pub struct EmbeddedFont {
    /// The family the font table gives the font, which is the name the text asks for.
    pub family: String,
    pub style: &'static str,
    pub part: String,
    /// The font file, readable.
    pub bytes: Vec<u8>,
}

#[derive(Default)]
pub struct Embedded {
    pub fonts: Vec<EmbeddedFont>,
    /// Fonts the table says are embedded and that could not be read, each with the reason.
    pub problems: Vec<String>,
}

/// The fonts embedded in a layout, in the order of its font table. A font that is referred to
/// and cannot be read is reported, not skipped silently.
pub fn embedded(docx: &[u8]) -> Result<Embedded, Error> {
    let package = Package::read(docx)?;
    let mut out = Embedded::default();
    let Some(table) = package.xml(FONT_TABLE)? else {
        return Ok(out);
    };
    let relationships = package.relationships()?;
    for font in table.elements().filter(|e| e.name == "w:font") {
        let family = font.attr("w:name").unwrap_or_default();
        for (element, style) in STYLES {
            for reference in font.elements().filter(|e| e.name == element) {
                let read = || {
                    let id = reference.attr("r:id").ok_or("no relationship id")?;
                    let part = relationships
                        .iter()
                        .find(|r| r.source_part.eq_ignore_ascii_case(FONT_TABLE) && r.id == id)
                        .and_then(|r| r.resolved.as_deref())
                        .ok_or_else(|| format!("relationship {id} does not name a part"))?;
                    let entry = package
                        .find(part)
                        .ok_or_else(|| format!("{part} is not in the package"))?;
                    let mut bytes = entry.bytes.clone();
                    if let Some(key) = reference.attr("w:fontKey") {
                        reveal(&mut bytes, key)?;
                    }
                    if !is_font(&bytes) {
                        return Err(format!("{part} is not a font file"));
                    }
                    Ok((entry.name.clone(), bytes))
                };
                match read() {
                    Ok((part, bytes)) => out.fonts.push(EmbeddedFont {
                        family: family.to_string(),
                        style,
                        part,
                        bytes,
                    }),
                    Err(reason) => out.problems.push(format!("{family} {style}: {reason}")),
                }
            }
        }
    }
    Ok(out)
}

/// Undoes the obfuscation: the key is the GUID's 16 bytes read from its last hex pair to its
/// first, applied twice over the first 32 bytes.
fn reveal(bytes: &mut [u8], guid: &str) -> Result<(), String> {
    let digits: Vec<u8> = guid
        .chars()
        .filter_map(|c| c.to_digit(16).map(|d| d as u8))
        .collect();
    let stripped = guid.chars().filter(|c| !"{}-".contains(*c)).count();
    if digits.len() != 32 || stripped != 32 {
        return Err(format!("the key `{guid}` is not a GUID"));
    }
    if bytes.len() < 32 {
        return Err("the part is shorter than 32 bytes".into());
    }
    let key: Vec<u8> = digits.chunks(2).rev().map(|d| d[0] << 4 | d[1]).collect();
    for (index, byte) in bytes[..32].iter_mut().enumerate() {
        *byte ^= key[index % 16];
    }
    Ok(())
}

/// TrueType, OpenType with CFF outlines, or a collection.
fn is_font(bytes: &[u8]) -> bool {
    matches!(
        bytes.get(..4),
        Some([0, 1, 0, 0] | b"OTTO" | b"ttcf" | b"true")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::{self, Entry};

    const GUID: &str = "{00112233-4455-6677-8899-AABBCCDDEEFF}";

    /// SYNTHETIC: a package with only a font table, its relationships and the parts given. The
    /// "font" is a TrueType header followed by zeros. Not a layout and not a usable font.
    fn package(references: &str, parts: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let entry = |name: &str, bytes: Vec<u8>| Entry {
            name: name.into(),
            bytes,
            compressed: true,
        };
        let table = format!(
            r#"<w:fonts xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:font w:name="Plain"/><w:font w:name="Test Sans">{references}</w:font></w:fonts>"#
        );
        let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/font" Target="fonts/font1.odttf"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/font" Target="fonts/font2.ttf"/></Relationships>"#;
        let mut entries = vec![
            entry(FONT_TABLE, table.into_bytes()),
            entry("word/_rels/fontTable.xml.rels", rels.into()),
        ];
        entries.extend(parts.iter().map(|(name, bytes)| entry(name, bytes.clone())));
        package::write(&entries).unwrap()
    }

    fn plain() -> Vec<u8> {
        let mut font = vec![0u8; 40];
        font[1] = 1;
        font
    }

    #[test]
    fn an_obfuscated_and_a_plain_font_are_read_and_the_rest_is_reported() {
        let mut hidden = plain();
        // The key bytes run from the GUID's last hex pair to its first.
        let key: Vec<u8> = (0..16u8).rev().map(|i| i * 0x11).collect();
        for (index, byte) in hidden[..32].iter_mut().enumerate() {
            *byte ^= key[index % 16];
        }
        let docx = package(
            &format!(
                r#"<w:embedRegular r:id="rId1" w:fontKey="{GUID}"/><w:embedBold r:id="rId2"/><w:embedItalic r:id="rId9"/><w:embedBoldItalic r:id="rId1" w:fontKey="{{00000000-0000-0000-0000-000000000001}}"/>"#
            ),
            &[
                ("word/fonts/font1.odttf", hidden),
                ("word/fonts/font2.ttf", plain()),
            ],
        );
        let found = embedded(&docx).unwrap();
        let fonts: Vec<_> = found
            .fonts
            .iter()
            .map(|f| (f.family.as_str(), f.style, f.part.as_str(), &f.bytes))
            .collect();
        assert_eq!(
            fonts,
            [
                ("Test Sans", "regular", "word/fonts/font1.odttf", &plain()),
                ("Test Sans", "bold", "word/fonts/font2.ttf", &plain()),
            ]
        );
        assert_eq!(
            found.problems,
            [
                "Test Sans italic: relationship rId9 does not name a part",
                "Test Sans bold italic: word/fonts/font1.odttf is not a font file",
            ]
        );
    }

    #[test]
    fn a_missing_part_a_bad_key_and_a_layout_without_a_font_table_are_handled() {
        let docx = package(
            r#"<w:embedRegular r:id="rId1" w:fontKey="{0011}"/><w:embedBold r:id="rId2"/><w:embedItalic/>"#,
            &[("word/fonts/font1.odttf", plain())],
        );
        assert_eq!(
            embedded(&docx).unwrap().problems,
            [
                "Test Sans regular: the key `{0011}` is not a GUID",
                "Test Sans bold: word/fonts/font2.ttf is not in the package",
                "Test Sans italic: no relationship id",
            ]
        );

        let empty = package::write(&[]).unwrap();
        let found = embedded(&empty).unwrap();
        assert!(found.fonts.is_empty() && found.problems.is_empty());
    }
}
