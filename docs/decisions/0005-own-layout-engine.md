# 0005: Draw with our own engine on published crates; keep WordCraft as a reference

Date: 2026-12-22. Status: **proposed**. Decided as a direction by the repository owner; to be
accepted, narrowed or withdrawn on the evidence of Spike 7.

## Context

WordCraft is used for one thing that ships: laying a layout out and drawing it
([ADR 0003](0003-edit-the-original-ooxml.md)). Inspecting, comparing, filling and editing are
our own code. WordCraft is an application workspace with no release and no stable interface,
consumed at one pinned revision ([ADR 0001](0001-wordcraft-as-pinned-git-dependency.md)). The
code behind our preview is roughly 180,000 lines in two repositories: layout 57,000, document
model 34,000, `craft-docx` 50,000, `craft-wordmodel` 22,000, rendering 8,000, fonts 8,500.

Underneath it are published crates: `harfrust` (shaping), `skrifa` (font data), `vello_cpu`
(drawing), `unicode-linebreak`, `unicode-bidi`.

Options:

1. **Our own layout and drawing on those crates, for what Business Central layouts use.**
   WordCraft is read to learn how it solved a problem, and kept as a development-only
   comparison.
2. Copy WordCraft's layout and rendering crates into this repository and trim them. The
   licenses (MIT OR Apache-2.0) allow it with attribution.
3. Keep WordCraft as the pinned dependency.

## Decision

Option 1, as the direction to test.

- The wheels are the published crates. They are depended on, not rewritten.
- No source is copied from WordCraft or craft-libs. Reading it is allowed.
- `engine.rs` stays the one place that draws, and the interface it offers does not change, so
  the module and the extension are unaffected ([ADR 0004](0004-webassembly-module-for-wasi.md)).
- WordCraft stays in the tests as the comparison until our engine is at least as close to Word
  on the corpus.

## Reasons

- The edit and the preview read a layout through different code today, and a change WordCraft
  does not understand is saved correctly and previewed wrongly. One reader for both removes
  that.
- An editor needs to know where on the page a run or a field is. That has to come out of the
  layout, and WordCraft's does not expose it through an interface we can rely on.
- The scope is narrower than a word processor: the constructs of 385 known layouts.

## What is not known

- How large that scope is. It has not been measured. WordCraft reaches Word's line breaks on
  the invoice within 1 pt with 57,000 lines of layout; how many of them a Business Central
  layout needs is the question of Spike 7.
- Whether our own engine reaches that fidelity at all.

## Consequences if accepted

- Every difference from Word becomes ours to find and fix.
- The WordCraft dependency, its compiled-in fonts and their license texts leave what is shipped.
- `AGENTS.md`'s rule against copying WordCraft source stays as it is.
