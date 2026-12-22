import * as assert from "node:assert";
import * as crypto from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { test } from "node:test";

import { previewHtml } from "../html";
import { Rdrs } from "../rdrs";
import { Engine, fontFiles, previewNotes, renderPages } from "../renderer";

const repository = path.resolve(__dirname, "..", "..", "..");
// What `cargo build --lib --release --target wasm32-wasip1` makes, so the tests run against the current source.
const wasm = path.join(repository, "target", "wasm32-wasip1", "release", "report_designer_rs.wasm");
const layout = path.join(repository, "tests", "fixtures", "bcapps", "StandardSalesInvoice.docx");
const temporary = () => fs.mkdtempSync(path.join(os.tmpdir(), "rdrs-ext-"));

test("the pages of a layout are drawn as PNG files", async () => {
    const output = temporary();
    const engine = new Engine(wasm);
    try {
        const result = await renderPages(engine, layout, output, { scale: 2 });
        assert.ok(result.pages.length >= 1);
        assert.deepStrictEqual([result.scale, result.pages[0].width, result.pages[0].height], [2, 1191, 1684]);
        for (const page of result.pages) {
            assert.strictEqual(fs.readFileSync(page.path).subarray(1, 4).toString(), "PNG");
        }
        // Without fonts from the host the module has only the families compiled into it.
        assert.ok(result.substitutedFonts.some((font) => font.requested === "Calibri"));

        const again = await renderPages(engine, layout, path.join(output, "again"), { scale: 2 });
        assert.ok(fs.readFileSync(again.pages[0].path).equals(fs.readFileSync(result.pages[0].path)), "drawing is deterministic");
    } finally {
        engine.dispose();
        fs.rmSync(output, { recursive: true, force: true });
    }
});

test("a missing module and an unreadable layout are reported as errors", async () => {
    const output = temporary();
    const missing = new Engine(path.join(output, "no-such.wasm"));
    const engine = new Engine(wasm);
    try {
        await assert.rejects(renderPages(missing, layout, output, { scale: 2 }), /was not found/);
        await assert.rejects(renderPages(engine, path.join(output, "missing.docx"), output, { scale: 2 }), /missing\.docx/);
        fs.writeFileSync(path.join(output, "not-a-layout.docx"), "plain text");
        await assert.rejects(renderPages(engine, path.join(output, "not-a-layout.docx"), output, { scale: 2 }), /./);
        // An error is an answer: the same module goes on working.
        assert.ok((await renderPages(engine, layout, output, { scale: 1 })).pages.length >= 1);
    } finally {
        missing.dispose();
        engine.dispose();
        fs.rmSync(output, { recursive: true, force: true });
    }
});

test("a layout is filled with a dataset before it is drawn", async () => {
    const output = temporary();
    const engine = new Engine(wasm);
    // SYNTHETIC: two columns of a header record, in the namespace of report 1306. Not a Business Central export.
    const dataset = path.join(output, "dataset.xml");
    fs.writeFileSync(
        dataset,
        '<NavWordReportXmlPart xmlns="urn:microsoft-dynamics-nav/reports/Standard_Sales_Invoice/1306/"><Header><DocumentNo>X1</DocumentNo><Line><ItemNo_Line>1</ItemNo_Line></Line><Line><ItemNo_Line>2</ItemNo_Line></Line></Header></NavWordReportXmlPart>',
    );
    try {
        const result = await renderPages(engine, layout, output, { scale: 1, dataset });
        assert.ok(result.binding);
        assert.strictEqual(result.binding.repeaters.find((r) => r.control === "#Nav: /Header/Line")?.records, 2);
        assert.ok(result.binding.unresolved.length > 50, "most columns are missing from this dataset");
        assert.ok(result.timingsMs.binding >= 0 && result.timingsMs.rendering > 0);
        const notes = previewNotes(result);
        assert.ok(notes.some((note) => /fields have no value in the dataset and are shown empty/.test(note)));

        fs.writeFileSync(dataset, "<Other/>");
        await assert.rejects(renderPages(engine, layout, output, { scale: 1, dataset }), /not a Business Central report dataset/);
    } finally {
        engine.dispose();
        fs.rmSync(output, { recursive: true, force: true });
    }
});

test("an edit made in the module is the one the native library makes, and the original is not written", async () => {
    const rdrs = await Rdrs.load(fs.readFileSync(wasm));
    const original = fs.readFileSync(layout);
    const before = Buffer.from(original);
    type Edit = { edit: { changes: unknown[] }; comparison: { report_structures_preserved: boolean }; bytes: { changed: { name: string; hunks: unknown[] }[] } };

    const { result, parts } = rdrs.call<Edit>({ op: "edit", paragraph: "CustomerAddress1", font_size: 14 }, [original]);
    assert.strictEqual(result.edit.changes.length, 2);
    assert.ok(result.comparison.report_structures_preserved);
    assert.deepStrictEqual(
        result.bytes.changed.map((entry) => [entry.name, entry.hunks]),
        [["word/document.xml", [{ offset: 4466, removed: "", added: '<w:sz w:val="28"/><w:szCs w:val="28"/>' }]]],
    );
    // EDITED_SHA256 of tests/spike_06.rs: the module writes the bytes the native library writes.
    assert.strictEqual(crypto.createHash("sha256").update(parts[0]).digest("hex"), "52523b64f3ae5f7e6fd60a3c1ba6cf79e88ea9baf2587ce2aabc0ba63cbae1c1");
    assert.ok(original.equals(before), "the module does not write to what it is given");

    // A refusal is an answer, and the module goes on working after it.
    assert.throws(() => rdrs.call({ op: "edit", paragraph: "no such paragraph", font_size: 14 }, [original]), /0 paragraphs have the text/);
    assert.throws(() => rdrs.call({ op: "inspect", extra: 1 }, [original]), /not understood/);
    assert.throws(() => rdrs.call({ op: "inspect" }, []), /expected a layout, got 0/);
    const inventory = rdrs.call<{ summary: { business_central_layout: boolean } }>({ op: "inspect" }, [original]).result;
    assert.ok(inventory.summary.business_central_layout);
    assert.deepStrictEqual(rdrs.call<{ problems: string[] }>({ op: "neutral" }, [original]).result.problems, []);
    assert.ok(!rdrs.stopped);
});

test("a layout is drawn with the fonts embedded in it, and the next layout is not", async () => {
    const output = temporary();
    const engine = new Engine(wasm);
    const embedding = path.join(repository, "tests", "fixtures", "bcapps", "SubcDispatchingList.docx");
    try {
        // The module has no fonts but its own four families, so every embedded font is needed.
        const result = await renderPages(engine, embedding, output, { scale: 1 });
        assert.deepStrictEqual(
            result.embeddedFonts.map((font) => [font.family, font.style, font.used]),
            [
                ["Calibri", "regular", true],
                ["Times New Roman", "regular", true],
                ["Times New Roman", "bold", true],
                ["Arial", "regular", true],
                ["Arial", "bold", true],
                ["Calibri Light", "regular", true],
            ],
        );
        assert.deepStrictEqual(result.fontProblems, []);
        assert.deepStrictEqual(result.substitutedFonts, []);
        assert.ok(previewNotes(result).includes("Drawn with fonts embedded in the layout: Calibri, Times New Roman, Arial, Calibri Light."));

        // The invoice asks for Calibri too and does not carry it: it must not get the other layout's.
        const invoice = await renderPages(engine, layout, output, { scale: 1 });
        assert.ok(invoice.substitutedFonts.some((font) => font.requested === "Calibri"));
        assert.deepStrictEqual(invoice.embeddedFonts, []);
    } finally {
        engine.dispose();
        fs.rmSync(output, { recursive: true, force: true });
    }
});

test("the design view shows picture fields as boxes when asked, and the data view never does", async () => {
    const output = temporary();
    const engine = new Engine(wasm);
    const dataset = path.join(repository, "tests", "fixtures", "devsandbox", "StandardSalesInvoice-103155.dataset.xml");
    try {
        const plain = await renderPages(engine, layout, path.join(output, "plain"), { scale: 1 });
        const marked = await renderPages(engine, layout, path.join(output, "marked"), { scale: 1, markPictureFields: true });
        assert.strictEqual(plain.pictureFields, undefined);
        assert.deepStrictEqual(marked.pictureFields, { marked: 2, skipped: [] });
        assert.ok(previewNotes(marked).includes("2 picture fields are shown as crossed boxes in place of their placeholder. Setting: reportDesigner.markPictureFields."));
        // The engine decoded the box: a picture it cannot read is drawn like the layout's own unreadable placeholder.
        const differs = marked.pages.some((page, index) => !fs.readFileSync(page.path).equals(fs.readFileSync(plain.pages[index].path)));
        assert.ok(differs && marked.pages.length === plain.pages.length);

        const data = await renderPages(engine, layout, path.join(output, "data"), { scale: 1, dataset, markPictureFields: true });
        assert.strictEqual(data.pictureFields, undefined);
    } finally {
        engine.dispose();
        fs.rmSync(output, { recursive: true, force: true });
    }
});

test("a missing barcode font is named as one, apart from the other fonts", () => {
    const notes = previewNotes({
        scale: 1,
        pages: [],
        substitutedFonts: [
            { requested: "Calibri", used: "Source Sans 3" },
            { requested: "IDAutomationHC39M", used: "Source Sans 3" },
            { requested: "IDAutomation2D", used: "Source Sans 3" },
        ],
        embeddedFonts: [],
        fontProblems: ["Test Sans bold: word/fonts/font2.ttf is not in the package"],
        timingsMs: {},
    });
    assert.deepStrictEqual(notes, [
        "Fonts not available: Calibri (drawn with Source Sans 3). Line and page breaks will differ from Business Central.",
        "Barcode fonts not available: IDAutomationHC39M, IDAutomation2D. Where Business Central online prints a barcode, the preview shows its encoded text. Install the font, or embed it in the layout, to see the barcode.",
        "A font embedded in the layout could not be read and is not used: Test Sans bold: word/fonts/font2.ttf is not in the package",
    ]);
});

/**
 * SYNTHETIC: a module with the exports of rdrs whose `rdrs_call` is the one instruction
 * `unreachable`, which is how a Rust panic ends in WebAssembly. No request makes the real module
 * panic on purpose.
 */
function panickingModule(): Uint8Array<ArrayBuffer> {
    const name = (text: string) => [text.length, ...Buffer.from(text)];
    const section = (id: number, content: number[]) => [id, content.length, ...content];
    return Uint8Array.from([
        ...[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00],
        // Types: (i32) -> i32, (i32, i32) -> i64, (i32, i32) -> nothing.
        ...section(1, [3, 0x60, 1, 0x7f, 1, 0x7f, 0x60, 2, 0x7f, 0x7f, 1, 0x7e, 0x60, 2, 0x7f, 0x7f, 0]),
        ...section(3, [3, 0, 1, 2]),
        ...section(5, [1, 0, 1]),
        ...section(7, [4, ...name("memory"), 2, 0, ...name("rdrs_alloc"), 0, 0, ...name("rdrs_call"), 0, 1, ...name("rdrs_free"), 0, 2]),
        // Bodies: return 0; unreachable; return.
        ...section(10, [3, 4, 0, 0x41, 0, 0x0b, 3, 0, 0x00, 0x0b, 2, 0, 0x0b]),
    ]);
}

test("after a panic an instance refuses further calls, and the engine starts a new one", async () => {
    const rdrs = await Rdrs.load(panickingModule());
    assert.throws(() => rdrs.call({ op: "inspect" }), /the module stopped: unreachable/);
    assert.ok(rdrs.stopped);
    assert.throws(() => rdrs.call({ op: "inspect" }), /the module stopped earlier/);

    const directory = temporary();
    const file = path.join(directory, "panics.wasm");
    fs.writeFileSync(file, panickingModule());
    const engine = new Engine(file);
    try {
        await assert.rejects(engine.call({ op: "inspect" }, []), /the module stopped: unreachable/);
        // Not "stopped earlier": the call went to a new instance.
        await assert.rejects(engine.call({ op: "inspect" }, []), /the module stopped: unreachable/);
    } finally {
        engine.dispose();
        fs.rmSync(directory, { recursive: true, force: true });
    }
});

test("the fonts handed to the module are those of the configured directory, or the Office fonts installed", () => {
    const directory = temporary();
    try {
        fs.mkdirSync(path.join(directory, "truetype", "msttcorefonts"), { recursive: true });
        for (const file of ["Calibri.TTF", "IDAutomationHC39M.ttf", "notes.txt", "Zapfino.ttf", "truetype/msttcorefonts/arialbd.ttf", "truetype/calibri.ttf"]) {
            fs.writeFileSync(path.join(directory, file), "");
        }
        const names = (files: string[]) => files.map((file) => path.relative(directory, file));
        // A file found twice is taken once; a font Office does not ask for is left where it is.
        assert.deepStrictEqual(names(fontFiles(undefined, [directory, path.join(directory, "missing")])), ["Calibri.TTF", "IDAutomationHC39M.ttf", path.join("truetype", "msttcorefonts", "arialbd.ttf")]);
        assert.deepStrictEqual(names(fontFiles(directory)), ["Calibri.TTF", "IDAutomationHC39M.ttf", "Zapfino.ttf"]);
        assert.deepStrictEqual(fontFiles(path.join(directory, "missing")), []);
    } finally {
        fs.rmSync(directory, { recursive: true, force: true });
    }
});

test("the preview page allows only its own script, style and images", () => {
    const html = previewHtml("vscode-resource:", "abc");
    assert.match(html, /default-src 'none'; img-src vscode-resource: data:; style-src 'nonce-abc'; script-src 'nonce-abc';/);
    assert.strictEqual(html.match(/<script nonce="abc">/g)?.length, 1);
});
