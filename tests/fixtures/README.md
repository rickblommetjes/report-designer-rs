# Test fixtures

Every document here is public and contains placeholder data only. Customer layouts and
documents with real Business Central data do not belong in this repository; `.gitignore`
rejects `.docx` files outside this directory.

## `bcapps/`: genuine Business Central layouts

Unmodified Word report layouts from [microsoft/BCApps](https://github.com/microsoft/BCApps),
commit `e80f38597c8a66c16365d8d0070b836727089cee`, Copyright (c) Microsoft Corporation,
MIT License ([bcapps/LICENSE](bcapps/LICENSE)).

| File | Source path | SHA-256 | Why it is here |
|---|---|---|---|
| `StandardSalesInvoice.docx` | `src/Layers/W1/BaseApp/Sales/History/` | `8c18074e732f25e8d629a3b82447d029055fe3be2887954970c485f94c95f640` | Primary fixture: report 1306, 80 content controls in the body, headers, footers, pictures, six repeating sections |
| `SubcontractorDispatchListBody.docx` | `src/Layers/W1/BaseApp/Manufacturing/Reports/` | `2af2f9f6b9bd719c326331993e511cce2bbd9aeeb4caf566069e75dc8b15b045` | Report 99000789: repeating sections nested five deep and UTF-16 dataset parts. WordCraft loses the innermost section |

They are layouts as Microsoft ships them: the dataset part holds field names as sample values,
and the only personal detail is a template path Microsoft published
(`word/_rels/settings.xml.rels` in the invoice).

Tests must never write to these files. They read them into memory and write results under the
system temporary directory.
