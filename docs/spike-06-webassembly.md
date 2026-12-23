# Spike 6: the library as a WebAssembly module

Status: complete, 2026-12-22, except for the checks marked **Not checked** below.

## Question

Can everything the harness does today run as one WebAssembly module, with the VS Code extension
loading that module instead of starting a native program, and give the same results?

WordCraft is still inside the module. Replacing it is the next experiment, not this one.

## Answer

**Yes.** The library compiles for `wasm32-wasip1` unchanged. The module exports one function
that takes a request and its documents as bytes and answers with a result and documents as
bytes. The extension runs it on a thread of its own.

- An edit made in the module is byte-identical to the one the native library makes.
- All 385 layouts of the corpus draw in the module without an error. With the same fonts, 372
  are pixel-identical to the native drawing and 13 differ in one pixel by one level.
- Drawing is about four times slower than native: 0.25 to 0.5 s for the two pages of the invoice
  against 0.06 s.
- The packaged extension is one file for every platform, 8.6 MB against 14.0 MB.
- The same package, run with the Node of VS Code for Windows, gives byte-identical pages.
- The repository owner saw the preview of the packaged extension working in a VS Code window
  connected to WSL and in a VS Code window on Windows itself.
- The module sees no file system, so it has no installed fonts. The extension hands it font
  files. Which ones is the weak point; see [Fonts](#fonts).
- A layout that carries its fonts inside itself is drawn with them.

## What was believed, and how it was checked

| Belief | Check | Result |
|---|---|---|
| The library runs under WebAssembly without changes to its logic | Build for `wasm32-wasip1`, call it from Node | True. Spike 2 had only shown that it compiles |
| No generated JavaScript glue is needed | List the imports of the built module | True for WASI: 15 functions of `wasi_snapshot_preview1`. False for `wasm32-unknown-unknown`, where `getrandom` and WordCraft's layout clock pull in `wasm-bindgen` and `js-sys` |
| The module gives the bytes the native library gives | Same edit in both, compare SHA-256; same pages in both, compare pixels | True for the edit. For pages: the pixels, not the PNG files, and not on every layout |
| It is fast enough to run on the extension host's thread | Time it | False. It runs on a worker thread |
| A request with an unknown option is refused | Test | False at first: `serde` refuses unknown fields only on variants that have fields. Fixed, and tested |

## What was built

```
extension host                 worker thread                    rdrs.wasm
  Engine.call(request, files)
    postMessage ------------->  read the files
                                Rdrs.call(request, parts) ---->  rdrs_alloc, rdrs_call
                                                          <----  answer frame, rdrs_free
    result, parts <-----------  postMessage (buffers moved)
  write page-N.png, show them
```

| Piece | Where | What it is |
|---|---|---|
| `abi::call` | `src/abi.rs` | The library as one function from bytes to bytes. Compiled for every target, so `cargo test` covers it natively |
| `rdrs_alloc`, `rdrs_call`, `rdrs_free` | `src/abi.rs`, for `wasm32` only | The three exports of the module, about 30 lines, the only `unsafe` code in the crate |
| `preview::pages` | `src/preview.rs` | Fill, then draw. Moved out of `main.rs` so that `rdrs pages` and the module share it |
| `engine::add_fonts` | `src/engine.rs` | Fonts as bytes, for a host without a file system |
| `Rdrs` | `extension/src/rdrs.ts` | Loads the module, supplies the 15 WASI functions, speaks the frame format. No dependency on Node or VS Code |
| worker | `extension/src/worker.ts` | The thread the module runs on. It reads the files |
| `Engine` | `extension/src/renderer.ts` | Owns the thread: starts it, hands it fonts, replaces it |

The crate is still one crate with one binary. Its library is now also built as a `cdylib`, which
is what a WebAssembly module is. No dependency was added.

### The frame

A request and an answer have the same shape, a list of byte strings:

```
u32 count | count x u32 length | the parts, one after the other        (little-endian)
```

Part 0 is JSON. The other parts are documents, so no document is ever encoded as text.

| Operation | Parts in | Options | Result | Parts out |
|---|---|---|---|---|
| `fonts` | font files | | files and faces added | |
| `pages` | layout, optional dataset | `scale`, `raw_html` | as `rdrs pages` | one PNG per page |
| `inspect` | layout | | the inventory | |
| `dataset` | dataset | | its structure | |
| `fill` | layout, dataset | `raw_html` | the binding report | the filled layout |
| `edit` | layout | `paragraph`, `font_size` | the edit, the structural comparison, the byte comparison | the edited layout |
| `importable` | layout | | what was removed | the layout without it |
| `neutral` | layout | | problems of a null edit | |
| `compare` | layout before, layout after | `bytes` | the comparison | |

An input is never changed. An edited layout is a new part of the answer, and what to do with it
is the host's decision. That is the shape an editor needs: the host holds the document, sends
it with a change, gets back the changed document and the proof of what changed.

Not in the module: `roundtrip` and `modify`, the Spike 1 experiments on WordCraft's own save,
and `render`, which `pages` covers. The command line is unchanged and stays native.

### Why WASI and not `wasm32-unknown-unknown`

Both targets build. On `wasm32-unknown-unknown` the dependency tree contains `wasm-bindgen`
(through `getrandom`, used by `zip` and `craft-offcrypto`) and `js-sys` (WordCraft's layout
reads the clock through it). The module built that way imports 8 functions from
`__wbindgen_placeholder__` and `__wbindgen_externref_xform__`, which only the `wasm-bindgen` tool
can supply, in exactly the version the lock file names.

On `wasm32-wasip1` neither is in the tree. The imports are 15 functions of a documented
interface. `Rdrs` answers three for real (clock, random numbers, writing a message) and answers
the file functions with "no such file descriptor". That is about 50 lines and no build tool.
See [ADR 0004](decisions/0004-webassembly-module-for-wasi.md).

### A panic

Rust panics abort in WebAssembly: the module writes the message and executes `unreachable`.
Its memory is then in an unknown state. `Rdrs` keeps the message, refuses further calls, and
`Engine` starts a new thread for the next call. A request that is wrong, or a layout that cannot
be read, is not a panic: it is an answer with `"ok": false`, and the module goes on.

## Fonts

A native `rdrs` sees the installed fonts, because WordCraft scans the system's font folders.
The module cannot. It has the four families WordCraft compiles in and whatever it is handed.

Handing over every installed font is not an option: on this machine the Windows font folder is
409 files. The extension therefore generalizes what it already did under WSL:

- With `reportDesigner.fontDirectory` set: every font file in that directory.
- Otherwise: the files in the system's font folders whose names start like a font Office
  documents ask for (Calibri, Segoe UI, Arial, Times New Roman, Cambria and nine more) or like
  a free font with the same metrics (Carlito, Caladea, Liberation). Under WSL that includes
  `/mnt/c/Windows/Fonts`.

On this machine that is 66 files, 39.5 MB, found in 14 ms and added in 0.8 s.

**This is a loss against the native program**, and the preview reports it: a font the layout
asks for that is installed under another file name is not found, and the preview names it as
replaced. Where the native program would fall back to an installed font, the module falls back
to Source Sans 3.

Fonts can be added to a module but not removed. When the set of files changes, `Engine` starts
a new module.

### Which fonts the layouts ask for

Counted in the 385 layouts, from `w:rFonts` and the theme: Calibri and Calibri Light in 313,
Times New Roman in 191, Segoe UI and its weights in 183, Arial in 113, Cambria in 103, Aptos in
49, and 16 other families in 33 layouts or fewer.

Business Central online has a fixed set of fonts and accepts no others. Microsoft's
[list](https://learn.microsoft.com/en-us/dynamics365/business-central/ui-fonts), read on
2026-12-22, names 519 families. Every family the layouts use is on it except Garamond, Century
Gothic and Helvetica, which 17, 17 and 12 layouts name.

These are fonts of Windows and Office and may not be redistributed, so none is in the package.
Shipping free fonts with the same metrics in their place was considered and declined by the
repository owner: the preview uses the fonts of the machine.

### Fonts embedded in a layout

Word can save a document's fonts in it. `src/fonts.rs` reads them: the references in
`word/fontTable.xml`, the parts they point at, and the XOR of the first 32 bytes with the
reference's GUID that hides them (ECMA-376 Part 1, 17.8.1). The engine adds them before it lays
the document out, under the family the font table names.

- A font of the same family and style that is already available wins. Word can embed only the
  characters a document's own text uses, and such a font would lack the characters of the data.
  Whether an embedded font is a subset is not checked.
- An embedded font that cannot be read is reported in the result and in the preview.
- The fonts stay in the module. So that the next layout is not drawn with them, the extension
  starts a new module after a layout whose embedded fonts were used.

One layout of the 385 embeds fonts: `SubcDispatchingList.docx`, with Calibri, Calibri Light,
Arial and Times New Roman. Without any other font, the module drew it with Source Sans 3 for
Arial and Calibri before, and replaces no font now. It is a fixture.

Whether Business Central uses the fonts embedded in a layout was **not checked**.

### Barcode fonts

14 layouts ask for `IDAutomationHC39M` and `IDAutomation2D`. Business Central online has these
fonts; a developer's machine has them only with a licence from IDAutomation, and none of the 14
layouts embeds them. Without the font the encoded text is drawn in another font. The preview
now says so in a note of its own, and an installed IDAutomation font is among the files the
extension hands over. Neither was tried with a real barcode font: none was available.

A barcode delivered as a picture needs no font. A layout of the repository owner's, not in this
repository, prints a QR code from Business Central's `Barcode Image Provider 2D` in a picture
control, and the preview drew it.

Drawing a barcode from its encoded text is left for the engine of the next spike.

## Picture fields in the design view

Added on the way, because the preview hid them: a picture field holds a placeholder image until
Business Central puts the record's picture there, and the design view drew that placeholder.

| Layout | Placeholder | Drawn as |
|---|---|---|
| Microsoft's invoice | 13 bytes that are not an image | The engine's grey box for a picture it cannot read |
| A layout of the repository owner's, not in this repository | A valid 1 × 1 transparent PNG, shared by 12 fields | Nothing |

Word shows a frame around such a control while editing. The frame is Word's, not the
document's, and is not printed.

`src/design.rs` makes a copy of the layout in which every bound picture content control shows a
translucent crossed box of the size the layout gives it. The box is a PNG written by that
module, with no added dependency. `pages` does this when asked (`mark_picture_fields`,
`rdrs pages --mark-pictures`) and no dataset is given, and reports how many fields it marked.
The extension asks for it unless `reportDesigner.markPictureFields` is off, and says so in a
note.

- The design view then differs from a print of the layout, on purpose and in this respect only.
- The box does not name its field. That needs the position of a control on the page, which
  the engine does not give.
- Seen by hand on the two layouts above: 2 fields marked on the invoice, 12 on the other, where
  boxes overlap and stay visible through each other.
- With a dataset nothing is marked. A picture field without data keeps the layout's placeholder;
  the generator of the second layout uses a transparent one because Business Central leaves
  the placeholder in the output when the field is empty (its authors' observation, not
  repeated here).

## Experiments

Revisions: WordCraft `8edd3f0`, craft-libs `823197f`, BCApps `e80f385`. Rust 1.95 for
`wasm32-wasip1`, Node 24.16, Linux x64 under WSL 2. The fonts were the 66 files above, taken
from the Windows installation on the same machine; they are not in this repository.

### Test A: build and inspect the module

| | |
|---|---|
| Command | `cargo build --lib --release --target wasm32-wasip1` |
| Build | 4 to 5 minutes clean |
| Size | 30.1 MB; 26.0 MB with `strip = true`, which the release profile now sets |
| Imports | `random_get`, `environ_get`, `environ_sizes_get`, `clock_time_get`, `fd_close`, `fd_fdstat_get`, `fd_filestat_get`, `fd_prestat_get`, `fd_prestat_dir_name`, `fd_read`, `fd_readdir`, `fd_write`, `path_filestat_get`, `path_open`, `proc_exit` |
| Exports | `memory`, `rdrs_alloc`, `rdrs_call`, `rdrs_free` |

Where the 26 MB go was not measured. The four compiled-in font families are part of it.

### Test B: the same edit, natively and in the module

`edit` with paragraph `CustomerAddress1` and 14 pt on `StandardSalesInvoice.docx`.

| | Native | Module |
|---|---|---|
| Changed entries | `word/document.xml` | the same |
| Change | 38 bytes inserted at offset 4466 | the same |
| SHA-256 of the edited layout | `52523b64…cbae1c1` | the same |

Asserted by `tests/spike_06.rs` and by `extension/src/test/renderer.test.ts`, which hold the
same checksum.

### Test C: the same pages, natively and in the module

The invoice layout at 2 pixels per point, both given the 66 font files.

| | Native | Module |
|---|---|---|
| Pages | 2, each 1191 × 1684 | the same |
| Fonts replaced | none | none |
| Pixels | | identical on both pages |
| PNG files | 245,281 and 35,052 bytes | 230,788 and 34,139 bytes |

The PNG files differ and the images in them do not. Why the compression differs was not
investigated.

### Test D: the corpus

Every file of microsoft/BCApps at `e80f385` whose name ends in `.docx` in any case: 385 files.
That is the 384 of Spike 1 and one more, which the earlier runs missed because its extension is
not in lower case. Each drawn at 1 pixel per point, natively with `rdrs pages --fonts` and in
one instance of the module.

| | Result |
|---|---|
| Drawn in the module without an error or a panic | 385 of 385, 436 pages |
| Same page count as native | 385 |
| Same fonts replaced as native | 385 |
| Every page pixel-identical to native | 372 |
| Differing | 13 layouts, each in one page, one pixel, one colour level in one channel |
| Time in the module | 12.5 s for all, in one instance |
| Memory of the module afterwards | 95 MiB |

The cause of the one-pixel differences was not investigated. Floating-point functions that are
computed differently in WebAssembly are the likely one.

This run was done once, by hand. The corpus and the fonts are not in the repository.

### Test E: time

The invoice layout, 2 pages, 2 pixels per point, 66 font files.

| Step | Time |
|---|---|
| Compile the module | 0.05 to 0.08 s |
| Add the fonts | 0.8 s |
| Draw, first time | 0.4 to 1.0 s |
| Draw, later | 0.25 to 0.5 s |
| Native, release build, for comparison | 0.05 to 0.06 s |
| First preview through `Engine`: thread, module, fonts, draw | 2.9 s |
| Later previews through `Engine` | 0.5 s; with a dataset 0.56 s |
| Longest stall of the calling thread during any of these | 3 ms |

The module runs on one thread. The native engine may use more; that was not separated out.

### Test F: the packaged extension

`npm run package`, then the files of the `.vsix` unpacked and its `Engine` called from Node with
the fonts `fontFiles()` found on this machine.

| | 0.1.0 (native program) | 0.2.0 (module) |
|---|---|---|
| `.vsix` | 14.0 MB, Linux x64 only | 8.6 MB, every platform |
| Engine in it | `rdrs`, 34 MB | `rdrs.wasm`, 26 MB |
| Invoice, design and data view | drawn | drawn, no font replaced, 123 fields bound |

| What | Result |
|---|---|
| The preview inside VS Code under WSL | The repository owner installed the 0.2.0 `.vsix` in a VS Code window connected to WSL and reported on 2026-12-23 that the preview works. Which layouts were opened was not recorded |
| Windows x64: the unpacked package run with `Code.exe` of VS Code for Windows as Node 24.22 | 66 font files found in `C:\WINDOWS\Fonts`; design and data view drawn, no font replaced; the edit's checksum as above; the three PNG files byte-identical to those made under Linux |
| The preview inside a Windows VS Code window | The repository owner reported the same on 2026-12-23 for a VS Code window on Windows itself. The pages were not compared with those under WSL by anything but eye |
| macOS | **Not checked.** Its font folders are written from documentation |
| A browser or a web view | **Not checked.** `Rdrs` uses nothing Node-specific, but it was only run in Node |

## Tests

- `src/fonts.rs`, 2 unit tests, synthetic packages: an obfuscated and a plain font are read; a
  missing part, a bad key, a part that is not a font and a missing reference are reported.
- `tests/spike_06_fonts.rs`, 1 test, native, a program of its own because fonts stay in the
  process: the six fonts of the real layout are found and readable, and drawing it replaces
  none of their families.
- `src/design.rs`, 2 unit tests: the checksums of the PNG it writes against their published
  check values, and the pixels of a small box.
- `tests/spike_06.rs`, 6 tests, native: the frame and damaged frames; refused requests; the edit
  against the library and the checksum; pages with and without a dataset against the engine;
  picture fields marked on a copy that keeps the structures of the layout, and the pages
  drawn differently for it; the remaining operations.
- `extension/src/test/renderer.test.ts`, 10 tests, against the built module: pages, twice with
  equal bytes; errors that leave the module working; a dataset; the edit and its checksum; the
  layout with embedded fonts, drawn with all six, and the invoice after it, drawn without them;
  picture fields marked in the design view and not in the data view; the notes for a missing
  barcode font; a panic, with a stand-in module; the choice of font
  files; the preview page.

The stand-in is synthetic: 102 bytes with the module's exports, whose `rdrs_call` is the
instruction `unreachable`. No request is known that makes the real module panic.

## Limits

- **WordCraft is still what draws.** Everything in [Spike 2's limits](spike-02-preview.md#limits)
  applies.
- **Fonts are chosen by file name**, unless the layout embeds them. See [Fonts](#fonts). No font is found for a script the
  handed fonts do not cover; that case was not tried.
- **Four times slower than native**, and the first preview takes about 3 s.
- **Every call copies its documents in and its results out.** The module's memory grows to the
  largest call and is not given back.
- **One document per call, no session.** The module remembers nothing but fonts. An editor
  that changes a layout many times sends it each time.
- **Pages are compared with native by pixel, on one machine, once.**
- **The byte-identity of an edit was asserted for one edit on one layout.**

## Next experiment

Decided by the repository owner on 2026-12-22: the engine that draws is to be our own, built on
the published crates WordCraft itself builds on (`harfrust` for shaping, `skrifa` for fonts,
`vello_cpu` for drawing, `unicode-linebreak`, `unicode-bidi`). WordCraft is read as a
reference and kept as a comparison, not shipped. Recorded as proposed in
[ADR 0005](decisions/0005-own-layout-engine.md).

Spike 7 should first bound the work, before any layout code:

1. Which WordprocessingML elements and properties do the 385 layouts use, and how often? The
   inventory already counts them per story.
2. Which of those does drawing a page depend on?
3. Draw the simplest layout of the corpus with our own code, and measure the difference from
   WordCraft's page in pixels and in positions. WordCraft's layout crate is 57,000 lines; the
   experiment is to find out how much of that a Business Central layout needs.

The frame, the module, `Rdrs` and `Engine` do not change when the engine behind `engine.rs`
does.
