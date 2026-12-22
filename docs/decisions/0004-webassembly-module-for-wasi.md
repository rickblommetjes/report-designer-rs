# 0004: Ship the library as one WebAssembly module for WASI, behind a byte interface

Date: 2026-12-22. Status: accepted for Spike 6.

## Context

The extension started a native `rdrs` program ([Spike 3](../spike-03-viewer.md)). That needs
one binary per platform; only Linux x64 was ever released, and on Windows security software
blocked the unsigned program. The same code is to serve an editor later, which has to hold a
document, change it and get the result back.

Options for the target:

1. **`wasm32-wasip1`, exports called directly.**
2. `wasm32-unknown-unknown` with `wasm-bindgen`.
3. `wasm32-unknown-unknown` without it.

Options for the interface:

A. **One exported function over a frame of byte strings.**
B. One exported function per operation, with typed arguments.
C. JSON with documents encoded as text.

## Decision

Option 1 and option A.

The module exports `rdrs_alloc`, `rdrs_call` and `rdrs_free`. A request and an answer are a
list of byte strings; the first is JSON, the others are documents. The host supplies the 15
WASI functions the module imports: a clock, random numbers and a place for messages for real,
and "no such file descriptor" for everything that touches files.

The function behind `rdrs_call` is `abi::call`, compiled for every target.

## Reasons

- Option 2 needs a build tool in exactly the version the lock file names, and generated
  JavaScript. Option 3 builds, but the module is unusable as built: `getrandom` and WordCraft's
  use of `js-sys` make it import 8 `__wbindgen_*` functions that only that tool supplies. Option 1 has neither in its dependency tree; measured in
  Spike 6.
- WASI's interface is documented and stable. Supplying it is about 50 lines, with no dependency.
- A module that is given no file functions cannot read or write a file. That is principle 4,
  enforced by the host and not by care.
- With one function, an operation added later changes no export and no host code.
- Documents travel as bytes. Encoding a 40 MB set of fonts or a page image as text would copy
  and grow it.
- Because `abi::call` is ordinary Rust, `cargo test` covers the interface without a WebAssembly
  runtime, which would be a large dependency.

## Consequences

- The module has no installed fonts. The host chooses font files and hands them over; that
  choice is by file name and can miss a font. See [Spike 6](../spike-06-webassembly.md#fonts).
- A panic ends the instance. The host must start another and add the fonts again.
- Single-threaded, and about four times slower than native on the layout measured.
- The crate has `unsafe` code for the first time: the three exports.
- A host that is not JavaScript has to supply the same 15 functions, or use a WASI runtime.
- The native `rdrs` remains, for the command line and the experiments. Two ways to run the same
  code have to stay in agreement; the shared checksum in the two test suites checks one edit.
- When WordCraft is replaced, the imports may change. The list is in the findings so that a
  change is noticed.
