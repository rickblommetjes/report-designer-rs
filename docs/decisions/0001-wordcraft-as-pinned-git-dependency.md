# 0001: Consume WordCraft as a pinned git dependency behind one module

Date: 2026-12-21. Status: accepted for Spike 1.

## Context

WordCraft is an application workspace, not a published library. Its DOCX reader and writer are
the crate `wordcraft-docx`, which adapts `craft-docx` from a second repository, craft-libs.
Neither is on crates.io. We needed to run them against Business Central layouts.

Options:

1. **Depend on the crates by git revision.**
2. Fork WordCraft and build inside the fork.
3. Copy the DOCX crates into this repository.
4. Drive the `wordcraft-cli` binary as a subprocess.

## Decision

Option 1. `Cargo.toml` depends on `wordcraft-docx` and `wordcraft-doc` at revision
`8edd3f0ab674fb7fdb51c5b3a73d3677ceaaa3cb`. Only `src/engine.rs` uses them.

## Reasons

- It works: the two crates build as plain dependencies in 92 seconds with 76 crates, none of
  them UI, and compile for `wasm32-unknown-unknown`.
- Nothing is copied, so there is no third-party source to attribute or keep in sync.
- The revision makes every finding reproducible.
- A fork or a copy would be a commitment to maintain WordCraft's code before we know whether we
  want it.
- A subprocess would hide the document model, which the modification test needs.

## Update, Spike 2

The same approach holds for layout and rendering. `wordcraft-layout`, `wordcraft-render` and
`wordcraft-fonts` build as plain dependencies at the same revision, natively and for
`wasm32-unknown-unknown`. The tree is 174 crates and a clean debug build takes about five
minutes. `wordcraft-fonts` compiles OFL-licensed fonts into the binary.

## Consequences

- The first build needs network access to GitHub.
- There is no API stability. Moving the revision can break `engine.rs` and can change every
  result; the experiments must be re-run and the findings updated in the same change.
- WordCraft's `[patch.crates-io]` entries do not apply to us. The DOCX crates do not need them.
  The PDF crate does, so using `wordcraft-pdf` this way would need those patches repeated here.
  Untested.
- If we later need to change WordCraft's behavior, this decision has to be revisited: an
  upstream contribution first, a fork second.
