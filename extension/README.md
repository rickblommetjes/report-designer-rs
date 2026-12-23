# Report Layout Preview (experimental)

See a Business Central Word report layout as pages inside VS Code: as it was designed, with
its field names, or filled with the data of a real report run.

![The invoice layout of report 1306 as the preview draws it: with field names on the left, filled with a dataset on the right](images/invoice-design-and-data.png)

The preview is read-only and never writes to a layout. It is an experiment from
[ReportDesignerRS](../README.md), not a product. [What to expect](#what-to-expect) says how
far it has been checked against Business Central.

## Get started

1. Open a `.docx` report layout. It opens as pages, with field names in place of data.
2. In Business Central, on the request page of the report, choose **Send to… → XML Document**
   and save the file.
3. In the editor title bar, click **Choose Dataset…** (the database icon) and pick that file.
   The preview now shows the layout filled with that data.

The preview is drawn again when the layout or the dataset file changes on disk.

To try it without Business Central, use two files of this repository:
[StandardSalesInvoice.docx](../tests/fixtures/bcapps/StandardSalesInvoice.docx) with
[StandardSalesInvoice-103155.dataset.xml](../tests/fixtures/devsandbox/StandardSalesInvoice-103155.dataset.xml).

## The two views

- **Design** shows the layout as designed. Fields show their names. A picture field is drawn
  as a crossed box of its size, because its own placeholder can be invisible.
- **Data** shows the layout filled with the dataset you chose. A field that has no value in
  the dataset is shown empty.

A line above the pages, collapsed until you click it, lists where the preview differs from what
Business Central would print: fields without a value in the dataset, fonts that had to be
replaced, picture fields drawn as boxes.

## Title bar buttons

The buttons are in the title bar of the editor. The same commands are in the Command Palette
under **Report Designer**.

| Button | What it does |
|---|---|
| **Open Data Preview to the Side** | Opens the other view next to this one: design left, data right. Also in the Explorer context menu of a `.docx` file |
| **Show Preview with Data** / **Show Design (Field Names)** | Switches this editor between the two views |
| **Choose Dataset…** | Picks the XML file the data view is filled with. It is remembered per layout |
| **Zoom…** | Fit width, 75%, 100%, 150% or 200% |

Every `.docx` file opens in this preview. To open one in another editor, right-click the file
and choose **Open With…**

## Settings

| Setting | Default | What it does |
|---|---|---|
| `reportDesigner.fontDirectory` | empty | A directory whose font files the preview draws with, in place of the installed Office fonts. See [Fonts](#fonts) |
| `reportDesigner.markPictureFields` | on | Draws picture fields as crossed boxes in the design view. Turn it off to see the layout exactly as it would print |
| `reportDesigner.experimental.formatHtml` | on | **Experimental.** Shows a value that holds HTML as formatted text in the data view. Turn it off to see the markup as text |

## Fonts

The preview is only faithful when it has the fonts the layout uses. Microsoft's layouts use
Calibri and Segoe UI. The preview draws with:

- every font file in `reportDesigner.fontDirectory`, when that is set;
- otherwise the installed fonts Office documents commonly ask for: Calibri, Segoe UI, Arial,
  Times New Roman, Cambria, Consolas, Courier New, Tahoma, Verdana, Georgia, Trebuchet,
  Candara, Corbel and Constantia, and Carlito, Caladea and Liberation, which have the same
  metrics. Under WSL the fonts of the Windows installation are used;
- fonts embedded in the layout itself (Word: Options, Save, "Embed fonts in the file"), when
  the font is not among those files.

A layout that uses any other font gets a substitute, and the notes line says which. To use
such a font, put its file in a directory and point `reportDesigner.fontDirectory` at it. Fonts
are looked up once per window, so reload the window after installing one.

A barcode printed with one of the IDAutomation fonts of Business Central online is shown as
its encoded text unless that font is installed or embedded. The notes line names the font.

## What to expect

- **Compared with Business Central once.** Report 1306, one posted invoice with five lines on
  one page: every word matched Business Central's PDF and all ink was within 0.5 pt.
  Multi-page output and other reports have not been compared.
- **Page breaks are approximate.** They can differ from Word and from Business Central, which
  stays the reference.
- **The first preview in a window takes about 3 seconds.** After that a two-page invoice
  takes a quarter to half a second.
- **HTML values are an experiment.** Bold, italic, underline, strike-through, line breaks,
  paragraphs, headings and lists are shown formatted, the tags RDLC interprets. This
  anticipates HTML support Microsoft has announced for Word layouts and has not been compared
  with Business Central.
- **Repeating sections nested five deep lose the innermost level** (report 99000789).
- **Rows marked "Hide Table Row If Empty" are kept**, and the notes line reports them.
- **An empty picture column keeps the layout's placeholder.**
- **Seen working in VS Code under WSL and on Windows x64.** macOS has not been tried.

## Feedback

Layouts that do not open, or that look wrong next to Business Central's PDF, are what this
experiment needs. Report them in the
[issues](https://github.com/rickblommetjes/report-designer-rs/issues) of the repository. The
layout, the dataset and the PDF together make a difference traceable. Do not attach customer
layouts or real data to a public issue.

## How it works

The extension loads `bin/rdrs.wasm`, the library of this repository built as a WebAssembly
module, on a worker thread. The module draws the pages as PNG images with WordCraft's layout
and rendering crates, and the extension shows those images in a web view. The module is the
same on every platform and is given no access to files: the worker thread reads the layout,
the dataset and the fonts and hands their bytes over. See
[Spike 6](../docs/spike-06-webassembly.md).

## Build

```sh
npm install
npm run wasm      # builds the module; needs `rustup target add wasm32-wasip1`
npm test          # compiles, then runs the tests against the built module
npm run package   # builds the module and writes a .vsix
```

The `.vsix` is the same for every platform.

The icon is drawn in `images/icon.svg`. VS Code takes a PNG only, made with
[resvg](https://github.com/linebender/resvg): `resvg -w 256 -h 256 images/icon.svg images/icon.png`.

## Licenses

Apache-2.0. The bundled `rdrs.wasm` contains WordCraft (MIT OR Apache-2.0) and the fonts WordCraft
compiles in (SIL Open Font License 1.1); their license texts are in `bin/licenses/` of the
packaged extension.

The picture at the top shows Microsoft's Standard Sales Invoice layout (MIT License) drawn by
the packaged module, on the right with Microsoft's CRONUS demonstration data. Both files are
described in [tests/fixtures/README.md](../tests/fixtures/README.md).
