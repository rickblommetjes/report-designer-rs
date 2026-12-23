# ReportDesignerRS

An experiment: can a Rust engine edit Microsoft Dynamics 365 Business Central Word report
layouts without breaking them?

**This is not a report designer, and it is not production-ready.** It is a research harness:
one command-line tool, the same library as a WebAssembly module, and an experimental
read-only preview for VS Code. It has no editor and
no Business Central integration.

## Status

Spikes 1 to 4 and 6 are complete; Spike 5 is in progress.

| Spike | Question | Result |
|---|---|---|
| [1](docs/spike-01-wordcraft.md) | Can WordCraft load, change and save a Business Central layout without breaking it? | Conditional go |
| [2](docs/spike-02-preview.md) | Can WordCraft's layout and rendering draw a layout as page images, used as libraries? | Go for a read-only viewer |
| [3](docs/spike-03-viewer.md) | Can a thin VS Code extension show a layout and follow changes to the file? | Yes: a layout opens as pages in VS Code under WSL |
| [4](docs/spike-04-data-preview.md) | Can a layout be filled with a captured report dataset and previewed faithfully? | Go for a development preview: one real invoice matches Business Central's PDF word for word and within 0.5 pt |
| [5](docs/spike-05-direct-edit.md) | Can a layout be changed on its own XML, touching nothing else? | In progress: the edit adds 38 bytes and changes no other; Business Central validation not yet run |
| [6](docs/spike-06-webassembly.md) | Can the library run as one WebAssembly module, loaded by the extension, with the same results? | Yes: an edit is byte-identical to native; 372 of 385 layouts draw pixel-identically and 13 differ in one pixel; about four times slower. Seen working in VS Code under WSL and on Windows |

### Spike 1

Spike 1 is complete. It asked whether the open-source
[WordCraft](https://github.com/storytold/wordcraft) engine can load, change and save a genuine
Business Central Word layout while preserving the custom XML parts and field bindings
Business Central depends on.

Result: **conditional go**. On 381 of 384 real layouts WordCraft keeps every binding, content
control and custom XML part. On none is the save lossless, and on 2 it silently drops a
repeating section. Business Central rendered one posted invoice from a saved layout identically
to the original; wider rendering is untested.

The full findings, with evidence for each claim, are in
[docs/spike-01-wordcraft.md](docs/spike-01-wordcraft.md).

### Spike 2

WordCraft's layout and rendering crates work as libraries and draw a layout as PNG pages. With
the layout's fonts available, page 1 of the invoice layout matches Word's own rendering to
within 1 pt, with the same line breaks. All 384 layouts render. Pagination differs from Word in
one place, and without the layout's fonts the picture is not faithful.

Findings: [docs/spike-02-preview.md](docs/spike-02-preview.md).

## Spike 1 objectives

1. Inspect how WordCraft is built and whether its parts can be used as libraries.
2. Identify the structures in a Word layout that Business Central needs.
3. Inventory those structures in a real layout.
4. Save a layout unchanged through WordCraft and measure what survives.
5. Apply one controlled formatting change and verify nothing else moved.
6. Record licensing, and recommend go, conditional go or no-go.

## Technology

| Choice | Reason |
|---|---|
| Rust, edition 2024, minimum version 1.95 | WordCraft's requirement |
| `wordcraft-docx`, `wordcraft-doc`, `wordcraft-layout`, `wordcraft-render` and `wordcraft-fonts` as git dependencies, pinned to one revision | The engine under evaluation, used without forking or copying ([ADR 0001](docs/decisions/0001-wordcraft-as-pinned-git-dependency.md)) |
| `zip`, `quick-xml`, `sha2` | An inventory and comparison that read the package directly and do not depend on WordCraft ([ADR 0002](docs/decisions/0002-independent-oracle.md)) |
| `serde`, `serde_json` | Machine-readable output |
| One crate, one binary; the library also built as a WebAssembly module for WASI | Nothing here needs more. The module needs no generated glue and gets no file access ([ADR 0004](docs/decisions/0004-webassembly-module-for-wasi.md)) |

No toolchain is pinned: `rust-version` in `Cargo.toml` states the minimum, and `Cargo.lock`
fixes every dependency. Formatting is rustfmt's default.

## Repository structure

```
src/
  main.rs        rdrs command line
  lib.rs         crate root, error type
  engine.rs      the only code that calls WordCraft
  fonts.rs       the fonts a layout carries inside itself
  design.rs      shows picture fields as boxes, on a copy, for the design view
  abi.rs         the library as one function from bytes to bytes; the module's exports
  preview.rs     fill a layout, then draw its pages
  package.rs     DOCX as a ZIP package: parts, content types, relationships
  xml.rs         small namespace-aware XML tree
  inventory.rs   what a layout contains: custom XML, content controls, bindings
  compare.rs     what differs between two layouts
  dataset.rs     a captured report dataset
  markup.rs      XML tree that writes back what it read
  bind.rs        fills a copy of a layout with a dataset
  edit.rs        targeted edits on a layout's own XML
  importable.rs  removes what Business Central's import refuses, on request
  bytediff.rs    where two packages differ, byte for byte
tests/
  spike_01.rs    Spike 1: Tests A, B and C against real layouts
  spike_02.rs    Spike 2: rendering a layout page
  spike_04.rs    Spike 4: filling a layout with a dataset
  spike_05.rs    Spike 5: editing a layout on its own XML
  spike_06.rs    Spike 6: the byte interface the WebAssembly module exports
  spike_06_fonts.rs  Spike 6: a layout drawn with its embedded fonts
  fixtures/      public Business Central layouts, and one sanitized dataset
docs/
  architecture.md
  spike-01-wordcraft.md
  spike-02-preview.md
  spike-03-viewer.md
  spike-04-data-preview.md
  spike-05-direct-edit.md
  spike-06-webassembly.md
  decisions/     architectural decision records
extension/       VS Code extension: read-only layout preview (see extension/README.md)
AGENTS.md        development principles
```

## Build

Requires Rust 1.95 or later and network access on the first build, which fetches WordCraft
and its libraries from GitHub.

```sh
cargo build

# The WebAssembly module the extension loads
rustup target add wasm32-wasip1
cargo build --lib --release --target wasm32-wasip1
```

## Use

```sh
# Inventory of parts, custom XML, relationships and content controls, as JSON
cargo run -- inspect tests/fixtures/bcapps/StandardSalesInvoice.docx
cargo run -- inspect tests/fixtures/bcapps/StandardSalesInvoice.docx --summary

# Save unchanged through WordCraft, then compare with the original
mkdir -p out
cargo run -- roundtrip tests/fixtures/bcapps/StandardSalesInvoice.docx out/invoice.rt.docx

# Change the font size of one paragraph through WordCraft, then compare
cargo run -- modify tests/fixtures/bcapps/StandardSalesInvoice.docx out/invoice.mod.docx \
    --paragraph CustomerAddress1 --font-size 14

# The same change on the layout's own XML, with a structural and a byte-level report
cargo run -- edit tests/fixtures/bcapps/StandardSalesInvoice.docx out/invoice.edit.docx \
    --paragraph CustomerAddress1 --font-size 14

# Remove what Business Central's layout import refuses, and say what was removed
cargo run -- importable out/invoice.edit.docx out/invoice.importable.docx

# Check that a package survives being read and written with no edit
cargo run -- neutral tests/fixtures/bcapps/StandardSalesInvoice.docx

# Draw a page of the layout as an image
cargo run -- render tests/fixtures/bcapps/StandardSalesInvoice.docx out/invoice.png
cargo run -- render tests/fixtures/bcapps/StandardSalesInvoice.docx out/invoice-p2.png \
    --page 2 --scale 3 --fonts /path/to/fonts

# Draw every page into a directory and describe them as JSON
cargo run -- pages tests/fixtures/bcapps/StandardSalesInvoice.docx out/pages

# The same, with every picture field shown as a crossed box
cargo run -- pages tests/fixtures/bcapps/StandardSalesInvoice.docx out/pages --mark-pictures

# Fill the layout with a dataset: describe the dataset, write a filled copy, or draw it
cargo run -- dataset dataset.xml
cargo run -- fill tests/fixtures/bcapps/StandardSalesInvoice.docx dataset.xml out/filled.docx
cargo run -- pages tests/fixtures/bcapps/StandardSalesInvoice.docx out/pages --data dataset.xml

# Compare any two layouts
cargo run -- compare before.docx after.docx --json
```

`roundtrip`, `modify` and `compare` exit with 0 when the structures a report depends on are
preserved, 1 when they are not, and 2 on a usage or input error. The input file is never
written; an existing output is replaced only with `--force`.

## Test

```sh
cargo test
cargo clippy --all-targets
cargo fmt --check
(cd extension && npm install && npm run wasm && npm test)
```

The integration tests run the experiments of the spike against the layouts in
`tests/fixtures/`. Where WordCraft loses something, a test asserts the loss, so the written
findings stay true to the pinned revision.

## Known limitations

- **One Business Central rendering test**, run by hand: one invoice, one line, one page. It is
  not automated and its PDFs are not in the repository.
- **An external template reference makes Business Central reject a layout on import.** The
  harness reports it; `rdrs importable` removes it on request.
- **The save is not lossless.** See the findings for what WordCraft drops.
- **The rendered page depends on the fonts available.** The layouts use Calibri and Segoe UI.
  Without them WordCraft substitutes another font and text wraps differently. `--fonts` adds a
  directory of font files.
- **The WebAssembly module has no installed fonts.** The extension hands it the font files
  whose names start like a font Office documents ask for. A font installed under another name
  is replaced, and the preview says so. Fonts embedded in the layout are used.
- **A barcode printed with a barcode font is shown as its encoded text** unless that font is
  installed or embedded. Business Central online has those fonts; this repository does not.
- **The extension was seen working in VS Code under WSL and on Windows, by eye.** Its pages
  were compared byte for byte between the two only under Node, outside VS Code. macOS has not
  been tried at all.
- **Page breaks are WordCraft's** and can differ from Word's and Business Central's.
- **Filling with data was compared with Business Central once**: report 1306, one invoice with
  five lines on one page. Multi-page output, other reports and nested repeating sections are
  untested or known to fail.
- **One kind of change.** `edit` and `modify` set the font size of a whole body paragraph.
  `modify` goes through WordCraft and is kept for comparison; `edit` is the exact one.
- **The checks are structural.** They compare XML, not rendered pages. A formatting change that
  keeps the same elements and attribute values in another place would pass.
- **The binding check evaluates a subset of XPath**: absolute child steps with an optional
  position, which is what the layouts use.
- **WordCraft is pinned to one revision** and has no release. A newer revision may behave
  differently.
- **Three layout fixtures and one dataset.** The corpus runs in the findings were done once, outside the test suite.

## Non-goals

Not part of this project today, and not to be added without a decision to do so:

- a visual report editor, or any user interface beyond the read-only preview
- AI or agent integration
- RDLC support
- an AL parser
- Azure or other cloud services
- a general-purpose report model or DOCX editing library
- a plugin architecture

## License

Apache License 2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).

The test fixtures are Microsoft's, under the MIT License; see
[tests/fixtures/README.md](tests/fixtures/README.md). WordCraft is MIT OR Apache-2.0 and is
used as a dependency; none of its source is copied here.
