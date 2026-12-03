// Engine implementation 2: native Rust inside the Tauri desktop app
// (apps/desktop/src-tauri/src/main.rs).
//
// `invoke("name", args)` sends a message from the web view to the native
// process and resolves with the function's return value. Small structured
// values travel as JSON (converted on the Rust side by serde); file contents
// travel as raw bytes.
import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  ConversionSummary,
  Engine,
  EngineDescription,
  OutputFile,
  TrajectorySummary,
} from "./types";

/** A Rust `Err(String)` arrives as a rejected promise holding that string.
 *  Wrap it so both engines fail the same way: with an Error. */
async function call<T>(command: string, ...rest: unknown[]): Promise<T> {
  try {
    return await (invoke as (command: string, ...rest: unknown[]) => Promise<T>)(command, ...rest);
  } catch (reason) {
    throw reason instanceof Error ? reason : new Error(String(reason));
  }
}

export function createNativeEngine(): Engine {
  return {
    kind: "native",
    label: "Native Rust (Tauri)",

    coreVersion: () => call<string>("core_version"),
    listEngines: () => call<EngineDescription[]>("list_engines"),
    // Passing a Uint8Array as the whole payload sends it as raw bytes.
    describeFile: (bytes) => call<TrajectorySummary>("describe_file", bytes),

    async convert(request, files, onProgress) {
      const started = performance.now();
      await call("conversion_reset");
      for (const file of files) {
        // Headers must be plain ASCII, so the text is percent-encoded; the
        // Rust side decodes it.
        await call("conversion_add_file", file.bytes, {
          headers: { key: encodeURIComponent(file.key), name: encodeURIComponent(file.name) },
        });
      }
      // A Channel is a stream from Rust to JS: every `on_progress.send(x)` in
      // Rust calls `onmessage(x)` here.
      const progress = new Channel<number>();
      progress.onmessage = (fraction) => onProgress?.(fraction);
      // Keys are camelCase here and snake_case in Rust; Tauri converts.
      const summary = await call<ConversionSummary>("conversion_run", {
        request,
        onProgress: progress,
      });
      const outputs: OutputFile[] = [];
      for (const [index, name] of summary.fileNames.entries()) {
        // A Rust `Response` arrives as an ArrayBuffer, not JSON.
        const buffer = await call<ArrayBuffer>("conversion_take_output", { index });
        outputs.push({ name, bytes: new Uint8Array(buffer) });
      }
      return { summary, files: outputs, milliseconds: performance.now() - started };
    },

    dispose() {},
  };
}
