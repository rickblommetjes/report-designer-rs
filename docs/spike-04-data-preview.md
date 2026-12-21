# Spike 4: data-driven layout preview

Status: complete, 2026-12-21, for one invoice on one page.

## Question

Can ReportDesignerRS fill a Business Central Word layout with a captured report dataset and
show a trustworthy preview of the result in VS Code? Business Central stays the reference.

## Answer

**GO** for a development preview of report 1306, within the limits below.

For one posted invoice with five lines, the preview holds the same words as the PDF
Business Central made from the same data, and puts every stroke of ink within half a point of
where Business Central put it.

- Every one of 163 words is the same, but for the page count field (see
  [Data correctness](#data-correctness)).
- Rasterized at 144 dpi, 100.0% of the reference's ink lies within 0.5 pt of the preview's, and
  the other way round. 90.3% falls on exactly the same pixel.
- That holds only with the layout's fonts. Without Calibri, 19.8% of the ink is within 0.5 pt,
  and the preview says which fonts it replaced.
- One page, no VAT at a rate above zero, and four of six repeating sections without records.
  Page breaks, the known pagination difference and nested repeaters were not exercised.

## Fixtures

| Fixture | What | In the repository |
|---|---|---|
| Layout | The layout the PDF was printed with: the invoice layout of Spike 1's Test C, with `CustomerAddress1` at 14 pt and the external template reference removed (`out/1306-C-fontsize14-noext.docx`) | No. It is derived from `tests/fixtures/bcapps/StandardSalesInvoice.docx`; the tests bind the dataset to that fixture |
| Dataset | "Send to… XML Document" of report 1306 for posted sales invoice 103155, CRONUS NL, Business Central 29.1 sandbox, 2026-12-21 14:41 | Sanitized: `tests/fixtures/devsandbox/StandardSalesInvoice-103155.dataset.xml` |
| Reference PDF | "Send to… PDF" of the same invoice, written by Aspose.Words for .NET 26.10 | No, as decided by the repository owner |
| Fonts | Calibri and Segoe UI of the Windows installation | No |

The invoice: customer and company address, header fields, five lines with different
quantities and amounts, one VAT amount line, a total, a company logo. One page.

Deviations from the spike's requirements, stated plainly:

- **The reference was printed with the modified layout, not the original.** The first address
  line is 14 pt in the PDF. That layout had also been saved through WordCraft. The comparison
  uses that same layout, so it is like for like, but it is not the original Microsoft layout.
- **VAT is 0% on every line**, so there is VAT information but no VAT amount.
- **Same execution** is taken on the word of the person who captured both; the XML states its
  time, the PDF does not.
- **Sanitized:** tenant, company and record identifiers, the user name and the salesperson's
  name are replaced in the committed dataset (`tests/fixtures/README.md`). The comparison with
  the PDF was made with the unsanitized export.

## What was built

```
dataset.xml ─ dataset::Dataset::parse ─┐
                                       ├─ bind::fill ─ filled DOCX (in memory) ─ engine::render_pages ─ PNG pages
layout.docx ───────────────────────────┘
```

| Module | Does | Uses WordCraft |
|---|---|---|
| `dataset` | Reads a dataset, names its report, describes data items, record counts and columns | No |
| `markup` | An XML tree that writes back the bytes it read, so a part changes only where it was changed | No |
| `bind` | Fills a copy of the layout: text of bound controls, pictures, one item per record in repeating sections | No |
| `engine` | Draws the filled copy; reports replaced fonts | Yes |

Commands: `rdrs dataset`, `rdrs fill`, and `rdrs pages --data`. The extension has editor title
buttons to switch between design and data, to open the other view to the side and to choose a
dataset, and redraws when the layout or
the dataset file changes. The layout file is never written; the filled document exists in
memory, or where `rdrs fill` is told to put it.

### The dataset Business Central exports

"Send to… XML Document" writes a `ReportDataSet`, not the XML part a Word layout binds to:

```xml
<ReportDataSet name="Standard Sales - Invoice" id="1306" language="nl-NL" formatRegion="nl-NL" wordMergeDataItem="Header">
  <BCReportInformation>…</BCReportInformation>
  <DataItems>
    <DataItem name="Header" tableId="112" systemId="…">
      <Columns><Column name="CompanyAddress1">CRONUS NL</Column>…</Columns>
      <DataItems><DataItem name="Line" …>…</DataItem>…</DataItems>
    </DataItem>
  </DataItems>
</ReportDataSet>
```

Observed in the one export:

- It maps onto the Word shape one to one: a `DataItem` becomes an element with its name, a
  `Column` a child element, nested `DataItems` nested elements. `BCReportInformation` already
  has the Word shape.
- **It does not name the layout namespace.** The report name is "Standard Sales - Invoice";
  the namespace of the layout says `Standard_Sales_Invoice`. The dataset is therefore matched
  to a layout by report id, and takes the layout's namespace.
- Every column the layout binds to is present where the data item has a record. The export has
  11 columns the layout of this fixture does not know, such as `QR_Code_Image`.
- **A data item without records is absent**, not empty: `ReportTotalsLine`, `VATClauseLine`,
  `LineFee`, `WorkDescriptionLines`, `PaymentReportingArgument`.
- Values are formatted text: `1.005,80`, `23-09-22`, `30 December 2021`. Nothing has to be
  formatted by the preview. Captions are columns too, in the language of the report run.
- A picture is a column holding base64; here a JPEG of 600 × 300 pixels.

`rdrs dataset` prints this structure with record counts, and for each column how often it is
present and how often empty. A column that is absent is *missing*; one that is present without
text is *empty*.

### Binding rules

- A control is bound by its `w:dataBinding` or `w15:dataBinding`: the XPath is evaluated with
  the control's own prefix mappings. Aliases and visible text are not used.
- The value becomes the text of the control's first text run, which keeps its formatting. Other
  text runs of the control are removed. A control without a run gets one, formatted from the
  control's `w:rPr`.
- A repeating section gets one copy of its item per record its XPath selects; none for none.
  Inside copy *n*, a binding written for the first record (`…/Line[1]/Qty[1]`) is read as
  `…/Line[n]/Qty[1]`. Sections inside sections work the same way, to eight levels.
- A picture control shows the picture of the dataset in place of the layout's placeholder, in a
  frame as large as fits the placeholder's frame with the picture's proportions. Each picture
  is added to the package as a part of its own, so every copy in a repeating section shows its
  own record's picture.
- **A binding that selects nothing is reported and the control is shown empty.** No other value
  is put in its place.
- A dataset for a report with another id is refused.

Reported and left as the layout has it: a picture control whose column is empty (what
Business Central draws then was not observed), and a value that is not a picture.

Reported and shown, but not as Business Central shows them:

- **HTML values (experimental).** A value that holds HTML is shown formatted, from the tags
  RDLC interprets: `b`, `i`, `u`, `s`, `br`, `p`, `div`, `h1` to `h6` (as bold), `ul`, `ol`,
  `li`; `span`, `a` and `font` are passed through. Only structure and emphasis are taken.
  Fonts, sizes, colours, alignment and every `style` attribute are ignored, so the layout's
  formatting decides. Other tags are dropped, their text kept, and their names reported.
  `rdrs … --raw-html` and the extension setting `reportDesigner.experimental.formatHtml` show
  the markup as text instead.

  This anticipates a feature. According to the repository owner, Word layouts do not format
  HTML today and Microsoft has announced the limited RDLC set for 2026 release wave 2 or 2027
  release wave 1. Neither that nor what Business Central prints now was checked here. The
  conversion was looked at on one label and compared with nothing.
- **`#BC:HideTableRowIfEmpty`.** Business Central takes a table row out when the control's
  content is empty. Here the row stays.

Not handled, and not reported: line breaks inside a value.

## Results

### Data correctness

By hand, with the unsanitized export: the words of the reference PDF (MuPDF text extraction)
against the words of the filled document's body, first-page header and first-page footer.

| | |
|---|---|
| Words in the reference PDF | 163 |
| Words in the filled document | 163 |
| Differences | One: the PDF says `1 / 1` where the filled document's markup says `1 / 2` |

That one is the page count field. The layout stores a stale result for it; the renderer
computes the field, and the drawn preview shows `1 / 1` like the PDF.

- 123 controls filled, among them the logo. None unresolved, none unsupported.
- Five line rows, in dataset order, with item number, description, date, quantity, unit, price,
  VAT % and amount as in the PDF.
- Customer and company address, header fields and the total `5.328,30` as in the PDF.
- Repeating sections without records leave no row, as in the PDF.

In the test suite, on the sanitized dataset:
`a_dataset_captured_from_business_central_fills_the_invoice` asserts these values. It cannot
assert agreement with the PDF, which is not in the repository.

### Visual fidelity

Reference: the PDF rasterized by MuPDF at 2 pixels per point. Preview: `rdrs pages --data` at
the same scale, with Calibri. Both thresholded to ink and no ink. The three images are in
`out/spike4/comparison/`, which is not committed.

| | With Calibri | Without (DejaVu Sans) |
|---|---|---|
| Pages | 1, reference 1 | 1 |
| Reference ink within 0.5 pt of preview ink | 100.0% | 19.8% |
| Preview ink within 0.5 pt of reference ink | 100.0% | 15.2% |
| Ink on exactly the same pixel | 90.3% | not measured |
| Fonts reported as replaced | none | Calibri, Calibri Light |

Observed differences, with Calibri:

| Difference | Cause |
|---|---|
| "ti" in "Description" and "Quantity" is drawn as a ligature | WordCraft applies the font's standard ligatures; Aspose does not. The words are a fraction of a point narrower |
| Anti-aliasing at glyph edges | Two rasterizers. This is the 9.7% not on the same pixel |

Nothing else differs: no clipped text, no missing or doubled content, no shifted block.

Before pictures were filled, the whole body sat 17.5 pt lower than in the reference, because
the layout's square logo placeholder made the header taller than the logo does. Filling the
picture and sizing its frame removed the difference. The sizing rule was inferred from this one
logo.

### Earlier evidence, still valid

In `tests/spike_04.rs`, on the layout's own dataset part and on synthetic variations of it.
Synthetic data shows that the mechanism works and nothing about Business Central.

| Claim | Evidence | Data |
|---|---|---|
| The engine follows the same bindings Word did | Filling the invoice layout with its own dataset part gives a document the Spike 1 comparison finds lossless against the layout | Layout's own |
| Empty is not missing | An empty description is shown empty and not reported; a missing one is reported with its XPath, and the next record's value stays in its own row | Synthetic |
| No records at all | No rows, and the document renders. The column headings are then unresolved, because the layout binds them to columns of the first line record | Synthetic |
| Wrong dataset | A dataset of report 99000789 is refused for the invoice layout, naming both reports | Layout's own |
| Malformed XML, foreign XML, an export without names | Refused with a reason (`dataset` unit tests) | Synthetic |
| Five nested repeating sections | The binding engine fills all five. WordCraft then loses the innermost, as in [Spike 1](spike-01-wordcraft.md#the-same-test-on-384-layouts): a preview of that report is wrong | Layout's own |
| The extension passes a dataset on and reports problems | `extension/`: 5 tests | Synthetic |

## Performance

Release build, the captured dataset (79 KB), one page at 2 pixels per point, 12 font files.
Three runs each.

| Step | Data preview | Design preview |
|---|---|---|
| Dataset parsing | 0.7 to 1.0 ms | |
| Binding, including reading and rewriting the package | 25 to 29 ms | |
| Reading the document, layout and drawing | 66 to 72 ms | 105 to 109 ms |
| Whole process | 0.11 s | 0.12 to 0.13 s |
| Peak memory | 76 MB | 75 MB |

The data preview draws one page where the design preview draws two, which is why it is not
slower. Most of the binding time is the inventory of the layout, made to find its dataset
part; nothing was optimized. The time from a file change to pages on screen in VS Code was not
measured.

## Known limits

- **One invoice, one page.** No page break was rendered. WordCraft paginated the design view of
  this layout differently from Word ([Spike 2](spike-02-preview.md#test-b-compare-with-word));
  whether that shows with data is unknown.
- **One report.** Report 99000789 with its nested repeaters previews wrongly.
- **Fonts.** Without the layout's fonts the preview is not usable for judging layout. It says
  so. Under WSL the extension supplies the common Office fonts.
- **Pictures:** compared with Business Central for one picture, outside a repeating section.
  The frame rule is inferred.
- **HTML values** are formatted by our own rules, and **rows hidden when empty** are kept.
  Neither was compared with Business Central; the row hiding is described here from its tag, not from an
  observation.
- **Empty repeating sections** were compared with Business Central (four of them). Empty
  picture columns and missing columns were not.
- **Ligatures** differ from Business Central.
- **The Data view in the extension** was seen working in VS Code under WSL by the repository
  owner, with the captured dataset and with a synthetic one: pages, the logo, the notes about
  an unresolved field and unfilled pictures, and the title bar buttons. Redrawing on a file
  change was not reported on.

### A second report, looked at after the spike

Report 69650, a product label from an extension, with its dataset: 94 controls filled, two
repeating sections of pictures inside a repeating section. Not committed; it is not a public
document. No Business Central PDF of it was available, so nothing was compared.

It showed three things report 1306 does not have: pictures inside repeating sections, which
were not filled at first and now are; HTML values, now formatted as an experiment; and rows
to hide when empty, which are reported and not implemented. What Business Central does with either
was not observed.

## Recommendation

**GO: the invoice is populated correctly, the repeater works, and the visual differences are
understood and acceptable for a development preview.**

- Data correctness, the mandatory part, holds word for word on a real export.
- Fidelity is far better than a development preview needs, when the fonts are there.
- The binding engine is about 550 lines on the layout's own XML and needs nothing from WordCraft.
- It is fast enough to redraw on every save.

What this GO does not cover, and what the next experiment should take on:

1. A multi-page invoice, where pagination can differ.
2. An invoice with VAT clauses, fees or a work description, so the other repeating sections
   have records.
3. A second report.

## Next experiment

**Spike 5: the same comparison on an invoice that breaks across pages and fills the other
repeating sections**, printed with the original layout. It tests the one known weakness of the
renderer, pagination, with data.

Not started.
