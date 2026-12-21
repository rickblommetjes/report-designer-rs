import * as crypto from "node:crypto";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";

import { PreviewMessage, previewHtml } from "./html";
import { findRdrs, renderPages, wslOfficeFonts } from "./renderer";

const VIEW_TYPE = "reportDesigner.layoutPreview";
/** Pixels per point: sharp on a high-density display at 100% zoom. */
const SCALE = 2;

class LayoutDocument implements vscode.CustomDocument {
    constructor(readonly uri: vscode.Uri) {}
    dispose(): void {}
}

class LayoutPreviewProvider implements vscode.CustomReadonlyEditorProvider<LayoutDocument> {
    private renders = 0;

    constructor(private readonly context: vscode.ExtensionContext) {}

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
        let current: string | undefined;
        let queued = false;
        let running = false;

        const draw = async (): Promise<void> => {
            if (running) {
                queued = true;
                return;
            }
            running = true;
            post({ type: "busy" });
            // A new directory per render: the webview caches images by address.
            const output = path.join(directory, String(++this.renders));
            try {
                const result = await renderPages(await this.localPath(document.uri, directory), output, this.options());
                post({
                    type: "pages",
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
                post({ type: "error", message: error instanceof Error ? error.message : String(error) });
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
        const subscriptions = [
            watcher,
            watcher.onDidChange(changed),
            watcher.onDidCreate(changed),
            webview.onDidReceiveMessage((message: { type?: string }) => {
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
            subscriptions.forEach((subscription) => subscription.dispose());
            fs.rmSync(directory, { recursive: true, force: true });
        });

        webview.html = previewHtml(webview.cspSource, crypto.randomBytes(16).toString("base64"));
    }

    private options() {
        const configuration = vscode.workspace.getConfiguration("reportDesigner");
        const folders = (vscode.workspace.workspaceFolders ?? []).filter((f) => f.uri.scheme === "file").map((f) => f.uri.fsPath);
        const storage = this.context.globalStorageUri.fsPath;
        return {
            rdrs: findRdrs(configuration.get<string>("rdrsPath", ""), this.context.extensionPath, folders),
            scale: SCALE,
            fontDirectory: configuration.get<string>("fontDirectory", "") || wslOfficeFonts(path.join(storage, "fonts")),
        };
    }

    /** rdrs reads from disk. A layout that is not a local file is copied first. */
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
    context.subscriptions.push(
        vscode.window.registerCustomEditorProvider(VIEW_TYPE, new LayoutPreviewProvider(context), {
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
            await vscode.commands.executeCommand("vscode.openWith", target, VIEW_TYPE, vscode.ViewColumn.Beside);
        }),
    );
}

export function deactivate(): void {}
