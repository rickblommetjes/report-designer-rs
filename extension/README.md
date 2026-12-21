# Report Layout Preview (experimental)

A read-only preview of Business Central Word report layouts in VS Code. It is Spike 3 of
[ReportDesignerRS](../README.md): an experiment, not a product.

Open a `.docx` layout and its pages are shown. The preview is redrawn when the file changes on
disk. "Open Layout Preview to the Side" in the Explorer context menu opens it next to the
current editor.

The editor title bar has the buttons, with the icons the Markdown editor uses: open the other
view to the side (design left, data right), switch this editor between design and data,
choose a dataset, and zoom. The preview itself shows only the pages, with a line below them
saying which view it is. The two views:

- **Design:** the layout as designed. Fields show their names.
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

The extension runs the `rdrs` program of this repository, which draws the pages as PNG files
with WordCraft's layout and rendering crates, and shows those images in a web view. It looks for
`rdrs` in this order:

1. the `reportDesigner.rdrsPath` setting
2. `bin/<platform>-<arch>/` in the extension, where `npm run bundle` puts it
3. `target/release/rdrs` or `target/debug/rdrs` in an open workspace folder
4. `rdrs` on the PATH

## Fonts

The preview is only faithful when the fonts the layout uses are available; Microsoft's layouts
use Calibri and Segoe UI. On Windows and macOS the installed fonts are used. Under WSL the
extension links the common Office fonts from `/mnt/c/Windows/Fonts` into its storage folder. Set
`reportDesigner.fontDirectory` to use another directory of font files.

## Build

```sh
npm install
npm test          # compiles, then runs the renderer tests; needs a built rdrs
npm run package   # builds rdrs for this machine and writes a .vsix
```

The `.vsix` holds a binary for one platform only. Releases are built for Linux x64, which is
what VS Code runs extensions on in a WSL window. A Windows build exists
(`cargo build --release --target x86_64-pc-windows-gnu`) but is not released: on the machine
it was built on, security software blocked the unsigned program before it could be tested.

## Licenses

Apache-2.0. The bundled `rdrs` contains WordCraft (MIT OR Apache-2.0) and the fonts WordCraft
compiles in (SIL Open Font License 1.1); their license texts are in `bin/licenses/` of the
packaged extension.
