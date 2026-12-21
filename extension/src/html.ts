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
    | { type: "zoom"; zoom: string }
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
    #notes { display: none; margin: 4px 16px 0; font-size: 0.85em; opacity: 0.75; }
    #notes summary { cursor: pointer; width: fit-content; }
    #notes p { margin: 4px 0 4px 16px; }
    #pages { display: flex; flex-direction: column; align-items: center; gap: 16px; padding: 16px; }
    #pages img { display: block; background: #fff; box-shadow: 0 1px 6px rgba(0, 0, 0, 0.45); max-width: none; }
    #pages.fit img { width: 100%; height: auto; }
    #error { display: none; margin: 16px; padding: 12px 16px; white-space: pre-wrap; border: 1px solid var(--vscode-inputValidation-errorBorder, #be1100); background: var(--vscode-inputValidation-errorBackground, #5a1d1d); }
    #note { padding: 0 16px 16px; text-align: center; opacity: 0.6; }
</style>
</head>
<body>
<div id="error" role="alert"></div>
<details id="notes"><summary></summary></details>
<div id="pages" class="fit"></div>
<div id="note"></div>
<script nonce="${nonce}">
(function () {
    const vscode = typeof acquireVsCodeApi === "function" ? acquireVsCodeApi() : undefined;
    const error = document.getElementById("error");
    const container = document.getElementById("pages");
    // "fit", or a factor such as "1.5". Set from the editor title bar.
    let zoom = "fit";
    const notes = document.getElementById("notes");
    const note = document.getElementById("note");

    function describe(message) {
        const pageCount = pages.length === 1 ? "1 page" : pages.length + " pages";
        note.textContent = message.mode === "data"
            ? "Data view · " + (message.dataset || "") + " · " + pageCount + ". Filled by ReportDesignerRS; Business Central is the reference, and page breaks are approximate."
            : "Design view · " + pageCount + ". Fields show their names. Page breaks are approximate.";
    }

    function send(message) { if (vscode) { vscode.postMessage(message); } }

    let pages = [];
    const saved = vscode && vscode.getState();
    if (saved && saved.zoom) { zoom = saved.zoom; }

    function size() {
        const fit = zoom === "fit";
        container.classList.toggle("fit", fit);
        // A page is at most as wide as the paper at 133%, so "fit" does not blow up on a wide panel.
        for (const img of container.children) {
            const points = Number(img.dataset.width);
            img.style.width = fit ? "" : (points * 96 / 72 * Number(zoom)) + "px";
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


    window.addEventListener("message", (event) => {
        const message = event.data;
        if (message.type === "zoom") {
            zoom = message.zoom;
            size();
            if (vscode) { vscode.setState({ zoom: zoom }); }
        } else if (message.type === "pages") {
            pages = message.pages;
            describe(message);
            error.style.display = "none";
            const summary = document.createElement("summary");
            summary.textContent = message.notes.length === 1 ? "1 note about this preview" : message.notes.length + " notes about this preview";
            notes.replaceChildren(summary, ...message.notes.map((text) => { const p = document.createElement("p"); p.textContent = text; return p; }));
            notes.style.display = message.notes.length > 0 ? "block" : "none";
            show();
        } else if (message.type === "error") {
            pages = [];
            show();
            note.textContent = "The layout could not be drawn.";
            notes.style.display = "none";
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
