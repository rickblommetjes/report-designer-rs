// Runs rdrs to draw the pages of a layout. Nothing here depends on VS Code.

import { execFile } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";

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
    /** Present when a dataset was used. */
    binding?: Binding;
    timingsMs: Record<string, number>;
}

export interface RenderOptions {
    rdrs: string;
    scale: number;
    fontDirectory?: string;
    /** A captured report dataset to fill the layout with. */
    dataset?: string;
    /** Show a value that holds HTML as its markup instead of formatting it. */
    rawHtml?: boolean;
}

/** Draws every page of `layout` into `outputDirectory`, which is created if needed. */
export function renderPages(layout: string, outputDirectory: string, options: RenderOptions): Promise<RenderResult> {
    const args = ["pages", layout, outputDirectory, "--scale", String(options.scale)];
    if (options.fontDirectory) {
        args.push("--fonts", options.fontDirectory);
    }
    if (options.dataset) {
        args.push("--data", options.dataset);
    }
    if (options.rawHtml) {
        args.push("--raw-html");
    }
    return new Promise((resolve, reject) => {
        execFile(options.rdrs, args, { maxBuffer: 16 * 1024 * 1024, timeout: 120_000 }, (error, stdout, stderr) => {
            if (error) {
                const code = (error as NodeJS.ErrnoException).code;
                const reason = code === "ENOENT" ? `the rdrs program was not found at ${options.rdrs}` : stderr.trim() || error.message;
                reject(new Error(reason));
                return;
            }
            try {
                const result = JSON.parse(stdout) as {
                    scale: number;
                    pages: { file: string; width: number; height: number }[];
                    substituted_fonts: { requested: string; used: string }[];
                    binding: Binding | null;
                    timings_ms: Record<string, number>;
                };
                resolve({
                    scale: result.scale,
                    pages: result.pages.map((p) => ({ path: path.join(outputDirectory, p.file), width: p.width, height: p.height })),
                    substitutedFonts: result.substituted_fonts,
                    binding: result.binding ?? undefined,
                    timingsMs: result.timings_ms,
                });
            } catch {
                reject(new Error(`rdrs gave an unexpected answer: ${stdout.slice(0, 200)}`));
            }
        });
    });
}

/** The first rdrs program that exists among the candidates, or `rdrs` to be found on the PATH. */
export function findRdrs(configured: string, extensionDirectory: string, workspaceFolders: string[]): string {
    const name = process.platform === "win32" ? "rdrs.exe" : "rdrs";
    const candidates = [
        configured,
        path.join(extensionDirectory, "bin", `${process.platform}-${process.arch}`, name),
        ...workspaceFolders.flatMap((folder) => [path.join(folder, "target", "release", name), path.join(folder, "target", "debug", name)]),
    ];
    return candidates.find((candidate) => candidate !== "" && fs.existsSync(candidate)) ?? name;
}

/** File name prefixes of the fonts Office documents commonly ask for. */
const OFFICE_FONTS = ["calibri", "segoeui", "arial", "times", "cambria", "consola", "cour", "tahoma", "verdana", "georgia", "trebuc", "candara", "corbel", "constan"];

/**
 * Under WSL the Windows fonts are not among the installed fonts. Links the common Office fonts
 * into `cacheDirectory` and returns it; returns undefined when not under WSL. Linking the whole
 * Windows font folder would make every render read hundreds of files.
 */
export function wslOfficeFonts(cacheDirectory: string, windowsFonts = "/mnt/c/Windows/Fonts"): string | undefined {
    if (process.platform !== "linux" || !os.release().toLowerCase().includes("microsoft") || !fs.existsSync(windowsFonts)) {
        return undefined;
    }
    fs.mkdirSync(cacheDirectory, { recursive: true });
    for (const file of fs.readdirSync(windowsFonts)) {
        const lower = file.toLowerCase();
        if (!/\.(ttf|otf|ttc)$/.test(lower) || !OFFICE_FONTS.some((prefix) => lower.startsWith(prefix))) {
            continue;
        }
        const link = path.join(cacheDirectory, file);
        if (!fs.existsSync(link)) {
            fs.symlinkSync(path.join(windowsFonts, file), link);
        }
    }
    return cacheDirectory;
}

/** What the reader of a preview has to know about it, one line each. */
export function previewNotes(result: RenderResult): string[] {
    const notes: string[] = [];
    if (result.substitutedFonts.length > 0) {
        const list = result.substitutedFonts.map((f) => `${f.requested} (drawn with ${f.used})`).join(", ");
        notes.push(`Fonts not available: ${list}. Line and page breaks will differ from Business Central.`);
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
