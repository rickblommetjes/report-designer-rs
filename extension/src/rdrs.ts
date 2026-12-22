// The rdrs WebAssembly module behind one function: a request and its documents in, a result and
// its documents out. Nothing here depends on VS Code or on Node; it runs wherever WebAssembly
// does.
//
// The module is built for WASI and asks its host for 15 functions. It gets a clock, random
// numbers and a place to write messages. It gets no files: every file function answers "no such
// file descriptor", so the module can only see the bytes it is handed.

const BAD_FILE_DESCRIPTOR = 8;

interface Exports {
    memory: WebAssembly.Memory;
    rdrs_alloc(length: number): number;
    rdrs_free(pointer: number, length: number): void;
    rdrs_call(pointer: number, length: number): bigint;
    _initialize?(): void;
}

export interface Answer<T> {
    result: T;
    /** Documents or images the operation produced, in the order the operation defines. */
    parts: Uint8Array[];
}

export class Rdrs {
    private dead: string | undefined;

    private constructor(
        private readonly exports: Exports,
        private readonly messages: string[],
    ) {}

    /** True after a panic inside the module. */
    get stopped(): boolean {
        return this.dead !== undefined;
    }

    static async load(wasm: BufferSource): Promise<Rdrs> {
        return Rdrs.instantiate(await WebAssembly.compile(wasm));
    }

    /** A new, empty instance of a compiled module: no fonts added, nothing remembered. */
    static async instantiate(module: WebAssembly.Module): Promise<Rdrs> {
        const messages: string[] = [];
        let exports: Exports | undefined;
        const memory = () => new DataView(exports!.memory.buffer);
        const none = () => BAD_FILE_DESCRIPTOR;
        const wasi = {
            random_get(pointer: number, length: number) {
                const bytes = new Uint8Array(exports!.memory.buffer, pointer, length);
                // At most 65536 bytes per call.
                for (let at = 0; at < length; at += 65536) {
                    crypto.getRandomValues(bytes.subarray(at, Math.min(at + 65536, length)));
                }
                return 0;
            },
            environ_sizes_get(count: number, size: number) {
                memory().setUint32(count, 0, true);
                memory().setUint32(size, 0, true);
                return 0;
            },
            environ_get: () => 0,
            clock_time_get(clock: number, _precision: bigint, out: number) {
                const milliseconds = clock === 0 ? Date.now() : performance.now();
                memory().setBigUint64(out, BigInt(Math.round(milliseconds * 1e6)), true);
                return 0;
            },
            // What the module writes to standard output or error: the message of a panic.
            fd_write(_fd: number, vectors: number, count: number, written: number) {
                let total = 0;
                for (let i = 0; i < count; i++) {
                    const pointer = memory().getUint32(vectors + 8 * i, true);
                    const length = memory().getUint32(vectors + 8 * i + 4, true);
                    messages.push(new TextDecoder().decode(new Uint8Array(exports!.memory.buffer, pointer, length)));
                    total += length;
                }
                memory().setUint32(written, total, true);
                return 0;
            },
            proc_exit(status: number) {
                throw new Error(`the module exited with status ${status}`);
            },
            fd_close: none,
            fd_fdstat_get: none,
            fd_filestat_get: none,
            fd_prestat_get: none,
            fd_prestat_dir_name: none,
            fd_read: none,
            fd_readdir: none,
            path_filestat_get: none,
            path_open: none,
        };
        const instance = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: wasi });
        exports = instance.exports as unknown as Exports;
        exports._initialize?.();
        return new Rdrs(exports, messages);
    }

    /**
     * Carries out one operation. `request` names it (`{op: "pages", scale: 2}`); `parts` are the
     * documents it works on. Throws with the module's own message when the operation fails.
     *
     * A panic inside the module leaves its memory in an unknown state. The instance then refuses
     * further calls; load a new one.
     */
    call<T>(request: object, parts: Uint8Array[] = []): Answer<T> {
        if (this.dead !== undefined) {
            throw new Error(`the module stopped earlier: ${this.dead}`);
        }
        const all = [new TextEncoder().encode(JSON.stringify(request)), ...parts];
        const length = 4 + 4 * all.length + all.reduce((sum, part) => sum + part.length, 0);
        const { exports } = this;
        const pointer = exports.rdrs_alloc(length);
        // After the allocation: growing the memory replaces its buffer.
        const frame = new Uint8Array(exports.memory.buffer, pointer, length);
        const header = new DataView(exports.memory.buffer, pointer, length);
        header.setUint32(0, all.length, true);
        let at = 4 + 4 * all.length;
        all.forEach((part, index) => {
            header.setUint32(4 + 4 * index, part.length, true);
            frame.set(part, at);
            at += part.length;
        });

        let packed: bigint;
        this.messages.length = 0;
        try {
            packed = exports.rdrs_call(pointer, length);
        } catch (error) {
            this.dead = this.messages.join("").trim() || (error instanceof Error ? error.message : String(error));
            throw new Error(`the module stopped: ${this.dead}`);
        }
        const answerPointer = Number(packed >> 32n);
        const answerLength = Number(packed & 0xffff_ffffn);
        const answer = new DataView(exports.memory.buffer, answerPointer, answerLength);
        const count = answer.getUint32(0, true);
        const out: Uint8Array[] = [];
        at = 4 + 4 * count;
        for (let index = 0; index < count; index++) {
            const size = answer.getUint32(4 + 4 * index, true);
            // A copy: the memory it came from is given back below.
            out.push(new Uint8Array(exports.memory.buffer.slice(answerPointer + at, answerPointer + at + size)));
            at += size;
        }
        exports.rdrs_free(answerPointer, answerLength);

        const head = JSON.parse(new TextDecoder().decode(out[0])) as { ok: boolean; result?: T; error?: string };
        if (!head.ok) {
            throw new Error(head.error ?? "the module gave no reason");
        }
        return { result: head.result as T, parts: out.slice(1) };
    }
}
