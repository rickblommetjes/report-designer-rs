# Spike 2: preview engine

Status: complete, 2026-12-21.

## Question

Can WordCraft's layout and rendering be used as libraries, without its application, to draw a
Business Central Word layout as page images? And how close is the result to what Word shows?

This is the precondition for showing a layout in a VS Code extension. The extension is not part
of this spike.

## Answer

**Yes.** Four WordCraft crates, used as plain git dependencies, turn a layout into PNG pages in
about 30 lines of our code. With the layout's fonts available, the first page of the invoice
layout matches Word's rendering to within 1 pt everywhere, with the same line breaks.

- All 384 layouts in microsoft/BCApps render without an error.
- The library compiles for WebAssembly. It was not run there.
- Pagination differs from Word in one place on the invoice: a block Word moves to page 2 stays
  on page 1.
- Fonts decide the result. Without Calibri, text wraps differently and the page is no longer a
  faithful picture of the layout.

## What was investigated

Same revisions as [Spike 1](spike-01-wordcraft.md#what-was-investigated): WordCraft `8edd3f0`,
craft-libs `823197f`, BCApps `e80f385`.

## How WordCraft renders

`wordcraft-cli render` goes through `wordcraft-engine`: a `Session` runs the command
`file.exportPng`. Behind it are two library calls, and the engine is not needed for them:

```
wordcraft_docx::read(bytes)                       -> Document
wordcraft_layout::layout(&doc, &mut cache, &opts) -> DocLayout { pages }
wordcraft_render::render_page(&doc, &page, scale, &opts) -> Rendered (RGBA) -> to_png()
```

`engine::render_page` in this repository is those three calls. Two details matter:

- `LayoutOptions.view` must be `ViewMode::Print`.
- `RenderOptions::default()` dims headers and footers, as the editor does while the body is
  being edited. A page image needs `display.dim_header = false`.

Added dependencies: `wordcraft-layout`, `wordcraft-render`, `wordcraft-fonts`. The tree grows
from 76 to 174 crates. None is a UI crate, and `wordcraft-engine` and the PDF crate are not
among them. A clean debug build takes about five minutes.

## Fonts

WordCraft's font database holds three sources: fonts compiled into `wordcraft-fonts` (Source
Sans 3, Source Serif 4, Inter, JetBrains Mono), fonts installed on the system, and fonts added
at run time.

The layouts ask for Calibri and Segoe UI. On the Linux machine used here neither is installed,
and WordCraft substitutes DejaVu Sans, which is wider. Labels wrap that fit on one line in
Word.

`FontDb::global()` offers two ways to add fonts:

| Call | Takes | Note |
|---|---|---|
| `load_user_fonts(dir)` | A directory | Reads every font file in it under its own family name. Used by `rdrs render --fonts`. Not available without a file system |
| `add_document_fonts(files)` | Bytes and a name per file | The name replaces the family name of a face that does not already answer to it. Passing a file name such as `calibrib` turns Calibri Bold into a family of its own, and bold text is then drawn with a thickened regular face. The caller must pass the real family name |

The second is the one a WebAssembly build has to use, since it has no system fonts.

Calibri and Segoe UI are Microsoft's fonts and are not in this repository. The comparison below
used the copies installed with Windows on the same machine.

## Experiments

### Test A: render a layout page

| | |
|---|---|
| Input | `tests/fixtures/bcapps/StandardSalesInvoice.docx` |
| Operation | `rdrs render`, page 1, 2 pixels per point |
| Expected | A PNG of an A4 page showing the layout |
| Actual | 1191 × 1684 pixels. Title, address blocks, the line table, totals, footer and the picture placeholder are drawn. Two renders give identical bytes |
| Status | **Pass** |
| Evidence | `a_layout_page_renders_to_a_png_of_the_paper_size`, `a_page_that_does_not_exist_is_an_error` in `tests/spike_02.rs` |

Content controls show their placeholder text, which in a Business Central layout is the field
name. That is the design-time view a layout designer needs. It is not a preview with data.

### Test B: compare with Word

| | |
|---|---|
| Input | The invoice layout with the external template reference removed (`out/spike2/1306-A-original.docx`) |
| Operation | Reference: Word on the same machine exported the layout to PDF; MuPDF rasterized it at 2 pixels per point. Candidate: `rdrs render --fonts` with Calibri and Segoe UI. Both pages compared pixel by pixel after thresholding to ink and no ink |
| Expected | The same page |
| Actual | Page 1 agrees. Page 2 does not |
| Status | **Pass for layout within a page. Fail for pagination** |
| Evidence | Done by hand. The reference PDF and the images are in the ignored `out/` folder and under `/tmp`; they are not in the repository |

| | Page 1 | Page 2 |
|---|---|---|
| Word's ink within 1 pt of WordCraft's ink | 100.0% | 30.9% |
| WordCraft's ink within 1 pt of Word's ink | 91.4% | 60.2% |
| Ink at exactly the same pixel | 74.8% | 24.1% |

- **Page 1:** every line of text is where Word puts it, with the same line breaks. The 8.6% of
  WordCraft's ink that Word does not have is one block: `RemainingAmountText` and the VAT
  clause table.
- **That block is the pagination difference.** Word moves it to page 2. WordCraft keeps it on
  page 1, so its page 2 holds less and sits higher. Both produce two pages. The cause was not
  looked for.
- **Picture placeholder:** Word draws an empty frame, WordCraft a grey box.
- **Without the added fonts**, WordCraft still produces two pages, with many more wrapped
  labels. That render was not measured against Word.

### Test C: all 384 layouts

| | |
|---|---|
| Input | Every `.docx` in microsoft/BCApps |
| Operation | `rdrs render`, page 1, with the added fonts |
| Expected | No failure |
| Actual | 384 rendered, none failed. 334 layouts have one page, 47 two, 1 three, 2 four. Four images are blank; those layouts are empty |
| Status | **Pass** |
| Evidence | Run once, outside the test suite |

This shows that nothing crashes. Nobody looked at 384 images, and only the invoice was compared
with Word.

### Test D: WebAssembly

| | |
|---|---|
| Operation | `cargo build --lib --target wasm32-unknown-unknown` |
| Actual | Builds, with layout and rendering included |
| Status | **Builds. Not run** |

Open for a browser or VS Code web view:

- No system fonts. Fonts must be shipped or supplied as bytes, under their real family names.
- The size of the compiled module was not measured.
- `wordcraft-render` has a thread setting. How it behaves in a single-threaded module was not
  tested.

### Speed

One page of the invoice layout, from process start to the PNG on disk, including reading 12
font files, layout of both pages and PNG encoding:

| Build | Time | Peak memory |
|---|---|---|
| Release | 0.10 s | 74 MB |
| Debug | 1.5 s | not measured |

Three runs each, on the development machine. The release binary is 42 MB, not stripped. A
long-running process would not repeat font loading and could reuse the layout between pages;
neither was measured.

## Limits

- **One layout compared with Word**, on one machine, with one version of Word.
- **Design view only.** Showing a layout filled with report data needs the data and a merge
  step. Neither exists here.
- **No PDF.** `wordcraft-pdf` needs WordCraft's patched Krilla; not attempted.
- **No hit testing or editing.** `DocLayout` has a hit-test API, which a visual editor would
  need. Not tried.
- **Proprietary fonts.** A faithful preview needs Calibri and Segoe UI, which we cannot ship.
  Metric-compatible substitutes such as Carlito were not tried.

## Licensing

- The 98 added crates are under MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, Zlib, Unicode-3.0,
  IJG or combinations of them. All are compatible with Apache-2.0.
- **`wordcraft-fonts` compiles fonts into the binary**: Source Sans 3, Source Serif 4, Inter and
  JetBrains Mono, under the SIL Open Font License 1.1. A distributed binary must carry their
  license texts and copyright notices. `NOTICE` records this.
- Still no third-party source code in this repository.

## Recommendation

**GO for a read-only layout viewer built on these crates.**

The engine draws real Business Central layouts faithfully within a page, in a tenth of a
second, with nothing of ours between the DOCX and the pixels. The extension can be thin.

Conditions that the next spike has to deal with:

1. **Fonts.** Decide where they come from: the user's machine, a metric-compatible substitute,
   or a clear warning when the layout's fonts are missing.
2. **Pagination is approximate.** The viewer must not present page breaks as what Word or
   Business Central will produce.
3. **Native or WebAssembly.** A native helper process can use system fonts and threads today.
   A WebAssembly module is self-contained but has the open points above.

This does not change the Spike 1 conclusion about saving. A viewer does not save.

## Next experiment

**Spike 3: a read-only VS Code custom editor for `.docx` layouts.**

Opening a layout shows its pages, drawn by this crate. First decision inside the spike: run the
crate as a native process beside the extension, or as WebAssembly inside it. Start native,
because fonts and threads already work there, and measure what WebAssembly would cost.

Not started.
