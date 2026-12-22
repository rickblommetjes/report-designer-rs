//! What the design view adds to a layout so that it can be read: a visible box for every picture
//! field.
//!
//! A picture content control holds a placeholder image until Business Central puts the
//! record's picture there. What that placeholder looks like is the layout author's choice: a
//! transparent pixel draws as nothing, and the field cannot be seen. Word shows a frame around
//! the control while editing; that frame is Word's, not the document's.
//!
//! This works on a copy. It is for looking at a layout, never for saving one.

use serde::Serialize;

use crate::Error;
use crate::bind::{IMAGE, find, find_mut};
use crate::markup::{Document, Element, Node, escape};
use crate::package::{self, Package, Relationship};

/// EMU per point, and the size of a box in pixels: one per point.
const EMU_PER_POINT: u64 = 12_700;
const MAX_SIDE: u64 = 2_000;

pub struct Marked {
    pub docx: Vec<u8>,
    pub report: MarkReport,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct MarkReport {
    /// Picture fields now shown as a box.
    pub marked: usize,
    /// Picture fields left as they are, each with the part, the control and the reason.
    pub skipped: Vec<String>,
}

/// A copy of `layout` in which every bound picture content control shows a box of the size the
/// layout gives it, in place of its placeholder. Nothing else changes; the placeholder stays in
/// the package.
pub fn mark_picture_fields(layout: &[u8]) -> Result<Marked, Error> {
    let mut package = Package::read(layout)?;
    let relationships = package.relationships()?;
    let mut marker = Marker {
        relationships: &relationships,
        boxes: Vec::new(),
        report: MarkReport::default(),
    };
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
        let before = marker.report.marked;
        marker.walk(&entry.name, &mut document.root);
        if marker.report.marked != before {
            entry.bytes = document.to_bytes();
        }
    }
    for picture in &marker.boxes {
        let rels = package
            .entries
            .iter_mut()
            .find(|e| e.name == picture.rels_part)
            .ok_or_else(|| Error::Edit(format!("`{}` is gone", picture.rels_part)))?;
        let mut document = Document::parse(&rels.bytes)
            .map_err(|e| Error::Part(rels.name.clone(), Box::new(e)))?;
        let relationship = format!(
            r#"<Relationship Id="{}" Type="{IMAGE}" Target="{}"/>"#,
            picture.id,
            escape(&picture.target)
        );
        document.root.append(Node::Raw(relationship.into_bytes()));
        rels.bytes = document.to_bytes();
        if package.find(&picture.part).is_none() {
            package.entries.push(package::Entry {
                name: picture.part.clone(),
                bytes: box_png(picture.width, picture.height),
                compressed: true,
            });
        }
    }
    Ok(Marked {
        docx: package::write(&package.entries)?,
        report: marker.report,
    })
}

/// One relationship from a story to a box image. Stories share the image of a size.
struct BoxPicture {
    rels_part: String,
    id: String,
    target: String,
    part: String,
    width: u32,
    height: u32,
}

struct Marker<'a> {
    relationships: &'a [Relationship],
    boxes: Vec<BoxPicture>,
    report: MarkReport,
}

impl Marker<'_> {
    fn walk(&mut self, part: &str, element: &mut Element) {
        if element.name == "w:sdt" {
            let field = element.child("w:sdtPr").and_then(|properties| {
                properties.child("w:picture")?;
                properties.child("w:dataBinding")?;
                let name = properties.child("w:alias").or(properties.child("w:tag"));
                Some(name.and_then(|e| e.attr("w:val")).unwrap_or("").to_string())
            });
            if let Some(name) = field {
                match self.mark(part, element) {
                    Ok(()) => self.report.marked += 1,
                    Err(reason) => self
                        .report
                        .skipped
                        .push(format!("{part}: {name}: {reason}")),
                }
            }
        }
        for child in element.elements_mut() {
            self.walk(part, child);
        }
    }

    fn mark(&mut self, part: &str, sdt: &mut Element) -> Result<(), &'static str> {
        let content = sdt
            .child_mut("w:sdtContent")
            .ok_or("the control is empty")?;
        let (mut embed, mut extent) = (None, None);
        find(content, &mut |e| {
            if e.name == "a:blip" && embed.is_none() {
                embed = e.attr("r:embed").map(str::to_string);
            }
            if e.name == "wp:extent" && extent.is_none() {
                let side = |name: &str| e.attr(name).and_then(|v| v.parse::<u64>().ok());
                extent = side("cx").zip(side("cy"));
            }
        });
        let placeholder = embed
            .and_then(|id| {
                self.relationships
                    .iter()
                    .find(|r| r.source_part == part && r.id == id && !r.external)
            })
            .ok_or("the control has no embedded picture to replace")?;
        let (cx, cy) = extent.ok_or("the control's picture has no size")?;
        let pixels = |emu: u64| (emu / EMU_PER_POINT).clamp(1, MAX_SIDE) as u32;
        let (width, height) = (pixels(cx), pixels(cy));

        let folder = placeholder
            .target
            .rsplit_once('/')
            .map(|(folder, _)| format!("{folder}/"))
            .unwrap_or_default();
        let target = format!("{folder}rdrs-picture-field-{width}x{height}.png");
        let known = self
            .boxes
            .iter()
            .find(|b| b.rels_part == placeholder.rels_part && b.target == target)
            .map(|b| b.id.clone());
        let id = known.unwrap_or_else(|| {
            let id = format!("rdrsPictureField{}", self.boxes.len() + 1);
            self.boxes.push(BoxPicture {
                rels_part: placeholder.rels_part.clone(),
                id: id.clone(),
                part: package::resolve(part, &target),
                target,
                width,
                height,
            });
            id
        });
        let mut pointed = false;
        find_mut(content, &mut |e| {
            if e.name == "a:blip" {
                pointed |= e.set_attr("r:embed", &id);
            }
        });
        if pointed {
            Ok(())
        } else {
            Err(
                "the picture reference of the control is written in a way this engine does not change",
            )
        }
    }
}

/// A box with a border and two diagonals, as a greyscale PNG with transparency: boxes that
/// overlap, and what lies under a box, stay visible.
fn box_png(width: u32, height: u32) -> Vec<u8> {
    // Grey and opacity.
    const FILL: [u8; 2] = [0x80, 0x30];
    const LINE: [u8; 2] = [0x60, 0xC0];
    let (w, h) = (width as usize, height as usize);
    // Each row starts with the byte that says it is not filtered.
    let mut rows = Vec::with_capacity(h * (2 * w + 1));
    for y in 0..h {
        rows.push(0);
        for x in 0..w {
            let edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            // A diagonal from corner to corner, one pixel thick.
            let (across, along) = (w - 1, h - 1);
            let on = |x: usize| 2 * (x * along).abs_diff(y * across) <= across.max(along);
            let (down, up) = (on(x), on(across - x));
            rows.extend_from_slice(if edge || down || up { &LINE } else { &FILL });
        }
    }
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    // 8 bits per sample, greyscale with alpha, the only compression and filter methods, not
    // interlaced.
    header.extend_from_slice(&[8, 4, 0, 0, 0]);

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &zlib_stored(&rows));
    chunk(&mut png, b"IEND", &[]);
    png
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = png.len();
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    let checksum = crc32(&png[start..]);
    png.extend_from_slice(&checksum.to_be_bytes());
}

/// `data` as a zlib stream of blocks that are not compressed. The package compresses the part.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut blocks = data.chunks(0xFFFF).peekable();
    while let Some(block) = blocks.next() {
        let length = block.len() as u16;
        out.push(u8::from(blocks.peek().is_none()));
        out.extend_from_slice(&length.to_le_bytes());
        out.extend_from_slice(&(!length).to_le_bytes());
        out.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in data {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    out.extend_from_slice(&(b << 16 | a).to_be_bytes());
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                crc >> 1 ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksums_are_the_standard_ones() {
        // The check values of CRC-32 and Adler-32 for "123456789".
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert!(zlib_stored(b"123456789").ends_with(&0x091E_01DEu32.to_be_bytes()));
        // A stream longer than one block is split, and only the last block says it is the last.
        let long = zlib_stored(&vec![7u8; 0x1_0000]);
        assert_eq!((long[2], long[2 + 5 + 0xFFFF]), (0, 1));
        assert_eq!(long.len(), 2 + 5 + 0xFFFF + 5 + 1 + 4);
    }

    #[test]
    fn a_box_has_a_border_and_a_diagonal_through_its_corners_and_centre() {
        let png = box_png(5, 3);
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        // IHDR: 5 by 3.
        assert_eq!(png[16..24], [0, 0, 0, 5, 0, 0, 0, 3]);
        // The rows, after the 2 bytes of the zlib header and the 5 of the block header.
        let data = png.windows(4).position(|w| w == b"IDAT").unwrap() + 4 + 7;
        // Grey of each pixel; every row starts with its filter byte.
        let greys = |png: &[u8], data: usize, width: usize, row: usize| -> Vec<u8> {
            let start = data + row * (2 * width + 1) + 1;
            png[start..start + 2 * width]
                .iter()
                .step_by(2)
                .copied()
                .collect()
        };
        let (l, f) = (0x60, 0x80);
        for row in 0..3 {
            assert_eq!(
                greys(&png, data, 5, row),
                [l; 5],
                "a box this small is all lines"
            );
        }
        let wide = box_png(9, 5);
        let data = wide.windows(4).position(|w| w == b"IDAT").unwrap() + 4 + 7;
        assert_eq!(greys(&wide, data, 9, 2), [l, f, f, l, l, l, f, f, l]);
        assert_eq!(greys(&wide, data, 9, 1), [l, l, l, l, f, l, l, l, l]);
    }
}
