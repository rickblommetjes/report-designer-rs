# Working in this repository

ReportDesignerRS is an experiment. Each spike answers one question with evidence. Read
[README.md](README.md) for what exists and [docs/](docs/) for what has been found.

## Principles

1. **Challenge assumptions before implementing.** Write down what you believe and how you would
   know it is wrong. Then check.
2. **Prefer evidence over speculation.** A claim in `docs/` names the test, command or source
   revision behind it. If something was not measured, say so.
3. **Keep to the current spike.** Do what the spike asks. Propose the rest as a next experiment;
   do not build it.
4. **Preserve original documents.** Never write to an input file. Tests read fixtures into
   memory and write under the system temporary directory.
5. **Never silently discard document structure.** If an operation loses markup, it must be
   detected and reported. A loss nobody reports is the failure this project exists to prevent.
6. **Prefer deterministic operations.** The same input gives the same output, byte for byte.
   An ambiguous target is an error, not a guess.
7. **Keep the Rust core independent** of VS Code and of any Business Central user interface.
8. **Establish correctness with tests.** Tests use real layouts. When the engine under
   evaluation loses something, a test asserts the loss, so the findings cannot drift from the
   code.
9. **Avoid dependencies and abstractions that are not needed yet.** One crate, one binary.
10. **No GUI, web front end or AI integration unless the current spike is about one.**
11. **Record findings and decisions.** Findings go in `docs/spike-NN-*.md`, decisions in
    `docs/decisions/` as numbered records.
12. **Do not claim compatibility without a passing real-document test.** A DOCX that opens is
    not a layout that renders. A synthetic fixture proves nothing about Business Central.

## Rules that follow from them

- **Only `src/engine.rs` may call WordCraft.** The inventory and comparison are the oracle and
  must not depend on the engine they judge
  ([ADR 0002](docs/decisions/0002-independent-oracle.md)).
- **WordCraft is pinned by revision** in `Cargo.toml`, and `engine::WORDCRAFT_REVISION` repeats
  it. Changing the revision means re-running the experiments and updating the findings in the
  same change ([ADR 0001](docs/decisions/0001-wordcraft-as-pinned-git-dependency.md)).
- **Do not copy source from WordCraft or craft-libs.** Depend on the crates. If copying ever
  becomes necessary, record the file, revision and license in `NOTICE` first.
- **Fixtures are public documents only**, with source, revision, license and checksum in
  `tests/fixtures/README.md`. No customer layouts and nothing with real Business Central data.
  `.gitignore` rejects `.docx` files outside `tests/fixtures/`.
- **A new comparison check states its class**: critical if Business Central needs the structure
  to bind data, fidelity otherwise.

## Commands

```sh
cargo build
cargo test
cargo clippy --all-targets
cargo fmt --check
(cd extension && npm run wasm && npm test)   # when the extension, `src/abi.rs` or what it calls changed
```

All four must be clean before a commit.

## Out of scope

A visual editor, anything in the VS Code extension beyond a read-only preview, an AI agent, an RDLC editor, an AL parser, Azure
integration, cloud services, a general report model, a plugin architecture. These are possible
directions, not current work.
