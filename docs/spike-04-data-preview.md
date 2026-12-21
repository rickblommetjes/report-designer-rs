# Spike 4: data-driven layout preview

Status: **in progress**, 2026-12-21. The mechanism is built and tested. The spike is not
complete: no dataset or reference PDF from Business Central has been captured yet, so nothing
has been compared with Business Central and no recommendation is made.

## Question

Can ReportDesignerRS fill a Business Central Word layout with a captured report dataset and
show a trustworthy preview of the result in VS Code? Business Central stays the reference.

## Fixtures

Required: for report 1306, one posted invoice with three or more lines and VAT, as the layout,
the dataset and the PDF of the same execution.

| Fixture | State |
|---|---|
| Layout | Present: `tests/fixtures/bcapps/StandardSalesInvoice.docx` |
| Dataset from Business Central | **Missing** |
| Reference PDF of the same execution | **Missing** |
| Fonts | Calibri and Segoe UI, from the Windows installation; not in the repository |

The PDF of invoice 2330010 from [Spike 1's Test D](spike-01-wordcraft.md#test-d-business-central-rendering)
does not qualify: one line, no VAT lines, and no dataset was saved with it.

Until the fixtures exist, the tests use two kinds of data and name them as such:

- **The layout's own dataset part.** Microsoft's layout carries the dataset of report 1306 with
  every column's name as its value and one record per data item. Its structure is genuine.
- **Synthetic variations** of that part, made in the test code, with several invoice lines or a
  missing column. They show that the mechanism works. They are not Business Central exports and
  prove nothing about one.

The dataset is to be sanitized before it is committed, and the reference PDF stays out of the
repository (decided by the repository owner).

## What was built

```
dataset.xml ─ dataset::Dataset::parse ─┐
                                       ├─ bind::fill ─ filled DOCX (in memory) ─ engine::render_pages ─ PNG pages
layout.docx ───────────────────────────┘
```

| Module | Does | Uses WordCraft |
|---|---|---|
| `dataset` | Reads a dataset, names the report it belongs to, describes data items, record counts and columns | No |
| `markup` | An XML tree that writes back the bytes it read, so a part changes only where it was changed | No |
| `bind` | Fills a copy of the layout: text of bound controls, one item per record in repeating sections | No |
| `engine` | Draws the filled copy; reports replaced fonts | Yes |

Commands: `rdrs dataset`, `rdrs fill`, and `rdrs pages --data`. The extension has a "Show"
choice between design and data, and a "Choose dataset…" button. The layout file is never
written; the filled document exists in memory, or where `rdrs fill` is told to put it.

### Dataset shape

The parser reads one shape: the XML part a Word layout binds to. Root `NavWordReportXmlPart` in
the namespace `urn:microsoft-dynamics-nav/reports/<name>/<id>/`; an element with child elements
is a data item record, one without is a column. A column that is absent is *missing*; one that
is present without text is *empty*. `rdrs dataset` counts both.

**Open:** what Business Central writes with "Send to… XML Document" is a different shape (root
`ReportDataSet`). No such file has been seen in this project. The parser recognizes the root
and refuses it with a message. Mapping it onto the Word shape is the first task once a real
export exists, and may show that the two do not carry the same columns.

### Binding rules

- A control is bound by its `w:dataBinding` or `w15:dataBinding`: the XPath is evaluated with
  the control's own prefix mappings. Aliases and visible text are not used.
- The value becomes the text of the control's first text run, which keeps its formatting. Other
  text runs of the control are removed. A control without a run gets one, formatted from the
  control's `w:rPr`.
- A repeating section gets one copy of its item per record its XPath selects. Inside copy *n*,
  a binding written for the first record (`…/Line[1]/Qty[1]`) is read as `…/Line[n]/Qty[1]`.
  Sections inside sections work the same way, to eight levels.
- **A binding that selects nothing is reported and the control is shown empty.** No other value
  is put in its place.
- A dataset for another report is refused.

Not filled, and reported per control: **picture controls** (the company logo, the payment
service logo). They keep the layout's placeholder.

Not handled, and not reported: line breaks inside a value; fields outside content controls
(page numbers are Word fields and are left to the renderer).

## Evidence so far

All in `tests/spike_04.rs` unless stated.

| Claim | Evidence | Data |
|---|---|---|
| The engine follows the same bindings Word did | Filling the invoice layout with its own dataset part gives a document that the Spike 1 comparison finds **lossless** against the layout: 94 controls bound, 6 repeating sections, none unresolved | Layout's own |
| Several records give several rows, in order | Three lines: item numbers, descriptions and quantities appear in three rows in dataset order; two table rows more than the layout; grid columns and table count unchanged; no element lost | Synthetic |
| Empty is not missing | An empty description is shown empty and not reported. A missing one is reported with its XPath, shown empty, and the next record's value stays in its own row | Synthetic |
| An empty collection does not crash | No lines: no rows, and the document renders. The column headings are reported unresolved, because the layout binds them to columns of the first line record | Synthetic |
| Wrong dataset | A dataset of report 99000789 against the invoice layout is refused, naming both reports | Layout's own |
| Malformed or foreign XML | Refused with a reason (`dataset` unit tests) | Synthetic |
| Five nested repeating sections | The binding engine fills all five. WordCraft then loses the innermost, as in [Spike 1](spike-01-wordcraft.md#the-same-test-on-384-layouts): the preview of that report is wrong | Layout's own |
| The extension passes a dataset and reports problems | `extension/`: 5 tests | Synthetic |

**Not shown by any of this:** that the values match what Business Central prints, that a real
dataset has the columns the layout binds to, how amounts and dates are formatted in an export,
and how the result compares with a reference PDF. Section 6 of the spike (fidelity) has not
started.

## Performance

Release build, invoice layout, three lines (synthetic), two pages at 2 pixels per point, 12
font files. Three runs.

| Step | Time |
|---|---|
| Dataset parsing | 0.4 to 0.6 ms |
| Binding, including reading and rewriting the package | 26 to 33 ms |
| Reading the filled document, layout and drawing | 104 to 150 ms |
| Whole process, data preview | 0.15 to 0.19 s |
| Whole process, design preview | 0.13 to 0.15 s |

Peak memory 76 MB, against 75 MB for the design preview. Most of the binding time is the
inventory of the layout, which is made to find its dataset part; nothing was optimized. The
extension's own refresh time, from file change to pages on screen, was not measured.

## Known limits

- Report 1306 only was exercised. Report 99000789 shows the engine's limit.
- Pictures are not filled.
- Page breaks are WordCraft's ([Spike 2](spike-02-preview.md#test-b-compare-with-word)).
- A replaced font is now reported by `rdrs pages` and shown in the preview. Under WSL the
  extension supplies the common Office fonts, so the warning has not been seen for the invoice.
- The Data preview in the extension has been tested through its renderer module, not looked at
  inside VS Code.

## To finish the spike

1. Capture the dataset and the PDF of one posted invoice (three or more lines, VAT) in
   DEVSANDBOX, with the layout `1306-A-original-noext`.
2. Read that dataset. If it is a `ReportDataSet` export, write the mapping and record what it
   lacks.
3. Sanitize the dataset and commit it with a test of the values.
4. Compare the rendered pages with the PDF: values, line count and order, totals, page count,
   differences. Write the comparison report.
5. Record GO, CONDITIONAL GO or NO-GO.
