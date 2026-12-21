//! The engine under evaluation: WordCraft's DOCX reader, document model and writer.
//!
//! This is the only module that touches WordCraft. Everything that judges the result lives in
//! [`crate::inventory`] and [`crate::compare`].

use wordcraft_doc::StoryRef;

use crate::Error;

/// The WordCraft revision this harness is built against (see `Cargo.toml`).
pub const WORDCRAFT_REVISION: &str = "8edd3f0ab674fb7fdb51c5b3a73d3677ceaaa3cb";

/// Loads a DOCX into WordCraft's document model and writes it back, changing nothing on purpose.
pub fn round_trip(docx: &[u8]) -> Result<Vec<u8>, Error> {
    let document = wordcraft_docx::read(docx).map_err(|e| Error::Engine(format!("read: {e}")))?;
    wordcraft_docx::write(&document).map_err(|e| Error::Engine(format!("write: {e}")))
}

/// Sets the font size of the one body paragraph whose text is exactly `paragraph_text`.
///
/// The target must be unambiguous: no match, or more than one, is an error.
pub fn set_paragraph_font_size(
    docx: &[u8],
    paragraph_text: &str,
    points: f32,
) -> Result<Vec<u8>, Error> {
    let mut document =
        wordcraft_docx::read(docx).map_err(|e| Error::Engine(format!("read: {e}")))?;
    let matches: Vec<_> = document
        .para_paths(StoryRef::Body)
        .into_iter()
        .filter(|path| {
            document
                .para(StoryRef::Body, path)
                .is_some_and(|p| p.text.trim() == paragraph_text)
        })
        .collect();
    let [path] = matches.as_slice() else {
        return Err(Error::Engine(format!(
            "{} body paragraphs have the text `{paragraph_text}`; expected exactly one",
            matches.len()
        )));
    };
    let paragraph = document
        .para_mut(StoryRef::Body, path)
        .map_err(|e| Error::Engine(format!("paragraph: {e}")))?;
    let end = paragraph.len();
    paragraph
        .format(0, end, &|props| props.size = Some(points))
        .map_err(|e| Error::Engine(format!("format: {e}")))?;
    wordcraft_docx::write(&document).map_err(|e| Error::Engine(format!("write: {e}")))
}
