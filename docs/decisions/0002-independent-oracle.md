# 0002: Judge the engine with code that does not use the engine

Date: 2026-12-21. Status: accepted.

## Context

The spike asks what WordCraft preserves. WordCraft can itself read a DOCX and report its content
controls, so the cheapest check would load the original and the saved file with WordCraft and
compare the two models.

That check cannot see what WordCraft's reader does not model. Markup the reader drops is absent
from both models, and they compare equal.

## Decision

The inventory and comparison (`package`, `xml`, `inventory`, `compare`) read the ZIP and XML
directly with `zip` and `quick-xml`. They do not depend on WordCraft. Only `engine.rs` does.

## Reasons

- The losses this spike found are exactly the kind a model comparison hides: row alignment,
  cell spacing and a fifth-level repeating section are not in WordCraft's model after reading.
- The same oracle can judge any other engine, or a hand-edited file.
- It is the gate a future save path needs: compare before and after, refuse on a critical
  difference.

## Consequences

- About 2,300 lines of our own code to maintain, with their own blind spots. The comparison
  counts occurrences; it does not align two XML trees.
- The oracle needed two corrections during the spike, both found by running it on 384 layouts:
  it matched headers by part name although WordCraft renumbers them, and it could not read
  UTF-16 dataset parts. Results from a single fixture would have been wrong in both directions.
- The oracle encodes our belief about what Business Central needs. One rendering test agrees
  with it. It also missed a rule: it rated an external template reference as a note, and
  Business Central rejects the import.
