# Spike 3: a read-only layout preview in VS Code

Status: complete, 2026-12-21.

## Question

Can a thin VS Code extension show a Business Central Word layout, using the renderer of
[Spike 2](spike-02-preview.md), and redraw it when the file changes, the way the built-in
Markdown preview does?

## Answer

**Yes.** The extension is about 300 lines of TypeScript around one call to `rdrs pages`. The
repository owner opened a layout in VS Code under WSL and saw its pages.

## What was built

`extension/`: a custom read-only editor for `.docx` files.

- Opening a layout shows its pages, one below the other, with a page count and a zoom choice.
- The preview is redrawn when the file changes on disk. The scroll position is kept.
- "Open Layout Preview to the Side" in the Explorer context menu opens it beside the current
  editor.
- An error from the renderer is shown in the preview, not in a pop-up.

How it draws:

```
extension host                         rdrs (native process)
  resolveCustomEditor
    renderPages() ---- rdrs pages layout.docx <dir> --scale 2 [--fonts <dir>] ---->
                 <---- {"scale":2,"pages":[{"file":"page-1.png",...}]} -------------
    webview.postMessage({pages})       page-N.png in the extension's storage folder
  web view: <img> per page
```

`rdrs pages` is new: it lays the document out once and writes every page. The web view page is
static and receives image addresses by message, so a redraw does not reload it.

## Decisions

- **Native process, not WebAssembly.** (Changed in [Spike 6](spike-06-webassembly.md): the
  extension now loads a WebAssembly module.) System fonts and threads work today, and a render takes
  0.09 s. The cost is a binary per platform: the packaged extension holds one, for the machine
  it was built on. It is 32 MB stripped; the `.vsix` is 13 MB.
- **Images, not a canvas or HTML.** The preview shows exactly what the engine drew. Nothing in
  the web view interprets the document.
- **Default editor for `*.docx`.** A layout opens in the preview when clicked. VS Code has no
  text view of a `.docx` to put a preview beside.
- **Fonts under WSL.** WordCraft does not see the Windows fonts from inside WSL. Giving it all
  of `C:\Windows\Fonts` costs 4 s per render, for 409 files. The extension links the common
  Office fonts (14 file name prefixes, among them Calibri and Segoe UI) into its storage folder
  and passes that directory. A layout using another Windows font gets a substitute.

## Evidence

| What | How | Result |
|---|---|---|
| `rdrs pages` writes all pages and describes them | Run on the invoice layout | 2 pages, 1191 × 1684, 0.09 s in a release build |
| The extension's renderer module calls it and reports errors | `npm test` in `extension/`: 3 tests | Pass |
| The preview page shows pages, count and zoom | The page loaded in a browser with two rendered pages posted to it | As intended |
| Packaging | `npm run package` | A `.vsix` with the binary and the license texts of WordCraft and its fonts |
| Installation | Installed into the WSL VS Code server | Installed |
| The preview inside VS Code | The repository owner installed the `.vsix` in VS Code under WSL and clicked a `.docx` layout | The pages were shown |
| Redraw when the file changes | | **Not checked.** Nobody has reported saving a layout while the preview was open |
| Other platforms | | **Not checked.** Only Linux x64 under WSL |

## Limits

- One platform per package.
- Read-only. No selection, no link from a field in the preview to the dataset.
- The whole document is redrawn on every change.
- No warning when a font the layout asks for is missing. The preview then looks plausible and
  is wrong.
- Everything in [Spike 2's limits](spike-02-preview.md#limits) applies: design view only,
  approximate page breaks.

## Next experiment

Spike 4: fill the layout with a captured report dataset and show that in the preview, compared
with the PDF Business Central makes from the same data.

Set aside for it: a warning when a font the layout asks for was replaced. Spike 4 needs font
substitutions reported anyway.
