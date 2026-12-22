//! ReportDesignerRS, spike 1: can a Rust engine load, change and save a Business Central Word
//! report layout without breaking what Business Central needs from it?
//!
//! - [`inventory`] reads a DOCX package and lists the structures a layout depends on.
//! - [`compare`] says what differs between two inventories.
//! - [`engine`] runs the engine under evaluation (WordCraft).
//!
//! The first two never call the third.

pub mod abi;
pub mod bind;
pub mod bytediff;
pub mod compare;
pub mod dataset;
pub mod design;
pub mod edit;
pub mod engine;
pub mod fonts;
pub mod html;
pub mod importable;
pub mod inventory;
pub mod markup;
pub mod package;
pub mod preview;
pub mod xml;

use std::fmt;

#[derive(Debug)]
pub enum Error {
    Zip(String),
    Xml(String),
    /// An error in a named package part.
    Part(String, Box<Error>),
    Engine(String),
    /// A dataset that cannot be read or does not fit the layout.
    Data(String),
    /// An edit that cannot be made as asked.
    Edit(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Zip(message) => write!(f, "not a readable DOCX package: {message}"),
            Error::Xml(message) => write!(f, "invalid XML: {message}"),
            Error::Part(part, error) => write!(f, "{part}: {error}"),
            Error::Engine(message) => write!(f, "WordCraft: {message}"),
            Error::Data(message) => write!(f, "dataset: {message}"),
            Error::Edit(message) => write!(f, "edit: {message}"),
        }
    }
}

impl std::error::Error for Error {}

/// Run sizes (`w:sz`, in half-points) of each body paragraph whose text is exactly `text`.
/// A run without its own size is `None`. Runs without text are skipped.
pub fn paragraph_run_sizes(docx: &[u8], text: &str) -> Result<Vec<Vec<Option<String>>>, Error> {
    let package = package::Package::read(docx)?;
    let Some(root) = package.xml("word/document.xml")? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    root.walk(&mut |e| {
        if e.name == "w:p" && inventory::visible_text(e).trim() == text {
            let mut sizes = Vec::new();
            e.walk(&mut |run| {
                if run.name == "w:r"
                    && run
                        .elements()
                        .any(|c| c.name == "w:t" && !c.text().is_empty())
                {
                    sizes.push(
                        run.child("w:rPr")
                            .and_then(|p| p.child("w:sz"))
                            .and_then(|s| s.attr("w:val"))
                            .map(str::to_string),
                    );
                }
            });
            out.push(sizes);
        }
    });
    Ok(out)
}
