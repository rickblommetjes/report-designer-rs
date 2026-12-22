//! The library as one function from bytes to bytes, which is what a WebAssembly module exports.
//!
//! A request and an answer are both a *frame*: a list of byte strings.
//!
//! ```text
//! u32 count | count x u32 length | the parts, one after the other      (little-endian)
//! ```
//!
//! Part 0 is JSON. In a request it names the operation and its options; the other parts are the
//! documents it works on. In an answer it is `{"ok":true,"result":…}` or
//! `{"ok":false,"error":"…"}`; the other parts are the documents or images produced.
//!
//! Nothing here reads or writes a file, and an input is never changed: an edited layout is a
//! new part of the answer.

use std::time::Instant;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::bytediff::ByteDiff;
use crate::compare::Comparison;
use crate::dataset::Dataset;
use crate::inventory::Inventory;
use crate::{bind, edit, engine, importable, preview};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
// Every variant has braces: serde refuses an unknown option only for a variant with fields.
enum Request {
    /// Parts: font files. They stay available until the module is unloaded. So do the fonts
    /// embedded in a layout that `pages` draws: a host that wants each layout drawn the same
    /// way whatever was drawn before starts a new instance after such a layout.
    Fonts {},
    /// Parts: a layout, optionally a dataset. Answer parts: one PNG per page.
    Pages {
        #[serde(default = "default_scale")]
        scale: f32,
        #[serde(default)]
        raw_html: bool,
        /// Without a dataset: show every picture field as a box.
        #[serde(default)]
        mark_picture_fields: bool,
    },
    /// Parts: a layout.
    Inspect {},
    /// Parts: a dataset.
    Dataset {},
    /// Parts: a layout, a dataset. Answer parts: the filled layout.
    Fill {
        #[serde(default)]
        raw_html: bool,
    },
    /// Parts: a layout. Answer parts: the edited layout.
    Edit { paragraph: String, font_size: f32 },
    /// Parts: a layout. Answer parts: the layout without external template references.
    Importable {},
    /// Parts: a layout.
    Neutral {},
    /// Parts: a layout before, a layout after.
    Compare {
        #[serde(default)]
        bytes: bool,
    },
}

fn default_scale() -> f32 {
    2.0
}

/// Carries out the request in `frame` and returns the answer as a frame. A request that cannot
/// be read or carried out is answered with an error; it is not a panic.
pub fn call(frame: &[u8]) -> Vec<u8> {
    match run(frame) {
        Ok((result, parts)) => {
            let head = json!({"ok": true, "result": result}).to_string();
            let mut all = vec![head.as_bytes()];
            all.extend(parts.iter().map(Vec::as_slice));
            encode(&all)
        }
        Err(error) => encode(&[json!({"ok": false, "error": error}).to_string().as_bytes()]),
    }
}

fn run(frame: &[u8]) -> Result<(Value, Vec<Vec<u8>>), String> {
    let parts = decode(frame)?;
    let (head, parts) = parts.split_first().ok_or("the request has no parts")?;
    let request: Request =
        serde_json::from_slice(head).map_err(|e| format!("the request is not understood: {e}"))?;
    let expect = |counts: std::ops::RangeInclusive<usize>, what: &str| {
        if counts.contains(&parts.len()) {
            Ok(())
        } else {
            Err(format!("expected {what}, got {} part(s)", parts.len()))
        }
    };
    let text = |error: crate::Error| error.to_string();
    let value = |v: Result<Value, serde_json::Error>| v.map_err(|e| e.to_string());
    match request {
        Request::Fonts {} => {
            let faces = engine::add_fonts(parts.iter().map(|p| p.to_vec()).collect());
            Ok((json!({"files": parts.len(), "faces": faces}), Vec::new()))
        }
        Request::Pages {
            scale,
            raw_html,
            mark_picture_fields,
        } => {
            expect(1..=2, "a layout and optionally a dataset")?;
            if !(0.1..=8.0).contains(&scale) {
                return Err(format!("scale: {scale} is not between 0.1 and 8"));
            }
            let mut timings = serde_json::Map::new();
            let dataset = match parts.get(1) {
                Some(bytes) => {
                    let start = Instant::now();
                    let dataset = Dataset::parse(bytes).map_err(text)?;
                    timings.insert("dataset".into(), preview::milliseconds(start).into());
                    Some(dataset)
                }
                None => None,
            };
            let options = preview::Options {
                scale,
                format_html: !raw_html,
                mark_picture_fields,
            };
            let preview = preview::pages(parts[0], dataset.as_ref(), &options).map_err(text)?;
            for (name, ms) in &preview.timings_ms {
                timings.insert((*name).into(), (*ms).into());
            }
            let pages: Vec<_> = preview
                .pages
                .iter()
                .map(|p| json!({"width": p.width, "height": p.height}))
                .collect();
            let fonts: Vec<_> = preview
                .substituted_fonts
                .iter()
                .map(|(requested, used)| json!({"requested": requested, "used": used}))
                .collect();
            let result = json!({"scale": scale, "pages": pages, "substituted_fonts": fonts, "embedded_fonts": preview.embedded_fonts, "font_problems": preview.font_problems, "picture_fields": preview.picture_fields, "binding": preview.binding, "timings_ms": timings});
            Ok((result, preview.pages.into_iter().map(|p| p.png).collect()))
        }
        Request::Inspect {} => {
            expect(1..=1, "a layout")?;
            let inventory = Inventory::of(parts[0]).map_err(text)?;
            Ok((value(serde_json::to_value(inventory))?, Vec::new()))
        }
        Request::Dataset {} => {
            expect(1..=1, "a dataset")?;
            let dataset = Dataset::parse(parts[0]).map_err(text)?;
            let result = json!({"report": dataset.report, "namespace": dataset.namespace, "structure": dataset.describe()});
            Ok((result, Vec::new()))
        }
        Request::Fill { raw_html } => {
            expect(2..=2, "a layout and a dataset")?;
            let dataset = Dataset::parse(parts[1]).map_err(text)?;
            let options = bind::Options {
                format_html: !raw_html,
            };
            let filled = bind::fill_with(parts[0], &dataset, &options).map_err(text)?;
            Ok((
                value(serde_json::to_value(filled.report))?,
                vec![filled.docx],
            ))
        }
        Request::Edit {
            paragraph,
            font_size,
        } => {
            expect(1..=1, "a layout")?;
            let edited =
                edit::set_paragraph_font_size(parts[0], &paragraph, font_size).map_err(text)?;
            let comparison = Comparison::of(
                &Inventory::of(parts[0]).map_err(text)?,
                &Inventory::of(&edited.docx).map_err(text)?,
            );
            let bytes = ByteDiff::of(parts[0], &edited.docx).map_err(text)?;
            let result = json!({"edit": edited.report, "comparison": comparison, "bytes": bytes});
            Ok((result, vec![edited.docx]))
        }
        Request::Importable {} => {
            expect(1..=1, "a layout")?;
            let result = importable::remove_external_templates(parts[0]).map_err(text)?;
            Ok((json!({"removed": result.removed}), vec![result.docx]))
        }
        Request::Neutral {} => {
            expect(1..=1, "a layout")?;
            let problems = edit::null_edit_problems(parts[0]).map_err(text)?;
            Ok((json!({"problems": problems}), Vec::new()))
        }
        Request::Compare { bytes } => {
            expect(2..=2, "a layout before and a layout after")?;
            let result = if bytes {
                serde_json::to_value(ByteDiff::of(parts[0], parts[1]).map_err(text)?)
            } else {
                serde_json::to_value(Comparison::of(
                    &Inventory::of(parts[0]).map_err(text)?,
                    &Inventory::of(parts[1]).map_err(text)?,
                ))
            };
            Ok((value(result)?, Vec::new()))
        }
    }
}

/// Puts `parts` into one frame.
pub fn encode(parts: &[&[u8]]) -> Vec<u8> {
    let size = 4 + 4 * parts.len() + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut frame = Vec::with_capacity(size);
    let mut number = |n: usize| {
        let n = u32::try_from(n).expect("a part of a frame is smaller than 4 GiB");
        frame.extend_from_slice(&n.to_le_bytes());
    };
    number(parts.len());
    parts.iter().for_each(|p| number(p.len()));
    parts.iter().for_each(|p| frame.extend_from_slice(p));
    frame
}

/// The parts of a frame. A frame whose lengths do not add up to its size is an error.
pub fn decode(frame: &[u8]) -> Result<Vec<&[u8]>, String> {
    let bad = || "the frame is damaged: its lengths do not match its size".to_string();
    let number = |at: usize| {
        let bytes = frame.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
    };
    let count = number(0).ok_or_else(bad)?;
    let mut start = count
        .checked_mul(4)
        .and_then(|n| n.checked_add(4))
        .filter(|n| *n <= frame.len())
        .ok_or_else(bad)?;
    let mut parts = Vec::with_capacity(count);
    for index in 0..count {
        let length = number(4 + 4 * index).ok_or_else(bad)?;
        let end = start.checked_add(length).ok_or_else(bad)?;
        parts.push(frame.get(start..end).ok_or_else(bad)?);
        start = end;
    }
    if start == frame.len() {
        Ok(parts)
    } else {
        Err(bad())
    }
}

/// What the WebAssembly module exports. The host owns nothing in the module's memory except
/// what `rdrs_alloc` and `rdrs_call` hand it, and gives each back exactly once.
#[cfg(target_arch = "wasm32")]
mod exports {
    /// Memory for `length` bytes, for the host to write a request into.
    #[unsafe(no_mangle)]
    pub extern "C" fn rdrs_alloc(length: usize) -> *mut u8 {
        Box::into_raw(vec![0u8; length].into_boxed_slice()).cast()
    }

    /// Gives back memory from `rdrs_alloc` or an answer from `rdrs_call`.
    ///
    /// # Safety
    /// `pointer` and `length` are those of one such block, not freed before.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rdrs_free(pointer: *mut u8, length: usize) {
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(pointer, length)) });
    }

    /// Carries out the request frame at `pointer` and frees it. Returns where the answer frame
    /// is: its address in the high 32 bits, its length in the low 32. The host frees it with
    /// `rdrs_free`.
    ///
    /// # Safety
    /// `pointer` and `length` are those of a block from `rdrs_alloc`, not freed before.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn rdrs_call(pointer: *mut u8, length: usize) -> u64 {
        let request = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(pointer, length)) };
        let answer = super::call(&request).into_boxed_slice();
        drop(request);
        let length = answer.len() as u64;
        let pointer = Box::into_raw(answer).cast::<u8>() as usize as u64;
        pointer << 32 | length
    }
}
