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
| `SubcDispatchingList.docx` | `src/Apps/W1/Subcontracting/App/src/Manufacturing/` | `3c4f589b00a8360b4a1f00e21fbbdfe3b1c40379d150d4bb393b12540fe41fba` | The one layout of the 385 that carries its fonts inside itself: Calibri, Calibri Light, Arial and Times New Roman as six `word/fonts/*.odttf` parts. 4 MB |

They are layouts as Microsoft ships them: the dataset part holds field names as sample values,
and the only personal detail is a template path Microsoft published
(`word/_rels/settings.xml.rels` in the invoice).

## `devsandbox/`: a dataset captured from Business Central

`StandardSalesInvoice-103155.dataset.xml` (SHA-256 `af0d0952123430b9c40b7e425b1fc3f716f19d4b87c67880aa057faf92b1036c`) is the dataset of report 1306 for
posted sales invoice 103155 in the CRONUS NL demonstration company of a Business Central 29.1
sandbox, written by "Send to… XML Document" on 2026-12-21. Five invoice lines, one VAT amount
line, the company logo as base64.

It is the export with these values replaced, and nothing else changed:

| Where | Replaced by |
|---|---|
| `TenantEntraId`, `CompanyId`, every `systemId` attribute | The all-zero GUID |
| `UserName` | `user` |
| The salesperson's name (column `SalesPersonName`) | `Sales Person` |

The rest is Microsoft's demonstration data. The PDF Business Central made from the same
execution is not in the repository; the comparison with it is described in
`docs/spike-04-data-preview.md` and was made with the unsanitized export.

Tests must never write to these files. They read them into memory and write results under the
system temporary directory.
