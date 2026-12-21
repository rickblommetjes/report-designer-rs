// The preview page. It is static: page images arrive by message, so a refresh keeps the scroll
// position.

export interface PageView {
    src: string;
    /** Size in points. */
    width: number;
    height: number;
}

export type PreviewMode = "design" | "data";

export type PreviewMessage =
    | { type: "pages"; pages: PageView[]; mode: PreviewMode; dataset?: string; notes: string[] }
    | { type: "error"; message: string; mode: PreviewMode; dataset?: string }
    | { type: "busy" };

/** What the preview page sends to the extension. */
export type PreviewRequest = { type: "ready" };

export function previewHtml(cspSource: string, nonce: string): string {
    return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src ${cspSource} data:; style-src 'nonce-${nonce}'; script-src 'nonce-${nonce}';">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>Report Layout Preview</title>
<style nonce="${nonce}">
    body { margin: 0; padding: 0; background: var(--vscode-editor-background, #1e1e1e); color: var(--vscode-foreground, #ccc); font-family: var(--vscode-font-family, sans-serif); font-size: var(--vscode-font-size, 13px); }
    #bar { position: sticky; top: 0; z-index: 1; display: flex; gap: 12px; align-items: center; padding: 2px 16px; font-size: 0.9em; background: var(--vscode-editorWidget-background, #252526); border-bottom: 1px solid var(--vscode-editorWidget-border, #454545); }
    #status { flex: 1; opacity: 0.85; }
    #dataset { opacity: 0.85; max-width: 22em; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    #notes { display: none; margin: 12px 16px 0; padding: 8px 16px; border: 1px solid var(--vscode-inputValidation-warningBorder, #b89500); background: var(--vscode-inputValidation-warningBackground, #352a05); }
    #notes p { margin: 4px 0; }
    select { background: var(--vscode-dropdown-background, #3c3c3c); color: var(--vscode-dropdown-foreground, #f0f0f0); border: 1px solid var(--vscode-dropdown-border, #3c3c3c); padding: 2px 4px; }
    #pages { display: flex; flex-direction: column; align-items: center; gap: 16px; padding: 16px; }
    #pages img { display: block; background: #fff; box-shadow: 0 1px 6px rgba(0, 0, 0, 0.45); max-width: none; }
    #pages.fit img { width: 100%; height: auto; }
    #error { display: none; margin: 16px; padding: 12px 16px; white-space: pre-wrap; border: 1px solid var(--vscode-inputValidation-errorBorder, #be1100); background: var(--vscode-inputValidation-errorBackground, #5a1d1d); }
    #note { padding: 0 16px 16px; text-align: center; opacity: 0.6; }
</style>
</head>
<body>
<div id="bar">
    <span id="status">Drawing the layout…</span>
    <span id="dataset"></span>
    <label for="zoom">Zoom</label>
    <select id="zoom">
        <option value="fit">Fit width</option>
        <option value="0.75">75%</option>
        <option value="1">100%</option>
        <option value="1.5">150%</option>
        <option value="2">200%</option>
    </select>
</div>
<div id="error" role="alert"></div>
<div id="notes" role="status"></div>
<div id="pages" class="fit"></div>
<div id="note"></div>
<script nonce="${nonce}">
(function () {
    const vscode = typeof acquireVsCodeApi === "function" ? acquireVsCodeApi() : undefined;
    const status = document.getElementById("status");
    const error = document.getElementById("error");
    const container = document.getElementById("pages");
    const zoom = document.getElementById("zoom");
    const dataset = document.getElementById("dataset");
    const notes = document.getElementById("notes");
    const note = document.getElementById("note");

    function describe(message) {
        const name = message.mode === "data" ? (message.dataset || "") : "";
        dataset.textContent = name;
        dataset.title = name;
        view = message.mode === "data" ? "Data" : "Design";
        note.textContent = message.mode === "data"
            ? "Data view: the layout filled with the chosen dataset by ReportDesignerRS. Business Central is the reference; page breaks are approximate."
            : "Design view: fields show their names. Page breaks are approximate.";
    }

    function send(message) { if (vscode) { vscode.postMessage(message); } }

    let pages = [];
    let view = "Design";
    const saved = vscode && vscode.getState();
    if (saved && saved.zoom) { zoom.value = saved.zoom; }

    function size() {
        const fit = zoom.value === "fit";
        container.classList.toggle("fit", fit);
        // A page is at most as wide as the paper at 133%, so "fit" does not blow up on a wide panel.
        for (const img of container.children) {
            const points = Number(img.dataset.width);
            img.style.width = fit ? "" : (points * 96 / 72 * Number(zoom.value)) + "px";
            img.style.maxWidth = fit ? (points * 96 / 72 * 1.33) + "px" : "none";
        }
    }

    function show() {
        container.replaceChildren(...pages.map((page, index) => {
            const img = document.createElement("img");
            img.src = page.src;
            img.alt = "Page " + (index + 1);
            img.dataset.width = page.width;
            return img;
        }));
        size();
    }

    zoom.addEventListener("change", () => { size(); if (vscode) { vscode.setState({ zoom: zoom.value }); } });

    window.addEventListener("message", (event) => {
        const message = event.data;
        if (message.type === "busy") {
            status.textContent = "Drawing the layout…";
        } else if (message.type === "pages") {
            pages = message.pages;
            describe(message);
            error.style.display = "none";
            notes.replaceChildren(...message.notes.map((text) => { const p = document.createElement("p"); p.textContent = text; return p; }));
            notes.style.display = message.notes.length > 0 ? "block" : "none";
            status.textContent = view + " · " + (pages.length === 1 ? "1 page" : pages.length + " pages");
            show();
        } else if (message.type === "error") {
            describe(message);
            notes.style.display = "none";
            status.textContent = "The layout could not be drawn";
            error.textContent = message.message;
            error.style.display = "block";
        }
    });

    send({ type: "ready" });
})();
</script>
</body>
</html>`;
}
