// Draws the pages of a layout with the rdrs WebAssembly module. Nothing here depends on VS Code.

import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { Worker } from "node:worker_threads";

import type { Answer } from "./rdrs";
import type { Job, Outcome } from "./worker";

export interface PageFile {
    /** Absolute path of the PNG. */
    path: string;
    /** Size in pixels. */
    width: number;
    height: number;
}

export interface BindingIssue {
    part: string;
    control: string;
    xpath: string;
    reason: string;
}

/** What filling the layout with a dataset did. */
export interface Binding {
    bound: number;
    repeaters: { part: string; control: string; xpath: string; records: number }[];
    unresolved: BindingIssue[];
    unsupported: BindingIssue[];
    html_formatted: number;
    html_ignored_tags: string[];
}

export interface RenderResult {
    /** Pixels per point the pages were drawn at. */
    scale: number;
    pages: PageFile[];
    /** Fonts the layout asks for that were replaced. */
    substitutedFonts: { requested: string; used: string }[];
    /** Fonts the layout carries inside itself, and whether each was drawn with. */
    embeddedFonts: { family: string; style: string; part: string; used: boolean }[];
    /** Embedded fonts that could not be read, each with the reason. */
    fontProblems: string[];
    /** Picture fields shown as boxes, when that was asked for and no dataset was used. */
    pictureFields?: { marked: number; skipped: string[] };
    /** Present when a dataset was used. */
    binding?: Binding;
    timingsMs: Record<string, number>;
}

export interface RenderOptions {
    scale: number;
    /** A captured report dataset to fill the layout with. */
    dataset?: string;
    /** Show a value that holds HTML as its markup instead of formatting it. */
    rawHtml?: boolean;
    /** Without a dataset: show every picture field as a box, whatever its placeholder is. */
    markPictureFields?: boolean;
}

const TIMEOUT_MS = 120_000;

/**
 * The rdrs module on a thread of its own. The thread is started by the first call and replaced
 * when the module panics, when a call takes too long, or when the fonts change: fonts can be
 * added to a module but not taken away.
 */
export class Engine {
    private worker: Worker | undefined;
    private fonts: string[] = [];
    private fontsAdded: Promise<unknown> = Promise.resolve();
    private jobs = 0;
    /** Calls are carried out one after the other; this is the last of them. */
    private last: Promise<unknown> = Promise.resolve();
    /** The module holds fonts that came out of a layout, which a later layout must not be drawn with. */
    private tainted = false;
    private readonly waiting = new Map<number, { resolve: (answer: Answer<unknown>) => void; reject: (error: Error) => void; timer: NodeJS.Timeout }>();

    /** `wasm` is the path of the module; `script` that of the compiled worker script. */
    constructor(
        private readonly wasm: string,
        private readonly script = path.join(__dirname, "worker.js"),
    ) {}

    /** The font files the module draws with, next to the four families compiled into it. */
    setFonts(files: string[]): void {
        if (files.join("\n") !== this.fonts.join("\n")) {
            this.fonts = files;
            this.stop("the fonts changed while the layout was being drawn");
        }
    }

    /**
     * Has the next call start with a new module. For after a layout that brought its own fonts:
     * they stay in the module, and the same layout must be drawn the same way whatever was
     * drawn before it.
     */
    renew(): void {
        this.tainted = true;
    }

    /** Carries out one operation on the contents of `files`. */
    call<T>(request: object, files: string[]): Promise<Answer<T>> {
        const result = this.last.then(() => this.run<T>(request, files));
        this.last = result.catch(() => undefined);
        return result;
    }

    private async run<T>(request: object, files: string[]): Promise<Answer<T>> {
        if (this.tainted) {
            this.tainted = false;
            this.stop("the rdrs module was replaced");
        }
        if (!this.worker) {
            if (!fs.existsSync(this.wasm)) {
                throw new Error(`the rdrs module was not found at ${this.wasm}`);
            }
            const worker = new Worker(this.script, { workerData: { wasm: this.wasm } });
            this.worker = worker;
            worker.on("message", (outcome: Outcome) => {
                const job = this.waiting.get(outcome.id);
                this.waiting.delete(outcome.id);
                clearTimeout(job?.timer);
                if ("error" in outcome) {
                    job?.reject(new Error(outcome.error));
                    if (outcome.stopped && this.worker === worker) {
                        this.stop("the rdrs module stopped");
                    }
                } else {
                    job?.resolve({ result: outcome.result, parts: outcome.parts });
                }
            });
            worker.on("error", (error) => this.worker === worker && this.stop(error.message));
            this.fontsAdded = this.fonts.length > 0 ? this.post({ op: "fonts" }, this.fonts) : Promise.resolve();
            // Reported by the call that follows, not as an unhandled rejection.
            this.fontsAdded.catch(() => undefined);
        }
        await this.fontsAdded;
        return this.post<T>(request, files);
    }

    private post<T>(request: object, files: string[]): Promise<Answer<T>> {
        const worker = this.worker;
        if (!worker) {
            return Promise.reject(new Error("the rdrs module was stopped"));
        }
        const job: Job = { id: ++this.jobs, request, files };
        return new Promise<Answer<T>>((resolve, reject) => {
            const timer = setTimeout(() => this.stop(`rdrs did not answer within ${TIMEOUT_MS / 1000} seconds`), TIMEOUT_MS);
            this.waiting.set(job.id, { resolve: resolve as (answer: Answer<unknown>) => void, reject, timer });
            worker.postMessage(job);
        });
    }

    /** Ends the thread; every call still waiting fails with `reason`. The next call starts a new one. */
    private stop(reason: string): void {
        void this.worker?.terminate();
        this.worker = undefined;
        for (const job of this.waiting.values()) {
            clearTimeout(job.timer);
            job.reject(new Error(reason));
        }
        this.waiting.clear();
    }

    dispose(): void {
        this.stop("the preview was closed");
    }
}

/** Draws every page of `layout` into `outputDirectory`, which is created if needed. */
export async function renderPages(engine: Engine, layout: string, outputDirectory: string, options: RenderOptions): Promise<RenderResult> {
    const request = { op: "pages", scale: options.scale, raw_html: options.rawHtml ?? false, mark_picture_fields: options.markPictureFields ?? false };
    const { result, parts } = await engine.call<{
        scale: number;
        pages: { width: number; height: number }[];
        substituted_fonts: { requested: string; used: string }[];
        embedded_fonts: RenderResult["embeddedFonts"];
        font_problems: string[];
        picture_fields: RenderResult["pictureFields"] | null;
        binding: Binding | null;
        timings_ms: Record<string, number>;
    }>(request, options.dataset ? [layout, options.dataset] : [layout]);
    if (result.embedded_fonts.some((font) => font.used)) {
        engine.renew();
    }
    await fs.promises.mkdir(outputDirectory, { recursive: true });
    const pages = await Promise.all(
        result.pages.map(async (page, index) => {
            const file = path.join(outputDirectory, `page-${index + 1}.png`);
            await fs.promises.writeFile(file, parts[index]);
            return { path: file, width: page.width, height: page.height };
        }),
    );
    return { scale: result.scale, pages, substitutedFonts: result.substituted_fonts, embeddedFonts: result.embedded_fonts, fontProblems: result.font_problems, pictureFields: result.picture_fields ?? undefined, binding: result.binding ?? undefined, timingsMs: result.timings_ms };
}

/**
 * File name prefixes of the fonts Office documents commonly ask for, and of the free fonts with
 * the same metrics that the engine draws in their place (Carlito for Calibri, Caladea for
 * Cambria, Liberation for Arial, Times New Roman and Courier New), and of the barcode fonts
 * Business Central online has, for whoever holds a licence for them.
 */
const OFFICE_FONTS = ["calibri", "segoeui", "arial", "times", "cambria", "consola", "cour", "tahoma", "verdana", "georgia", "trebuc", "candara", "corbel", "constan", "carlito", "caladea", "liberation", "idautomation"];

/** Where fonts are installed on this machine. Under WSL that includes the Windows fonts. */
export function systemFontDirectories(): string[] {
    const home = os.homedir();
    switch (process.platform) {
        case "win32":
            return [path.join(process.env.WINDIR ?? "C:\\Windows", "Fonts"), path.join(process.env.LOCALAPPDATA ?? path.join(home, "AppData", "Local"), "Microsoft", "Windows", "Fonts")];
        case "darwin":
            return ["/Applications/Microsoft Word.app/Contents/Resources/DFonts", path.join(home, "Library", "Fonts"), "/Library/Fonts", "/System/Library/Fonts/Supplemental"];
        default:
            return [path.join(home, ".local", "share", "fonts"), path.join(home, ".fonts"), "/usr/local/share/fonts", "/usr/share/fonts", ...(os.release().toLowerCase().includes("microsoft") ? ["/mnt/c/Windows/Fonts"] : [])];
    }
}

/**
 * The font files to hand to the module, which sees no file system and so no installed fonts.
 *
 * With `configured`, every font file in that directory. Without, the files in `directories`
 * and below whose names start like a font Office documents ask for: handing over every
 * installed font would copy hundreds of megabytes. A font installed under another name is not
 * found; the preview then names it as replaced.
 */
export function fontFiles(configured: string | undefined, directories = systemFontDirectories()): string[] {
    const found = new Map<string, string>();
    const visit = (directory: string, depth: number, wanted: (name: string) => boolean) => {
        let entries: fs.Dirent[];
        try {
            entries = fs.readdirSync(directory, { withFileTypes: true });
        } catch {
            return;
        }
        for (const entry of entries.sort((a, b) => (a.name < b.name ? -1 : 1))) {
            const name = entry.name.toLowerCase();
            if (entry.isDirectory()) {
                if (depth < 4) {
                    visit(path.join(directory, entry.name), depth + 1, wanted);
                }
            } else if (/\.(ttf|otf|ttc)$/.test(name) && wanted(name) && !found.has(name)) {
                found.set(name, path.join(directory, entry.name));
            }
        }
    };
    if (configured) {
        visit(configured, 4, () => true);
    } else {
        directories.forEach((directory) => visit(directory, 0, (name) => OFFICE_FONTS.some((prefix) => name.startsWith(prefix))));
    }
    return [...found.values()];
}

/** The barcode fonts of Business Central online are IDAutomation's, and their families are named so. */
function isBarcodeFont(family: string): boolean {
    return family.toLowerCase().startsWith("idautomation");
}

/** What the reader of a preview has to know about it, one line each. */
export function previewNotes(result: RenderResult): string[] {
    const notes: string[] = [];
    // A barcode font turns encoded text into bars. Without it the preview shows that text.
    const barcodes = result.substitutedFonts.filter((f) => isBarcodeFont(f.requested));
    const others = result.substitutedFonts.filter((f) => !isBarcodeFont(f.requested));
    if (others.length > 0) {
        const list = others.map((f) => `${f.requested} (drawn with ${f.used})`).join(", ");
        notes.push(`Fonts not available: ${list}. Line and page breaks will differ from Business Central.`);
    }
    if (barcodes.length > 0) {
        const one = barcodes.length === 1;
        notes.push(
            `Barcode ${one ? "font" : "fonts"} not available: ${barcodes.map((f) => f.requested).join(", ")}. Where Business Central online prints a barcode, the preview shows its encoded text. Install the font, or embed it in the layout, to see the barcode.`,
        );
    }
    const embedded = [...new Set(result.embeddedFonts.filter((f) => f.used).map((f) => f.family))];
    if (embedded.length > 0) {
        notes.push(`Drawn with fonts embedded in the layout: ${embedded.join(", ")}.`);
    }
    for (const problem of result.fontProblems) {
        notes.push(`A font embedded in the layout could not be read and is not used: ${problem}`);
    }
    if (result.pictureFields && result.pictureFields.marked > 0) {
        const one = result.pictureFields.marked === 1;
        notes.push(`${result.pictureFields.marked} picture ${one ? "field is" : "fields are"} shown as ${one ? "a crossed box" : "crossed boxes"} in place of ${one ? "its" : "their"} placeholder. Setting: reportDesigner.markPictureFields.`);
    }
    for (const skipped of result.pictureFields?.skipped ?? []) {
        notes.push(`A picture field could not be shown as a box: ${skipped}`);
    }
    const binding = result.binding;
    if (binding) {
        if (binding.unresolved.length > 0) {
            const names = [...new Set(binding.unresolved.map((i) => i.control.replace(/^#Nav: /, "")))];
            const one = binding.unresolved.length === 1;
            notes.push(`${binding.unresolved.length} ${one ? "field has" : "fields have"} no value in the dataset and ${one ? "is" : "are"} shown empty: ${names.slice(0, 8).join(", ")}${names.length > 8 ? ", …" : ""}`);
        }
        if (binding.html_formatted > 0) {
            const one = binding.html_formatted === 1;
            const ignored = binding.html_ignored_tags.length > 0 ? ` Tags not interpreted: ${binding.html_ignored_tags.join(", ")}.` : "";
            notes.push(
                `Experimental: ${binding.html_formatted} ${one ? "value holds" : "values hold"} HTML and ${one ? "is" : "are"} shown formatted (bold, italic, underline, line breaks, lists; fonts, sizes and colours from the layout).${ignored} Business Central may print ${one ? "it" : "them"} differently. Setting: reportDesigner.experimental.formatHtml.`,
            );
        }
        // One line per reason, naming the controls it applies to. A control can come up once
        // per copy in a repeating section; it is named once.
        const byReason = new Map<string, Set<string>>();
        for (const issue of binding.unsupported) {
            const names = byReason.get(issue.reason) ?? new Set<string>();
            names.add(issue.control.replace(/^#Nav: /, ""));
            byReason.set(issue.reason, names);
        }
        for (const [reason, names] of byReason) {
            const list = [...names];
            notes.push(`${list.slice(0, 8).join(", ")}${list.length > 8 ? ", …" : ""}: ${reason}`);
        }
    }
    return notes;
}
