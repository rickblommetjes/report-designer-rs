//! The pages of a layout, as designed or filled with a dataset.
//!
//! This is what `rdrs pages` and the WebAssembly module both show. It reads no file.

use std::time::Instant;

use crate::Error;
use crate::bind::{self, BindReport};
use crate::dataset::Dataset;
use crate::design::{self, MarkReport};
use crate::engine::{self, EmbeddedFont, PageImage};

pub struct Options {
    /// Pixels per point.
    pub scale: f32,
    /// Show a value that holds HTML formatted, not as its markup.
    pub format_html: bool,
    /// Without a dataset: show every picture field as a box, whatever its placeholder is.
    pub mark_picture_fields: bool,
}

pub struct Preview {
    pub pages: Vec<PageImage>,
    /// Fonts the layout asks for that are not available, each with the family drawn instead.
    pub substituted_fonts: Vec<(String, String)>,
    /// Fonts the layout carries inside itself, and whether each was drawn with.
    pub embedded_fonts: Vec<EmbeddedFont>,
    /// Embedded fonts that could not be read, each with the reason.
    pub font_problems: Vec<String>,
    /// The picture fields shown as boxes. `None` when that was not asked for, or a dataset was
    /// given.
    pub picture_fields: Option<MarkReport>,
    /// What filling the layout did. `None` when no dataset was given.
    pub binding: Option<BindReport>,
    /// How long each step took, in milliseconds.
    pub timings_ms: Vec<(&'static str, f64)>,
}

/// Fills a copy of `layout` with `dataset`, if one is given, and draws every page.
pub fn pages(
    layout: &[u8],
    dataset: Option<&Dataset>,
    options: &Options,
) -> Result<Preview, Error> {
    let mut timings_ms = Vec::new();
    let mut binding = None;
    let mut picture_fields = None;
    let filled;
    let document = match dataset {
        Some(dataset) => {
            let start = Instant::now();
            let result = bind::fill_with(
                layout,
                dataset,
                &bind::Options {
                    format_html: options.format_html,
                },
            )?;
            timings_ms.push(("binding", milliseconds(start)));
            binding = Some(result.report);
            filled = result.docx;
            filled.as_slice()
        }
        None if options.mark_picture_fields => {
            let marked = design::mark_picture_fields(layout)?;
            picture_fields = Some(marked.report);
            filled = marked.docx;
            filled.as_slice()
        }
        None => layout,
    };
    let start = Instant::now();
    let rendering = engine::render_pages(document, options.scale)?;
    timings_ms.push(("rendering", milliseconds(start)));
    Ok(Preview {
        pages: rendering.pages,
        substituted_fonts: rendering.substituted_fonts,
        embedded_fonts: rendering.embedded_fonts,
        font_problems: rendering.font_problems,
        picture_fields,
        binding,
        timings_ms,
    })
}

pub fn milliseconds(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}
