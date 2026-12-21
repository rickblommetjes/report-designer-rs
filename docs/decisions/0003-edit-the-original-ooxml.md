# 0003: Edit the original OOXML; use WordCraft to render

Date: 2026-12-21. Status: **proposed**. To be accepted or withdrawn when Spike 5's
Business Central validation has been executed.

## Context

Spike 1: saving a layout through WordCraft keeps the report bindings on 381 of 384 layouts but
is never lossless. It drops formatting WordCraft's model lacks, renames parts, and on two
layouts silently loses a repeating section.

Spike 4 needed to change a copy of a layout without WordCraft and got a tree, `markup`, that
writes back the bytes it read.

Spike 5: a font-size change made on that tree adds 38 bytes to one part of the invoice layout
and changes nothing else. A null edit leaves all 384 corpus layouts byte-identical.

## Decision

Changes to a layout are made on its own OOXML, part by part, with `markup`. WordCraft is used
to lay out and draw, not to save.

- An edit rewrites the tags it changes and no others.
- An edit never repairs. Making a layout importable is a separate, explicit operation that
  reports what it removes.
- Every edit is checked with the structural comparison and the byte comparison before its
  result is offered.

## Reasons

- Preservation is by construction: what is not touched is not parsed into a model and written
  back, so it cannot be lost.
- The losses of Spike 1 are gaps in WordCraft's model. Each new Word feature a layout uses
  could add one. Editing the XML does not depend on closing them.
- The byte comparison makes the claim checkable for every single save.

## Consequences

- Each kind of edit has to be written against OOXML: where a property lives, in which order,
  what else refers to it. That is cheap for run and paragraph properties and expensive for
  structure, such as tables or moving a field. We take on that knowledge edit by edit.
- The edit and the preview read the document through different code. A change WordCraft does
  not understand will be saved correctly and previewed wrongly.
- WordCraft's writer, command layer and undo are not used.
- If Business Central does not accept or render the edited layout, this is withdrawn.
