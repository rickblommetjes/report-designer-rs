import * as assert from "node:assert";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { test } from "node:test";

import { previewHtml } from "../html";
import { findRdrs, previewNotes, renderPages } from "../renderer";

const repository = path.resolve(__dirname, "..", "..", "..");
// The debug build `cargo build` makes, so the tests run against the current source.
const rdrs = path.join(repository, "target", "debug", process.platform === "win32" ? "rdrs.exe" : "rdrs");
const layout = path.join(repository, "tests", "fixtures", "bcapps", "StandardSalesInvoice.docx");

test("the pages of a layout are drawn as PNG files", async () => {
    const output = fs.mkdtempSync(path.join(os.tmpdir(), "rdrs-ext-"));
    try {
        const result = await renderPages(layout, output, { rdrs, scale: 2 });
        assert.ok(result.pages.length >= 1);
        assert.deepStrictEqual([result.scale, result.pages[0].width, result.pages[0].height], [2, 1191, 1684]);
        for (const page of result.pages) {
            assert.strictEqual(fs.readFileSync(page.path).subarray(1, 4).toString(), "PNG");
        }
    } finally {
        fs.rmSync(output, { recursive: true, force: true });
    }
});

test("a missing program and an unreadable layout are reported as errors", async () => {
    const output = fs.mkdtempSync(path.join(os.tmpdir(), "rdrs-ext-"));
    await assert.rejects(renderPages(layout, output, { rdrs: path.join(output, "no-such-rdrs"), scale: 2 }), /was not found/);
    await assert.rejects(renderPages(path.join(output, "missing.docx"), output, { rdrs, scale: 2 }), /missing\.docx/);
    fs.rmSync(output, { recursive: true, force: true });
});

test("a layout is filled with a dataset before it is drawn", async () => {
    const output = fs.mkdtempSync(path.join(os.tmpdir(), "rdrs-ext-"));
    // SYNTHETIC: two columns of a header record, in the namespace of report 1306. Not a Business Central export.
    const dataset = path.join(output, "dataset.xml");
    fs.writeFileSync(
        dataset,
        '<NavWordReportXmlPart xmlns="urn:microsoft-dynamics-nav/reports/Standard_Sales_Invoice/1306/"><Header><DocumentNo>X1</DocumentNo><Line><ItemNo_Line>1</ItemNo_Line></Line><Line><ItemNo_Line>2</ItemNo_Line></Line></Header></NavWordReportXmlPart>',
    );
    try {
        const result = await renderPages(layout, output, { rdrs, scale: 1, dataset });
        assert.ok(result.binding);
        assert.strictEqual(result.binding.repeaters.find((r) => r.control === "#Nav: /Header/Line")?.records, 2);
        assert.ok(result.binding.unresolved.length > 50, "most columns are missing from this dataset");
        assert.ok(result.timingsMs.binding >= 0 && result.timingsMs.rendering > 0);
        const notes = previewNotes(result);
        assert.ok(notes.some((note) => /fields have no value in the dataset/.test(note)));
        assert.ok(notes.some((note) => /Not filled: .*CompanyPicture \(picture controls are not filled\)/.test(note)));

        fs.writeFileSync(dataset, "<Other/>");
        await assert.rejects(renderPages(layout, output, { rdrs, scale: 1, dataset }), /not a Business Central Word report dataset/);
    } finally {
        fs.rmSync(output, { recursive: true, force: true });
    }
});

test("rdrs is looked for in the setting, the extension, the workspace and then the PATH", () => {
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), "rdrs-ext-"));
    const name = path.basename(rdrs);
    assert.strictEqual(findRdrs("", directory, [directory]), name);
    fs.mkdirSync(path.join(directory, "target", "debug"), { recursive: true });
    fs.writeFileSync(path.join(directory, "target", "debug", name), "");
    assert.strictEqual(findRdrs("", directory, [directory]), path.join(directory, "target", "debug", name));
    assert.strictEqual(findRdrs(rdrs, directory, [directory]), rdrs);
    fs.rmSync(directory, { recursive: true, force: true });
});

test("the preview page allows only its own script, style and images", () => {
    const html = previewHtml("vscode-resource:", "abc");
    assert.match(html, /default-src 'none'; img-src vscode-resource: data:; style-src 'nonce-abc'; script-src 'nonce-abc';/);
    assert.strictEqual(html.match(/<script nonce="abc">/g)?.length, 1);
});
