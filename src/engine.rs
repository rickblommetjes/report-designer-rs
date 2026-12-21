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

/// One page of a layout as WordCraft draws it.
pub struct PageImage {
    /// Pages in the document.
    pub pages: usize,
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
}

/// Lays the document out for print and draws one page. `page` counts from 1; `scale` is pixels
/// per point.
pub fn render_page(docx: &[u8], page: usize, scale: f32) -> Result<PageImage, Error> {
    let document = wordcraft_docx::read(docx).map_err(|e| Error::Engine(format!("read: {e}")))?;
    let options = wordcraft_layout::LayoutOptions {
        view: wordcraft_layout::ViewMode::Print,
        ..Default::default()
    };
    let layout = wordcraft_layout::layout(
        &document,
        &mut wordcraft_layout::LayoutCache::new(),
        &options,
    );
    let pages = layout.pages.len();
    let laid_out = page
        .checked_sub(1)
        .and_then(|index| layout.pages.get(index))
        .ok_or_else(|| Error::Engine(format!("no page {page}; the document has {pages}")))?;
    // The printed page: headers and footers at full strength, not dimmed as while editing.
    let mut options = wordcraft_render::RenderOptions::default();
    options.display.dim_header = false;
    let image = wordcraft_render::render_page(&document, laid_out, scale, &options);
    let png = image.to_png();
    if png.is_empty() {
        return Err(Error::Engine("the page could not be encoded as PNG".into()));
    }
    Ok(PageImage {
        pages,
        width: image.width,
        height: image.height,
        png,
    })
}

/// Makes the font files of a directory available to layout and rendering, next to the fonts
/// WordCraft bundles and the ones installed on the system. Returns how many font files were
/// loaded and how many were skipped. The fonts stay for the life of the process.
pub fn load_fonts(directory: &std::path::Path) -> (usize, usize) {
    let (loaded, skipped) = wordcraft_fonts::FontDb::global().load_user_fonts(directory);
    (loaded.len(), skipped.len())
}
