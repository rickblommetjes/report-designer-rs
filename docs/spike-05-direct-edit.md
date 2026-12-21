# Spike 5: lossless, targeted OOXML editing

Status: **in progress**, 2026-12-21. The edit, the preservation checks, the import repair and
the corpus tests are done. The Business Central validation is not, so no recommendation is
made yet.

## Question

Can ReportDesignerRS change a Business Central Word layout by editing its own OOXML, so that
the saved layout differs from the original in the requested change and in nothing else, and
Business Central imports and renders it?

WordCraft renders. ReportDesignerRS edits the original OOXML.

## Results so far

| Section | Result |
|---|---|
| 1. Controlled formatting edit | Done. The edit adds 38 bytes to one part |
| 2. Structural preservation | Done. 33 of 34 entries byte-identical; one insertion in the other |
| 3. External template references | Done. A separate operation, exact on all 99 affected layouts |
| 4. Business Central validation | **Not executed yet** |
| 5. Preview agreement | Partly: the preview shows the edit; the comparison with a PDF of this layout waits for section 4 |
| 6. Preservation and robustness | Done. 384 of 384 layouts unchanged by a null edit |

## 1. The edit

`rdrs edit <layout> <output> --paragraph CustomerAddress1 --font-size 14`, in `src/edit.rs`.

- **Target:** the paragraph of `word/document.xml` whose visible text, trimmed, is exactly the
  given text. Found on a read-only parse of the part, without WordCraft. No match, or more
  than one, is an error.
- **Change:** every text run of that paragraph gets `w:sz` and `w:szCs` with the size in
  half-points. A run that has one of them gets a new value in place; a run that lacks one gets
  it inserted where the schema's order of `w:rPr` children puts it; a run without `w:rPr` gets
  one. Runs inside content controls, links and tracked insertions belong to the paragraph.
- **Not changed:** runs without text, the paragraph mark's own run properties, the properties
  of a content control around the text, styles.
- **How:** the part is read into `markup`, the tree of Spike 4 that keeps every tag and text
  as the bytes it read. Only the tags that change are rewritten. New markup uses the prefix
  the run is written with.
- A run that already has the size is left alone, so the edit applied twice gives the same
  bytes as applied once.

On the invoice layout: the paragraph is the first of the part and has one text run, inside a
bound plain-text control. The run had `<w:rPr><w:b /><w:bCs /></w:rPr>`.

```
paragraph 1 of word/document.xml: 1 text runs, 2 properties changed
  run 1 w:sz: (none) -> 28
  run 1 w:szCs: (none) -> 28
```

Whether "effective size 14 pt" holds was checked by markup (`w:sz` of the run) and in the
rendered preview. Nothing else in this layout overrides a run's own size.

## 2. Preservation

Two reports, both printed by `rdrs edit` and available from `rdrs compare` and
`rdrs compare --bytes`.

**Bytes.** Entries are compared by uncompressed content; the ZIP container is rewritten.

```
33 entries identical, 1 changed, 0 removed, 0 added
changed word/document.xml (96939 -> 96977 bytes, 1 hunks)
  @4466
    + <w:sz w:val="28"/><w:szCs w:val="28"/>
```

One insertion of 38 bytes. No other byte of the package's content differs: no tag, attribute,
namespace declaration or white space.

**Structure.** The comparison of Spike 1: ten of eleven checks pass. `markup-properties` fails,
as it must, and reports exactly `w:sz w:val="28"` and `w:szCs w:val="28"`, each once more than
before. All 108 controls, 102 bindings, 6 repeating sections, both custom XML parts and all 27
relationships are as they were.

For comparison, the same change through WordCraft in Spike 1 rewrote 20 entries, renamed 2 and
failed three fidelity checks with 141 differing property values.

Evidence: `the_edit_adds_two_properties_and_changes_no_other_byte`,
`the_edit_is_deterministic_and_applying_it_again_changes_nothing`,
`a_target_that_is_missing_or_ambiguous_is_refused` in `tests/spike_05.rs`.

## 3. External template references

Editing and repairing are separate operations.

- **Detection:** `rdrs inspect` reports `external-template` with the relationships part and the
  relationship id. `importable::external_templates` returns the same with the owning part.
- **Editing preserves them.** After the edit the invoice layout has the reference it had.
- **Repair on request:** `rdrs importable <layout> <output>` removes the relationship and the
  `w:attachedTemplate` element that uses it, and prints both as they were written. Nothing else
  changes. A layout without such a reference comes back byte for byte.
- **Independence:** edit then repair, and repair then edit, give packages with identical
  entries.

On the invoice layout:

```
removed from word/_rels/settings.xml.rels: <Relationship Id="rId1" Type="…/attachedTemplate" Target="file:///C:\Users\…\Simplified%20Sales%20Document.dotx" TargetMode="External"/>
removed from word/settings.xml: <w:attachedTemplate r:id="rId1"/>
```

On the corpus (not part of `cargo test`):

| | Layouts |
|---|---|
| With an external template reference | 99 |
| Two removals each, in `word/settings.xml` and its relationships part | 99 |
| Reference gone afterwards | 99 |
| Other entries changed, or other bytes in those two parts | 0 |
| Failed checks in the structural comparison | `relationships` only, in all 99: the removed relationship |
| Layouts without a reference that were changed | 0 of 285 |

Not known: whether Business Central's import refuses anything else. This operation removes
what was seen to be refused once.

Evidence: `an_edit_leaves_the_external_template_reference_alone`,
`the_import_repair_removes_the_template_reference_and_nothing_else`.

## 4. Business Central validation

**Not executed yet.** Prepared in `out/spike5/` (not committed), both from the fixture layout:

| File | Made by |
|---|---|
| `1306-original-importable.docx` | `rdrs importable` |
| `1306-edited-importable.docx` | `rdrs edit`, then `rdrs importable` |

To do in DEVSANDBOX: import both, print posted sales invoice 103155 with each to PDF, and
compare.

## 5. Preview agreement

- The data preview of the edited layout, with the captured dataset, fills 123 controls with
  none unresolved and shows the customer name at 14 pt
  (`the_edited_layout_fills_and_renders_like_the_original`).
- **Interim, not the test this section asks for:** that preview was compared with the PDF of
  Spike 4, which Business Central printed from a *different* file with the same intent, the
  layout WordCraft saved with the same size change. 100.0% of the ink within 0.5 pt in both
  directions, 90.3% on the same pixel: the same figures as in Spike 4. It suggests the two
  ways of making the change render alike. The comparison with a PDF of this layout follows
  section 4.
- Refresh on file change in VS Code was not tested in this spike. The extension is unchanged.

## 6. Preservation and robustness

### Test A: null edit

`rdrs neutral <layout>`: read the package, write it, and compare every entry's name, bytes and
compression; and read every XML and relationships part into the editing tree and write it
back.

| | |
|---|---|
| Layouts | 384 |
| Unchanged | 384 |
| With a problem | 0 |

UTF-16 parts, which some dataset parts are, are not read into the editing tree. They are kept
as bytes, and no edit touches them.

In the test suite for the two fixtures: `a_package_read_and_written_with_no_edit_keeps_every_byte`.

### Test B: targeted modification

Unit tests in `src/edit.rs`, on small synthetic markup. Each asserts the complete resulting
markup, so an unintended change anywhere fails the test.

| Case | Test |
|---|---|
| A single run, no run properties | `a_single_run_without_properties_gets_them` |
| Several runs; existing `w:sz`, existing `w:szCs`, neither; fonts, bold, colour, language, underline; odd spacing and quoting in tags; a run without text | `text_across_runs_with_mixed_formatting_keeps_every_other_property` |
| The text inside a bound content control | `text_inside_a_content_control_is_sized_and_the_control_is_untouched` |
| Applied twice; a half-point size | `the_same_edit_again_changes_nothing` |
| Missing target, ambiguous target, impossible size, broken XML | `a_missing_or_ambiguous_target_and_a_bad_size_are_errors` |
| Another prefix for the WordprocessingML namespace | `another_prefix_for_the_namespace_is_followed` |

## Limits

- **One edit.** Font size of a whole body paragraph. Headers and footers are not searched.
- **A size set by something other than the run is not handled**: a style, or `w:rPr` of the
  paragraph mark. The edit sets the size on the runs, which wins over a style.
- **The schema order is followed for `w:sz` and `w:szCs` only**, from a list of the `w:rPr`
  children of ECMA-376. An element not in the list counts as coming after them.
- **Tracked changes** (`w:rPrChange`) are not written. Word would record the change if the
  document tracks revisions.
- **The ZIP container is rewritten**: same entries, order and compression method, other
  compressed bytes and timestamps.

## Recommendation

**Open until section 4 is executed.** The spike's own rule: no full GO without a successful
Business Central rendering test.

What can be said now: the edit is exact on a genuine layout, unrelated OOXML is untouched down
to the byte, and the corpus survives a null edit. A decision record is drafted as proposed:
[ADR 0003](decisions/0003-edit-the-original-ooxml.md).
