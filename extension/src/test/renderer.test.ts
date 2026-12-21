import * as assert from "node:assert";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { test } from "node:test";

import { previewHtml } from "../html";
import { findRdrs, renderPages } from "../renderer";

const repository = path.resolve(__dirname, "..", "..", "..");
const layout = path.join(repository, "tests", "fixtures", "bcapps", "StandardSalesInvoice.docx");

test("the pages of a layout are drawn as PNG files", async () => {
    const rdrs = findRdrs("", path.join(repository, "extension"), [repository]);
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
    const rdrs = findRdrs("", path.join(repository, "extension"), [repository]);
    await assert.rejects(renderPages(path.join(output, "missing.docx"), output, { rdrs, scale: 2 }), /missing\.docx/);
    fs.rmSync(output, { recursive: true, force: true });
});

test("the preview page allows only its own script, style and images", () => {
    const html = previewHtml("vscode-resource:", "abc");
    assert.match(html, /default-src 'none'; img-src vscode-resource: data:; style-src 'nonce-abc'; script-src 'nonce-abc';/);
    assert.strictEqual(html.match(/<script nonce="abc">/g)?.length, 1);
});
