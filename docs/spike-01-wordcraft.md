# Spike 1: WordCraft and Business Central Word layouts

Status: complete, 2026-12-21. Test D (rendering in Business Central) was executed once, on one
invoice with one line.

## Question

Can we load, modify and save a genuine Business Central Word layout using Rust while preserving
its Business Central-specific XML structures and field bindings?

## Answer

**CONDITIONAL GO.** WordCraft is worth further investigation as the document engine, but not as
it stands for saving layouts.

- On 381 of 384 genuine layouts, WordCraft's load-and-save keeps everything Business Central
  binds to: custom XML parts byte for byte, every content control with its id, alias, tag and
  nesting, every data binding, every repeating section, all visible text.
- On no layout is the save lossless. WordCraft rebuilds the document from its own model and
  drops formatting it does not model, including right-aligned table rows and table cell spacing.
- On 2 layouts it silently drops a repeating section with its fields. On 1 it drops the
  glossary document.
- A controlled font-size change does exactly what was asked and nothing else.
- Business Central rendered one posted invoice from the saved layout. The PDF is identical,
  pixel for pixel, to the PDF from the original layout. That is one document with one line on
  one page.
- Business Central refused all three layouts at first, the original included, because of a
  template reference Microsoft's file carries.

The conditions are in [Recommendation](#recommendation).

## What was investigated

| Subject | Revision |
|---|---|
| [storytold/wordcraft](https://github.com/storytold/wordcraft) | `8edd3f0ab674fb7fdb51c5b3a73d3677ceaaa3cb` (2026-12-20, workspace version 0.21.0) |
| [storytold/craft-libs](https://github.com/storytold/craft-libs), which WordCraft pins | `823197fcff9ec689f6e09abca9d6976f64f06f84` (2026-12-11) |
| [microsoft/BCApps](https://github.com/microsoft/BCApps), source of the layouts | `e80f38597c8a66c16365d8d0070b836727089cee` |
| Toolchain | rustc 1.99.1, Linux x86-64 |

## WordCraft architecture

Read from the source at the revision above. Line counts are Rust lines including tests.

| Concern | Where | Notes |
|---|---|---|
| DOCX import and export | `wordcraft-docx` (2.5k lines) over `craft-docx` (50k) in craft-libs | `wordcraft-docx` is an adapter. Parsing and writing are in `craft-docx`, with `craft-opc`, `craft-zip`, `craft-xml`, `craft-drawingml`, `craft-math`, `craft-offcrypto` |
| Document model | `craft-wordmodel` (23k) and `wordcraft-doc` (34k) | Stories of paragraphs and tables; a paragraph is text plus formatting runs. Content controls are modeled, with their binding attributes |
| Editing commands | `wordcraft-engine` (144k) | A `Session` with undo and a registry of `CommandSpec { id, params, run: fn(&mut Session, &Value) }`. The README counts 422 commands. Drivable from `wordcraft-cli` and an MCP server |
| Layout and pagination | `wordcraft-layout` (69k), `wordcraft-fonts` | Line breaking, pagination, tables, notes; shaping with `harfrust` and `skrifa` |
| Rendering and PDF | `wordcraft-render` (`vello_cpu`), `wordcraft-pdf` over `craft-pdf` | PDF depends on a patched Krilla. The patches are in WordCraft's `[patch.crates-io]`, which Cargo does not apply to dependents |
| WebAssembly | `apps/wordcraft-web` | The full application builds for the browser. The core crates carry `cfg(target_arch = "wasm32")` branches |
| User interface | `wordcraft-ui-egui` (120k) | Separate crate. The engine and everything below it do not depend on egui |

### Can it be used as a library?

Yes, for the part this spike needs. `wordcraft-docx` and `wordcraft-doc` build as ordinary git
dependencies:

- 76 crates in the dependency tree, none of them UI, layout, fonts or PDF.
- First build in 92 seconds.
- `cargo build --lib --target wasm32-unknown-unknown` succeeds.

What that does not show:

- **No crates.io release.** The dependency is a git revision of an application workspace. The
  API has no stability promise, and WordCraft had 7,589 commits at this revision.
- **Layout, rendering and PDF were not built or run.** They pull in fonts, language data and the
  Krilla patches. Their use as libraries is untested.
- **The editing command layer was not used.** The modification here edits the document model
  directly. `wordcraft-engine` depends on layout, rendering, PDF, fonts and proofing.

### Implemented versus described

- Content controls and custom XML store preservation are implemented and tested in WordCraft
  (`crates/docx/tests/it/content_controls.rs`, `custom_xml.rs`, `nested_block_controls.rs`),
  with synthetic documents.
- WordCraft's own `docs/file-format-parity.md` says of the custom XML work that "native Word
  rendering/binding behavior remains untested", and that the store is kept "without evaluating
  XPath or synchronizing control edits into XML".
- Preserving markup WordCraft cannot model is a stated goal ("Preserve what we can't render"),
  met for charts, SmartArt and OLE objects. It is not met for the table and picture properties
  listed under [Test B](#test-b-unmodified-round-trip).

## Business Central Word layouts

Observed in the 384 layouts, and consistent with Microsoft's documentation of
[Word layout reports](https://learn.microsoft.com/en-us/dynamics365/business-central/dev-itpro/developer/devenv-howto-report-layout).

| Structure | Where | What it holds |
|---|---|---|
| Dataset part | `customXml/item1.xml`; `customXML/item.xml` in layouts generated by the AL compiler | Root `NavWordReportXmlPart` in the namespace `urn:microsoft-dynamics-nav/reports/<report name>/<report id>/`. One element per data item and column, with the field name as sample text. UTF-8 with a byte order mark, or UTF-16 |
| Item properties | `customXml/itemProps1.xml`, through a `customXmlProps` relationship | `ds:itemID`, the GUID bindings name in `w:storeItemID`. Absent in compiler-generated layouts |
| Store relationship | `word/_rels/document.xml.rels` | A `customXml` relationship from the main document to the dataset part |
| Field | `w:sdt` with `w:dataBinding` | `w:xpath` such as `/ns0:NavWordReportXmlPart[1]/ns0:Header[1]/ns0:CustomerAddress1[1]`, `w:prefixMappings` declaring `ns0`, and `w:storeItemID` |
| Repeater | `w:sdt` with `w15:dataBinding` and `w15:repeatingSection`, wrapping an `w:sdt` with `w15:repeatingSectionItem` | Usually wraps table rows. The XPath selects the repeating element without an index |
| Naming | `w:alias` and `w:tag` | Older layouts: alias `#Nav: /Header/Line`, tag `#Nav: Standard_Sales_Invoice/1306`. Layouts made with the Word add-in: tag `#BC:InsertDataItem,…` or `#BC:InsertRepeater,…` |
| Headers and footers | `word/headerN.xml`, referenced from `w:sectPr` | Hold bound controls and pictures like the body does |
| Pictures | `word/media/imageN.bin`, content type `image/unknown` | Placeholders of 10 to 13 bytes inside picture content controls |

### What must survive a save

Assumed necessary for Business Central to fill the layout, from the structure above:

1. The dataset part, its namespace and its relationship from the main document.
2. Each control's binding: element (`w` or `w15`), XPath, prefix mappings, store id.
3. The kind, nesting and level (block, row, cell, inline) of each control, most of all the
   repeating sections and their items.
4. Relationships that the markup refers to.

This list is an inference. Business Central's renderer is closed, and Microsoft does not
document which of these it reads. It may ignore `w:storeItemID`; it may depend on something not
listed, such as the order of elements in `w:sdtPr` or the name and content type of picture
parts. Only Test D can settle that.

## Harness

`rdrs` has four commands: `inspect`, `roundtrip`, `modify` and `compare`. See the
[README](../README.md) for usage and [architecture.md](architecture.md) for the design.

The inventory and comparison are written against the OOXML package directly and never call
WordCraft, so WordCraft does not grade its own output. The comparison runs eleven checks:

| Check | Class | Passes when |
|---|---|---|
| `package-parts` | critical | No part is gone. A part renamed with identical bytes counts as kept |
| `custom-xml-parts` | critical | Each custom XML part and its properties are byte-identical and referenced from the same parts |
| `relationships` | critical | Every original relationship is present, and every id the markup uses resolves |
| `content-control-identity` | critical | Each control keeps id, alias, tag, kind, level and nesting |
| `dataset-bindings` | critical | Each binding keeps element, XPath, prefix mappings and store, and its XPath still selects an element of the dataset part |
| `repeating-sections` | critical | Repeating sections and items keep their place and binding |
| `visible-text` | critical | The text of every story and control is unchanged |
| `unreferenced-stories` | fidelity | No header or footer that no section uses was dropped |
| `content-control-properties` | fidelity | `w:sdtPr` of each control is equivalent markup |
| `markup-elements` | fidelity | No element occurs less often in any story. `w:proofErr` and `w:lastRenderedPageBreak` are reported but exempt |
| `markup-properties` | fidelity | Every childless element occurs as often with the same attributes |

Headers and footers are matched by their role (which section uses them, and as what), because
WordCraft renumbers `headerN.xml` and `footerN.xml`.

## Experiments

Primary fixture: `tests/fixtures/bcapps/StandardSalesInvoice.docx`, report 1306, unmodified from
microsoft/BCApps. Tests A to C are `tests/spike_01.rs` and run with `cargo test`.

### Test A: structural inspection

| | |
|---|---|
| Input | `StandardSalesInvoice.docx` |
| Operation | `rdrs inspect` |
| Expected | A machine-readable inventory naming the dataset part, its relationships, and every content control with its binding |
| Actual | 34 parts, 27 relationships, 2 custom XML parts. `customXml/item1.xml` is the dataset of report 1306 `Standard_Sales_Invoice`, store `{AF7A6226-6056-400F-ADDA-E1ADA7C08250}`. 108 content controls, 80 of them in the body; 102 bound; 6 repeating sections with 6 items. Every XPath selects an element of the dataset part. One error: `external-template`, the reference Business Central rejects on import (see Test D) |
| Status | **Pass** |
| Evidence | `a_inventory_lists_the_business_central_structures` |

### Test B: unmodified round trip

| | |
|---|---|
| Input | `StandardSalesInvoice.docx` |
| Operation | `rdrs roundtrip`: `wordcraft_docx::read`, then `wordcraft_docx::write` |
| Expected | Structural and semantic preservation |
| Actual | All seven critical checks pass. Three fidelity checks fail |
| Status | **Pass for report structures. Fail for lossless preservation** |
| Evidence | `b_round_trip_keeps_report_structures_but_is_not_lossless` |

Preserved:

- Both custom XML parts and both properties parts, byte for byte.
- All 27 relationships. Ids are renumbered, and every reference in the markup follows.
- All 108 controls: id, alias, tag, kind, level, nesting, text.
- All 102 bindings, `w:dataBinding` and `w15:dataBinding` alike.
- 12 parts unchanged, including the glossary document and its styles.

Lost or changed, in the invoice:

| What | Where | Effect |
|---|---|---|
| `w:jc w:val="right"` on 11 table rows (`w:trPr`) | body | Right-aligned rows lose their alignment |
| `w:tblCellSpacing` | footer | Cell spacing of two tables is gone |
| `a:ln`, `a:noFill`, `a:graphicFrameLocks`, `a14:shadowObscured`, picture names | body, first-page header | Picture outline settings and aspect lock |
| `word/media/image1.bin` becomes `image1.bin.bin` | package | A suffix is added on every save: a second save gives `image1.bin.bin.bin`. The content type of `.bin` changes from `image/unknown` to `application/octet-stream` |
| `w16sdtdh:storeItemChecksum` on four bindings | body | Word's checksum of the bound data |
| Order of `w15:repeatingSection` and `w15:dataBinding` in `w:sdtPr` | six repeating sections | Same elements, other order |
| `w:pgSz w:code="9"` | body | Paper size code; the dimensions are kept |
| `w:proofErr` (46) | body, headers | Spelling markers. Editor state |

Changed without loss of meaning: borders `none` become `nil`, `w:trHeight` gains its default
`w:hRule="atLeast"`, `w:cols` gains `w:num="1"`, `w:noProof` is repeated on more runs.

Saving is deterministic: two saves of the same input are byte-identical. A second save of the
output loses no further element, but renames the pictures again.

#### The same test on 384 layouts

Every `.docx` in microsoft/BCApps at the revision above, 384 files, of which 285 carry a
Business Central dataset part. Together: 12,322 content controls, 11,642 bindings, 564 repeating
sections. This run is not part of `cargo test`; the layouts are not in this repository.

| Result | Layouts |
|---|---|
| Read and written without error | 384 |
| All critical checks pass | 381 |
| Lossless | 0 |

The three failures:

- `SubcontractorDispatchList.docx` and `SubcontractorDispatchListBody.docx` (report 99000789):
  repeating sections are nested five deep, row inside row. The innermost section,
  `Repeater: Prod_Order_Component`, is gone after the save with its item and four bound fields.
  No error or warning is raised. The second file is a fixture, and
  `b_round_trip_loses_the_innermost_of_five_nested_repeating_sections` asserts the loss. The
  cause was not isolated; `craft-wordmodel` and `craft-docx` have several nesting limits.
- `ExternalModern.docx`: the glossary document and its four parts are dropped. Content controls
  refer to placeholder text held there.

Fidelity losses across the corpus, by number of layouts affected: picture outline and locks
(232), `w:proofErr` (216), `w:rFonts` (59), `w:tblCellSpacing` (57), `w:cnfStyle` (42),
`w:jc` (33), `w:trPr` (30), `w:shd` (13). Runs are merged in 82 layouts without changing the
text. Whether the `w:rFonts` and `w:shd` losses change the rendered result was not examined.

### Test C: controlled modification

| | |
|---|---|
| Input | `StandardSalesInvoice.docx` |
| Operation | `rdrs modify --paragraph CustomerAddress1 --font-size 14`: set the font size of the one body paragraph with that text, which holds a bound plain-text control |
| Expected | The size changes; bindings, custom XML parts and relationships stay intact; nothing else changes |
| Actual | As expected, relative to an unmodified save |
| Status | **Pass**, with the losses of Test B carried along |
| Evidence | `c_font_size_change_touches_nothing_else` |

- The run had no size of its own; after the change it has `w:sz w:val="28"` (14 pt).
- Against the original, all seven critical checks pass.
- Against an unmodified save, `word/document.xml` is the only part of 34 that differs, and the
  only difference in it is one added `w:sz w:val="28"`. No control differs.
- WordCraft wrote `w:sz` without `w:szCs`, the size for complex scripts.
- A paragraph text that matches no paragraph, or more than one, is refused.

The change went through `wordcraft-doc`'s `Paragraph::format`, not through the engine's
command layer.

### Test D: Business Central rendering

| | |
|---|---|
| Input | Three layouts for report 1306: the original (A), its unmodified save (B), and the font-size change of Test C (C). In each, the external template reference was removed first; see below |
| Operation | Imported as Word layouts in a Business Central 29.1 sandbox (Base Application 29.1.57326) by the repository owner. Posted sales invoice 2330010 printed to PDF with each layout |
| Expected | B renders like A. C renders like A except for the changed paragraph |
| Actual | As expected |
| Status | **Pass**, for this one document |
| Evidence | The three PDFs, compared with MuPDF: extracted text lines with position, size and font, and the page rasterized at 216 dpi. The PDFs hold company data and are not in the repository |

- **A against B:** all 63 text lines have the same text, position, size and font. The rasterized
  pages are identical in every pixel. Fields are filled, the invoice line is printed, the
  company logo is in the header.
- **A against C:** the first customer address line is 14 pt where it was 11 pt. The 45 lines
  below it in the body sit 2 to 3 pt lower. Header and footer do not move. Nothing else
  differs.
- Business Central renders with Aspose.Words for .NET 26.10, per the PDF producer field.

What this run does not cover:

- **One invoice line.** A repeating section was rendered once, not repeated.
- **One page.** No page break, no first-page versus following-page header.
- **No VAT clause, fee or work description lines**, so four of the six repeating sections were
  empty.
- **One report.** The lost row alignment and cell spacing of Test B made no visible difference
  here. Why was not examined; a table as wide as the page has nowhere to move. Another layout
  may differ.
- **Not the layouts known to fail.** Report 99000789 was not rendered.

#### Business Central rejects an external template reference

The first import failed for all three layouts with:

> UnsupportedExternalContentFields: The Word layout contains unsupported fields or external
> references: ExternalRelationship:attachedTemplate.

`word/settings.xml` of Microsoft's layout has `w:attachedTemplate`, pointing through an external
relationship at a `.dotx` on the author's desktop. Business Central ships the layout this way
but does not accept it as an upload. 99 of the 384 layouts in the corpus have such a reference.

WordCraft keeps the reference through a save. For the test it was removed from all three
layouts with a one-off script: the element in `word/settings.xml` and the relationship in
`word/_rels/settings.xml.rels`, nothing else. The harness now reports the reference as an
error, `external-template`. It does not remove it.

## Preservation: where the losses come from

WordCraft does not keep the XML it reads. It converts the document to its model and writes the
model back. Three kinds of content survive:

- What the model represents, written back in WordCraft's own form.
- Parts kept as opaque bytes: custom XML stores, an untouched glossary, charts.
- Nothing else. A property the model lacks, such as row alignment, is dropped on read.

So the losses are not bugs in one code path. Each is a gap in the model or the writer, and the
set of gaps depends on which Word features a layout uses. A compatibility layer on our side
would have to re-insert what WordCraft dropped, by comparing its output with the original. That
is a merge of two XML trees, and it is the kind of broad workaround this spike was told not to
build without approval.

## Risks for Business Central compatibility

1. **Rendering is tested on one small document.** See Test D for what it leaves out.
2. **Silent structural loss.** Deeply nested repeaters disappear without an error. A designer
   built on this would need the comparison from this harness as a gate before every save.
3. **Formatting changes on an unmodified save.** They were invisible on the invoice of Test D.
   The corpus has layouts that lose more, and none of those was rendered.
4. **Picture parts.** The renamed parts and changed content type did no harm in Test D: the
   logo was printed. The name grows with every save, which was tested for one save only.
5. **Import validation.** Business Central checks uploads for things the engine does not know
   about. One such rule was found by accident; there may be others.
6. **A moving dependency.** No release, no API promise, and the DOCX code lives in a second
   repository pinned by revision.

## WebAssembly

The DOCX reader, model and writer compile for `wasm32-unknown-unknown` together with this
harness's library. Nothing was run in a browser or in a VS Code web view. WordCraft ships its
whole application for the web, so layout and rendering build for that target inside its own
workspace.

## Licensing

| Item | License | Checked against |
|---|---|---|
| WordCraft | MIT OR Apache-2.0 | `Cargo.toml` (`license`), `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE` at the revision |
| craft-libs | MIT OR Apache-2.0 | `Cargo.toml`, `NOTICE` at the pinned revision |
| ArtCraft name and logos | Not open source | WordCraft `NOTICE`: trademarks, under `docs/brand/LICENSE-brand.txt` |
| WordCraft fonts | SIL OFL 1.1 | `assets/fonts/OFL-*.txt`. Not part of the crates used here |
| WordCraft language data | Various (SCOWL, CC0, others) | WordCraft `NOTICE`. Embedded only by the proofing crate, which is not used here |
| Test fixtures | MIT, Copyright (c) Microsoft Corporation | `tests/fixtures/bcapps/LICENSE` |

The dependency tree has 76 crates besides this one (`cargo tree -e normal`):

| License expression | Crates |
|---|---|
| MIT OR Apache-2.0, in either order | 64 |
| MIT | 5 |
| Apache-2.0 | 1 |
| Zlib | 1 |
| Unlicense OR MIT | 1 |
| MIT OR Zlib OR Apache-2.0 | 1 |
| CC0-1.0 OR MIT-0 OR Apache-2.0 | 1 |
| 0BSD OR MIT OR Apache-2.0 | 1 |
| (MIT OR Apache-2.0) AND Unicode-3.0 | 1 |

All are compatible with distributing this project under Apache-2.0.

- No third-party source code was copied into this repository.
- The two fixtures are the only incorporated third-party material. `NOTICE` and
  `tests/fixtures/README.md` attribute them.
- A binary distribution would have to reproduce the license notices of these crates. None is
  distributed today.

## Recommendation

**CONDITIONAL GO: WordCraft is promising but requires specific compatibility work.**

For:

- The structures Business Central binds to survived on 381 of 384 real layouts, with no code of
  ours in the way.
- Business Central rendered a saved layout identically to the original, and a modified one with
  exactly the intended change.
- An edit through the model is precise and deterministic.
- It can be consumed as a library today, and builds for WebAssembly.
- It brings layout, rendering and PDF, which a report designer needs for preview and which we
  could not reasonably write ourselves.

Against, and therefore the conditions:

1. **Rendering must hold beyond one invoice.** Test D passed for one line on one page. Repeated
   lines, page breaks and other reports are untested.
2. **WordCraft's writer must not be the save path as it is.** It changes formatting the user
   did not touch and can drop a repeating section silently. Either the losses are fixed in
   WordCraft, or WordCraft is used to read, lay out and preview while edits are applied to the
   original XML by another route. Which of the two is open, and needs its own evidence.
3. **Every save must be checked.** The comparison in this harness, or its successor, has to
   reject a save that fails a critical check.
4. **A saved layout must pass Business Central's import validation.** At least the external
   template reference has to be removed.

If wider rendering tests fail for reasons in WordCraft's output, this becomes a NO-GO for saving
through WordCraft, and the question narrows to whether it is still useful for preview.

## Next experiment

**Spike 2: render the cases Test D left out.**

In the same sandbox, with the original and the unmodified save of each layout:

1. Report 1306 on an invoice long enough to break across pages, with VAT clauses and a work
   description, so every repeating section repeats and both headers are used.
2. Report 99000789, `SubcontractorDispatchList.docx`, where the save drops the innermost
   repeating section. This shows what Business Central does with such a layout: an import
   error, or a report that prints without its components.
3. One of the 33 layouts that lose row alignment, chosen for a table narrower than the page.

It tells us whether the losses measured in Test B ever reach the printed page, which decides
between fixing WordCraft and editing the XML directly.

Not started.
