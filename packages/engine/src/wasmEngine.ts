// Engine implementation 1: the Rust code compiled to WebAssembly, running in
// a Web Worker so it never blocks the page.
import type { InitInput } from "@simularium-rs/core-wasm";
import type {
  ConversionRequest,
  ConversionResult,
  Engine,
  EngineDescription,
  InputFile,
  TrajectorySummary,
} from "./types";
import { loadWasm, wasmConvert, wasmCoreVersion, wasmDescribeFile, wasmListEngines } from "./wasmCalls";
import type { WorkerCall, WorkerReply, WorkerRequest } from "./workerProtocol";

const LABEL = "WebAssembly (Web Worker)";

interface Pending {
  resolve: (value: unknown) => void;
  reject: (reason: Error) => void;
  onProgress?: (fraction: number) => void;
}

export function createWasmEngine(): Engine {
  // `new URL(..., import.meta.url)` is how Vite learns that this file is a
  // worker entry point: it bundles it (and the .wasm it loads) separately.
  // The worker is only started on first use.
  let worker: Worker | undefined;
  let nextId = 1;
  const pending = new Map<number, Pending>();

  const failAll = (error: Error) => {
    for (const call of pending.values()) call.reject(error);
    pending.clear();
  };

  const start = () => {
    const created = new Worker(new URL("./conversionWorker.ts", import.meta.url), {
      type: "module",
      name: "simularium-conversion",
    });
    created.onmessage = (event: MessageEvent<WorkerReply>) => {
      const message = event.data;
      const call = pending.get(message.id);
      if (!call) return;
      if (message.type === "progress") return call.onProgress?.(message.fraction);
      pending.delete(message.id);
      if (message.type === "done") call.resolve(message.value);
      else call.reject(new Error(message.message));
    };
    // Fires if the worker script itself fails to load or crashes.
    created.onerror = (event) =>
      failAll(new Error(`The conversion worker failed: ${event.message || "unknown error"}`));
    return created;
  };

  function send<T>(
    call: WorkerCall,
    transfer: Transferable[] = [],
    onProgress?: (fraction: number) => void,
  ): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      const id = nextId++;
      pending.set(id, { resolve: resolve as (value: unknown) => void, reject, onProgress });
      const message: WorkerRequest = { id, call };
      (worker ??= start()).postMessage(message, transfer);
    });
  }

  return {
    kind: "wasm",
    label: LABEL,
    coreVersion: () => send<string>({ type: "coreVersion" }),
    listEngines: () => send<EngineDescription[]>({ type: "listEngines" }),
    // The caller keeps using `bytes` (e.g. to show the file), so it is copied
    // to the worker rather than transferred.
    describeFile: (bytes) => send<TrajectorySummary>({ type: "describeFile", bytes }),
    async convert(request, files, onProgress) {
      const started = performance.now();
      const result = await send<Omit<ConversionResult, "milliseconds">>(
        { type: "convert", request, files },
        [],
        onProgress,
      );
      return { ...result, milliseconds: performance.now() - started };
    },
    dispose() {
      worker?.terminate();
      worker = undefined;
      failAll(new Error("The conversion engine was shut down."));
    },
  };
}

/**
 * The same engine without a worker: WASM runs on the calling thread. Used by
 * tests and scripts in Node, which pass the .wasm bytes read from disk.
 */
export function createDirectWasmEngine(wasmSource?: InitInput): Engine {
  return {
    kind: "wasm",
    label: "WebAssembly (same thread)",
    async coreVersion() {
      await loadWasm(wasmSource);
      return wasmCoreVersion();
    },
    async listEngines() {
      await loadWasm(wasmSource);
      return wasmListEngines();
    },
    async describeFile(bytes: Uint8Array) {
      await loadWasm(wasmSource);
      return wasmDescribeFile(bytes);
    },
    async convert(request: ConversionRequest, files: InputFile[], onProgress) {
      await loadWasm(wasmSource);
      const started = performance.now();
      const result = wasmConvert(request, files, onProgress);
      return { ...result, milliseconds: performance.now() - started };
    },
    dispose() {},
  };
}
