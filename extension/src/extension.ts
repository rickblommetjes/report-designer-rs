import * as crypto from "node:crypto";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";

import { PreviewMessage, PreviewMode, PreviewRequest, previewHtml } from "./html";
import { Engine, fontFiles, previewNotes, renderPages } from "./renderer";

const VIEW_TYPE = "reportDesigner.layoutPreview";
/** Pixels per point: sharp on a high-density display at 100% zoom. */
const SCALE = 2;

class LayoutDocument implements vscode.CustomDocument {
    constructor(readonly uri: vscode.Uri) {}
    dispose(): void {}
}

/** What the editor title buttons can ask of an open preview. */
interface PreviewController {
    mode(): PreviewMode;
    setMode(mode: PreviewMode): void;
    chooseDataset(): Promise<void>;
    chooseZoom(): Promise<void>;
}

class LayoutPreviewProvider implements vscode.CustomReadonlyEditorProvider<LayoutDocument> {
    private renders = 0;
    /** The rdrs module, shared by every preview. */
    readonly engine: Engine;
    /** The font files found for a font directory setting. Looked up once: it reads directories. */
    private fonts: { configured: string; files: string[] } | undefined;
    private readonly previews = new Map<vscode.WebviewPanel, PreviewController>();
    /** The view the next preview to open starts in, when a command asked for one. */
    nextMode: PreviewMode | undefined;

    /** The preview that has the focus, if one has. */
    active(): PreviewController | undefined {
        for (const [panel, controller] of this.previews) {
            if (panel.active) {
                return controller;
            }
        }
        return undefined;
    }

    /** Tells the title bar which of "Show Data" and "Show Design" to offer. */
    private updateContext(): void {
        void vscode.commands.executeCommand("setContext", "reportDesigner.previewMode", this.active()?.mode());
    }

    constructor(private readonly context: vscode.ExtensionContext) {
        this.engine = new Engine(path.join(context.extensionPath, "bin", "rdrs.wasm"));
    }

    openCustomDocument(uri: vscode.Uri): LayoutDocument {
        return new LayoutDocument(uri);
    }

    async resolveCustomEditor(document: LayoutDocument, panel: vscode.WebviewPanel): Promise<void> {
        const storage = this.context.globalStorageUri.fsPath;
        const key = crypto.createHash("sha256").update(document.uri.toString()).digest("hex").slice(0, 16);
        const directory = path.join(storage, "pages", key);
        const webview = panel.webview;
        webview.options = { enableScripts: true, localResourceRoots: [vscode.Uri.file(directory)] };

        const post = (message: PreviewMessage) => void webview.postMessage(message);
        // The view of a layout is remembered: which dataset, and whether it is shown.
        const stateKey = `preview:${document.uri.toString()}`;
        const state = this.context.workspaceState.get<{ mode: PreviewMode; dataset?: string }>(stateKey) ?? { mode: "design" };
        const remember = () => void this.context.workspaceState.update(stateKey, state);
        // A preview opened to the side shows the other view: design left, data right.
        if (this.nextMode) {
            state.mode = this.nextMode;
            this.nextMode = undefined;
        }
        let datasetWatcher: vscode.Disposable | undefined;
        let current: string | undefined;
        let queued = false;
        let running = false;

        const draw = async (): Promise<void> => {
            if (running) {
                queued = true;
                return;
            }
            running = true;
            this.updateContext();
            post({ type: "busy" });
            // A new directory per render: the webview caches images by address.
            const output = path.join(directory, String(++this.renders));
            const dataset = state.mode === "data" ? state.dataset : undefined;
            const shown = { mode: state.mode, dataset: state.dataset && path.basename(state.dataset) };
            try {
                if (state.mode === "data" && !dataset) {
                    throw new Error("No dataset chosen. Use the \"Choose Dataset…\" button in the editor title bar to pick a report dataset (XML) exported from Business Central.");
                }
                const result = await renderPages(this.engine, await this.localPath(document.uri, directory), output, { ...this.options(), dataset });
                post({
                    type: "pages",
                    ...shown,
                    notes: previewNotes(result),
                    pages: result.pages.map((page) => ({
                        src: webview.asWebviewUri(vscode.Uri.file(page.path)).toString(),
                        width: page.width / result.scale,
                        height: page.height / result.scale,
                    })),
                });
                if (current) {
                    fs.rmSync(current, { recursive: true, force: true });
                }
                current = output;
            } catch (error) {
                post({ type: "error", ...shown, message: error instanceof Error ? error.message : String(error) });
            } finally {
                running = false;
                if (queued) {
                    queued = false;
                    void draw();
                }
            }
        };

        // Word and the AL compiler replace the file when they save; watch the name, not the file.
        const watcher = vscode.workspace.createFileSystemWatcher(
            new vscode.RelativePattern(vscode.Uri.joinPath(document.uri, ".."), path.posix.basename(document.uri.path)),
        );
        let timer: NodeJS.Timeout | undefined;
        const changed = () => {
            clearTimeout(timer);
            timer = setTimeout(() => void draw(), 300);
        };
        const watchDataset = () => {
            datasetWatcher?.dispose();
            datasetWatcher = undefined;
            if (state.dataset) {
                const file = vscode.Uri.file(state.dataset);
                const fileWatcher = vscode.workspace.createFileSystemWatcher(new vscode.RelativePattern(vscode.Uri.joinPath(file, ".."), path.basename(state.dataset)));
                datasetWatcher = vscode.Disposable.from(fileWatcher, fileWatcher.onDidChange(changed), fileWatcher.onDidCreate(changed));
            }
        };
        watchDataset();
        const chooseDataset = async () => {
            const picked = await vscode.window.showOpenDialog({
                title: "Choose a captured report dataset",
                canSelectMany: false,
                filters: { "Report dataset": ["xml"] },
                defaultUri: state.dataset ? vscode.Uri.file(state.dataset) : vscode.Uri.joinPath(document.uri, ".."),
            });
            if (picked?.[0]) {
                state.dataset = picked[0].fsPath;
                state.mode = "data";
                remember();
                watchDataset();
                void draw();
            }
        };
        const setMode = (mode: PreviewMode) => {
            state.mode = mode === "data" ? "data" : "design";
            remember();
            void draw();
        };
        const chooseZoom = async () => {
            const choices = [
                { label: "Fit width", zoom: "fit" },
                { label: "75%", zoom: "0.75" },
                { label: "100%", zoom: "1" },
                { label: "150%", zoom: "1.5" },
                { label: "200%", zoom: "2" },
            ];
            const picked = await vscode.window.showQuickPick(choices, { title: "Zoom the layout preview" });
            if (picked) {
                post({ type: "zoom", zoom: picked.zoom });
            }
        };
        this.previews.set(panel, { mode: () => state.mode, setMode, chooseDataset, chooseZoom });
        const subscriptions = [
            panel.onDidChangeViewState(() => this.updateContext()),
            watcher,
            watcher.onDidChange(changed),
            watcher.onDidCreate(changed),
            webview.onDidReceiveMessage((message: PreviewRequest) => {
                if (message.type === "ready") {
                    void draw();
                }
            }),
            vscode.workspace.onDidChangeConfiguration((event) => {
                if (event.affectsConfiguration("reportDesigner")) {
                    void draw();
                }
            }),
        ];
        panel.onDidDispose(() => {
            clearTimeout(timer);
            datasetWatcher?.dispose();
            this.previews.delete(panel);
            this.updateContext();
            subscriptions.forEach((subscription) => subscription.dispose());
            fs.rmSync(directory, { recursive: true, force: true });
        });

        webview.html = previewHtml(webview.cspSource, crypto.randomBytes(16).toString("base64"));
    }

    private options() {
        const configuration = vscode.workspace.getConfiguration("reportDesigner");
        const configured = configuration.get<string>("fontDirectory", "");
        if (this.fonts?.configured !== configured) {
            this.fonts = { configured, files: fontFiles(configured || undefined) };
        }
        this.engine.setFonts(this.fonts.files);
        return {
            scale: SCALE,
            rawHtml: !configuration.get<boolean>("experimental.formatHtml", true),
            markPictureFields: configuration.get<boolean>("markPictureFields", true),
        };
    }

    /** The module's thread reads from disk. A layout that is not a local file is copied first. */
    private async localPath(uri: vscode.Uri, directory: string): Promise<string> {
        if (uri.scheme === "file") {
            return uri.fsPath;
        }
        fs.mkdirSync(directory, { recursive: true });
        const copy = path.join(directory, "layout.docx");
        fs.writeFileSync(copy, await vscode.workspace.fs.readFile(uri));
        return copy;
    }
}

export function activate(context: vscode.ExtensionContext): void {
    const provider = new LayoutPreviewProvider(context);
    context.subscriptions.push(
        { dispose: () => provider.engine.dispose() },
        vscode.commands.registerCommand("reportDesigner.showData", () => provider.active()?.setMode("data")),
        vscode.commands.registerCommand("reportDesigner.showDesign", () => provider.active()?.setMode("design")),
        vscode.commands.registerCommand("reportDesigner.chooseDataset", () => provider.active()?.chooseDataset()),
        vscode.commands.registerCommand("reportDesigner.zoom", () => provider.active()?.chooseZoom()),
        vscode.window.registerCustomEditorProvider(VIEW_TYPE, provider, {
            webviewOptions: { retainContextWhenHidden: true },
            supportsMultipleEditorsPerDocument: true,
        }),
        vscode.commands.registerCommand("reportDesigner.openPreviewToSide", async (uri?: vscode.Uri) => {
            const input = vscode.window.tabGroups.activeTabGroup.activeTab?.input;
            const target = uri ?? (input instanceof vscode.TabInputCustom || input instanceof vscode.TabInputText ? input.uri : undefined);
            if (!target) {
                void vscode.window.showInformationMessage("Select a .docx report layout first.");
                return;
            }
            const current = provider.active()?.mode();
            provider.nextMode = current === "data" ? "design" : "data";
            await vscode.commands.executeCommand("vscode.openWith", target, VIEW_TYPE, vscode.ViewColumn.Beside);
        }),
    );
}

export function deactivate(): void {}
