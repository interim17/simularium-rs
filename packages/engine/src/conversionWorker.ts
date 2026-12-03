/// <reference lib="webworker" />
// Runs in a Web Worker: a second thread with its own copy of the WASM module.
// A long conversion blocks only this thread, so the page keeps animating and
// responding while Rust works.
import { loadWasm, wasmConvert, wasmCoreVersion, wasmDescribeFile, wasmListEngines } from "./wasmCalls";
import type { WorkerReply, WorkerRequest } from "./workerProtocol";

declare const self: DedicatedWorkerGlobalScope;

const reply = (message: WorkerReply, transfer: Transferable[] = []) =>
  self.postMessage(message, transfer);

self.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  const { id, call } = event.data;
  try {
    await loadWasm();
    switch (call.type) {
      case "coreVersion":
        return reply({ id, type: "done", value: wasmCoreVersion() });
      case "listEngines":
        return reply({ id, type: "done", value: wasmListEngines() });
      case "describeFile":
        return reply({ id, type: "done", value: wasmDescribeFile(call.bytes) });
      case "convert": {
        const result = wasmConvert(call.request, call.files, (fraction) =>
          reply({ id, type: "progress", fraction }),
        );
        // "Transfer" the output buffers: ownership moves to the page without
        // copying the bytes (this thread can no longer use them afterwards).
        const buffers = result.files.map((file) => file.bytes.buffer as ArrayBuffer);
        return reply({ id, type: "done", value: result }, buffers);
      }
    }
  } catch (reason) {
    // A Rust `Err` arrives here as a thrown Error carrying Rust's message.
    reply({ id, type: "failed", message: reason instanceof Error ? reason.message : String(reason) });
  }
};
