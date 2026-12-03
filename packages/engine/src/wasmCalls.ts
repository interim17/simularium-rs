// The calls into the WASM module, with no knowledge of threads or messages.
// The worker (conversionWorker.ts) uses these in the browser; tests call them
// directly in Node.
//
// `@simularium-rs/core-wasm` is the output of `pnpm build:wasm`. Its exports
// are the items marked `#[wasm_bindgen]` in crates/wasm/src/lib.rs, and its
// default export loads the .wasm file.
import init, {
  Conversion,
  coreVersion,
  describeFile,
  listEngines,
  type InitInput,
} from "@simularium-rs/core-wasm";
import type {
  ConversionRequest,
  ConversionSummary,
  EngineDescription,
  InputFile,
  OutputFile,
  TrajectorySummary,
} from "./types";

let ready: Promise<unknown> | undefined;

/**
 * Loads and compiles the module once; later calls share the same promise.
 *
 * @param wasmSource Where to get the .wasm bytes. Leave it out in the browser:
 *   the loader then fetches the file that sits next to its own JS, and Vite
 *   takes care of bundling and hashing that file. Tests running in Node pass
 *   the bytes read from disk instead, because Node cannot `fetch` a file path.
 */
export function loadWasm(wasmSource?: InitInput): Promise<unknown> {
  return (ready ??= wasmSource === undefined ? init() : init({ module_or_path: wasmSource }));
}

export function wasmCoreVersion(): string {
  return coreVersion();
}

export function wasmListEngines(): EngineDescription[] {
  // Structured data: converted by serde into plain JS objects. The generated
  // .d.ts can only call them `any`, so this cast is where we assert that they
  // match the ts-rs generated type.
  return listEngines() as EngineDescription[];
}

export function wasmDescribeFile(bytes: Uint8Array): TrajectorySummary {
  return describeFile(bytes) as TrajectorySummary;
}

export function wasmConvert(
  request: ConversionRequest,
  files: InputFile[],
  onProgress?: (fraction: number) => void,
): { summary: ConversionSummary; files: OutputFile[] } {
  // `conversion` is a small JS object pointing at data in WASM memory.
  // Each addFile copies one file's bytes into that memory.
  const conversion = new Conversion(request);
  let consumed = false;
  try {
    for (const file of files) {
      conversion.addFile(file.key, file.name, file.bytes);
    }
    // `run` takes `self` by value on the Rust side: it consumes the object,
    // success or failure, so it must not be freed again afterwards.
    consumed = true;
    const result = conversion.run(onProgress);
    try {
      const summary = result.summary as ConversionSummary;
      // Each takeFile copies one output file out of WASM memory into a fresh
      // Uint8Array that JS owns.
      const outputs = summary.fileNames.map((name, index) => ({
        name,
        bytes: result.takeFile(index),
      }));
      return { summary, files: outputs };
    } finally {
      // Rust has no garbage collector. We copied out what we need, so hand
      // the Rust-side memory back now.
      result.free();
    }
  } finally {
    if (!consumed) conversion.free();
  }
}
