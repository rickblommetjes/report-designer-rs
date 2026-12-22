// The thread the rdrs WebAssembly module runs on. Drawing a layout takes a quarter of a second
// or more, too long for the thread every extension shares. This thread also reads the files, so
// a document never passes through the extension host.

import * as fs from "node:fs";
import { parentPort, workerData } from "node:worker_threads";

import { Rdrs } from "./rdrs";

export interface Job {
    id: number;
    request: object;
    /** Files whose contents are the parts of the request. */
    files: string[];
}

export type Outcome =
    | { id: number; result: unknown; parts: Uint8Array[] }
    /** `stopped`: the module panicked and this thread can do no more work. */
    | { id: number; error: string; stopped: boolean };

const port = parentPort!;
const loading = Rdrs.load(fs.readFileSync((workerData as { wasm: string }).wasm));

port.on("message", async (job: Job) => {
    let rdrs: Rdrs | undefined;
    try {
        rdrs = await loading;
        const answer = rdrs.call(job.request, job.files.map((file) => fs.readFileSync(file)));
        const done: Outcome = { id: job.id, result: answer.result, parts: answer.parts };
        port.postMessage(done, answer.parts.map((part) => part.buffer as ArrayBuffer));
    } catch (error) {
        const failed: Outcome = { id: job.id, error: error instanceof Error ? error.message : String(error), stopped: rdrs?.stopped ?? true };
        port.postMessage(failed);
    }
});
