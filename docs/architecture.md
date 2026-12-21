# Architecture

This describes the harness of Spikes 1 to 5. It is not the architecture of a report designer; none has
been designed.

## Shape

One crate, `report-designer-rs`, with a library and one binary, `rdrs`.

```
                 layout.docx (never written)
                      |
        +-------------+--------------+
        |                            |
   engine.rs                    inventory.rs  <- package.rs, xml.rs
   WordCraft: read,                  |
   optionally edit, write            |
        |                            |
   output.docx ---------------> inventory.rs
                                     |
                                compare.rs -> checks, exit status
```

| Module | Responsibility | Depends on |
|---|---|---|
| `engine` | Run WordCraft: load a DOCX into its model, optionally set a paragraph's font size, write it back; lay a document out and draw a page as PNG | `wordcraft-docx`, `wordcraft-doc`, `wordcraft-layout`, `wordcraft-render`, `wordcraft-fonts` |
| `package` | Read the ZIP: parts, content types, relationships and what they resolve to | `zip`, `sha2` |
| `xml` | Parse a part into a small tree whose names follow namespaces, not prefixes | `quick-xml` |
| `inventory` | List custom XML parts, stories, content controls and bindings; raise warnings | `package`, `xml` |
| `compare` | Diff two inventories into named checks | `inventory` |
| `dataset` | Read a captured report dataset and describe its structure | `xml` |
| `markup` | An XML tree that writes back the bytes it read | `quick-xml` |
| `bind` | Fill a copy of a layout with a dataset, following each control's binding | `dataset`, `markup`, `package`, `inventory` |
| `edit` | Change a layout on its own XML: set a paragraph's font size; check a null edit | `markup`, `package`, `xml` |
| `importable` | Remove external template references, on request, and report them | `markup`, `package` |
| `bytediff` | List the bytes that differ between two packages, entry by entry | `package` |
| `main` | Command line: `inspect`, `roundtrip`, `modify`, `edit`, `importable`, `neutral`, `render`, `pages`, `dataset`, `fill`, `compare` | all of the above |

The VS Code extension in `extension/` is a separate TypeScript package. It runs `rdrs pages` as
a process and shows the images; it links no Rust code. See
[spike-03-viewer.md](spike-03-viewer.md).

## Rules

**The oracle is independent of the engine.** `package`, `xml`, `inventory` and `compare` never
call WordCraft. Neither do `dataset`, `markup`, `bind`, `edit` and `importable`: a layout is filled and edited
on its OOXML, and WordCraft only draws the result
([ADR 0003](decisions/0003-edit-the-original-ooxml.md), proposed). If WordCraft's reader misunderstands a structure, its writer will agree with it;
a check built on the same code would agree too. See
[ADR 0002](decisions/0002-independent-oracle.md).

**WordCraft sits behind one module.** `engine.rs` is about 100 lines and exposes functions that
take and return bytes. Replacing the engine, or adding a second one to compare, touches nothing
else. See [ADR 0001](decisions/0001-wordcraft-as-pinned-git-dependency.md).

**Bytes in, bytes out.** Only `main.rs` reads and writes documents, and it refuses to write to
its input. One library function reads files: `engine::load_fonts` loads a directory of fonts,
and WordCraft itself reads the fonts installed on the system.

## How the comparison decides

An inventory records, per layout:

- every part with its size and SHA-256
- every relationship, resolved to a part, and whether that part exists
- every custom XML part: root element, namespace, the report it belongs to, its `ds:itemID`
- every story (body, headers, footers, notes, glossary) with its role, text hash, and how often
  each element and each childless element-with-attributes occurs
- every content control: id, alias, tag, kind, level, parent, binding, canonical `w:sdtPr`, text
- for every binding, whether its XPath selects an element of the dataset part

Three choices keep the comparison from reporting differences that are not differences:

- **Names follow namespaces.** `w:sdt` is the element in the WordprocessingML namespace
  whatever prefix the writer used.
- **Stories are matched by role**, such as `section 1 header first`, because a writer may
  renumber `headerN.xml`.
- **Parts renamed with identical bytes** count as kept, and relationships are compared by what
  they point at, not by id.

Checks are critical when Business Central needs the structure to bind data, and fidelity
otherwise. The list is in [spike-01-wordcraft.md](spike-01-wordcraft.md#harness).

## Limits of this design

- It compares XML, not rendered output.
- Occurrence counts notice a lost or changed property, not a property that moved to another
  element of the same kind.
- The inventory holds each part in memory; parts over 64 MiB are refused.
- `modify` edits WordCraft's document model directly. It does not exercise WordCraft's command
  layer.
- `render` has no oracle. Nothing in the test suite checks that a rendered page looks right;
  the comparison with Word in Spike 2 was done by hand.
