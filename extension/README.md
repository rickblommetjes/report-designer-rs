# Report Layout Preview (experimental)

A read-only preview of Business Central Word report layouts in VS Code. It is Spikes 3 and 6 of
[ReportDesignerRS](../README.md): an experiment, not a product.

Open a `.docx` layout and its pages are shown. The preview is redrawn when the file changes on
disk. "Open Layout Preview to the Side" in the Explorer context menu opens it next to the
current editor.

The editor title bar has the buttons, with the icons the Markdown editor uses: open the other
view to the side (design left, data right), switch this editor between design and data,
choose a dataset, and zoom. The preview itself shows only the pages, with a line below them
saying which view it is. The two views:

- **Design:** the layout as designed. Fields show their names. A picture field is shown as a
  crossed box of its size, in place of its placeholder, which can be invisible; turn off
  `reportDesigner.markPictureFields` to see the layout exactly as it would print.
- **Data:** the layout filled with a dataset chosen with "Choose Dataset…". The preview is
  redrawn when the dataset file changes too. Fields without a value in the dataset are shown
  empty and listed above the pages; so are fonts that had to be replaced.

**Experimental:** a value that holds HTML is shown formatted: bold, italic, underline,
strike-through, line breaks, paragraphs, headings and lists, the tags RDLC interprets. Fonts,
sizes and colours stay those of the layout. This anticipates HTML support Microsoft has
announced for Word layouts; it has not been compared with Business Central. Turn off
`reportDesigner.experimental.formatHtml` to see the markup as text.

The dataset is the file Business Central writes with "Send to… XML Document" on the request
page of the report. Page breaks are approximate and can differ from Word and Business Central, which stays the
reference.

## How it works

The extension loads `bin/rdrs.wasm`, the library of this repository built as a WebAssembly
module, on a worker thread. The module draws the pages as PNG images with WordCraft's layout and
rendering crates, and the extension shows those images in a web view. The module is the same
on every platform and is given no access to files: the worker thread reads the layout, the
dataset and the fonts and hands their bytes over. See
[Spike 6](../docs/spike-06-webassembly.md).

## Fonts

The preview is only faithful when the fonts the layout uses are available; Microsoft's layouts
use Calibri and Segoe UI. The module has no installed fonts, so the extension hands it font
files:

- with `reportDesigner.fontDirectory` set, every font file in that directory;
- otherwise the installed files whose names start like a font Office documents ask for
  (Calibri, Segoe UI, Arial, Times New Roman, Cambria, Consolas, Courier New, Tahoma, Verdana,
  Georgia, Trebuchet, Candara, Corbel, Constantia) or like Carlito, Caladea and Liberation,
  which have the same metrics. Under WSL the Windows font folder is searched too.

Fonts embedded in the layout itself (Word: Options, Save, "Embed fonts in the file") are used
when the font is not among those files, and the preview says so.

A barcode printed with one of the IDAutomation fonts of Business Central online is shown as its
encoded text unless that font is installed or embedded; the preview names the font.

A layout that uses another font gets a substitute, and the preview says which. Put the font in
a directory and set `reportDesigner.fontDirectory` to use it. The fonts are looked up once per
window; reload the window after installing one.

## Build

```sh
npm install
npm run wasm      # builds the module; needs `rustup target add wasm32-wasip1`
npm test          # compiles, then runs the tests against the built module
npm run package   # builds the module and writes a .vsix
```

The `.vsix` is the same for every platform. It has been seen working in VS Code under WSL and on
Windows x64; macOS has not been tried.

## Licenses

Apache-2.0. The bundled `rdrs.wasm` contains WordCraft (MIT OR Apache-2.0) and the fonts WordCraft
compiles in (SIL Open Font License 1.1); their license texts are in `bin/licenses/` of the
packaged extension.
