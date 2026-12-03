// Engine implementation 1: the Rust core compiled to WebAssembly.
//
// `@simularium-rs/core-wasm` is the output of `pnpm build:wasm`. Its exports
// (`WasmTrajectory`, `coreVersion`) are the items marked `#[wasm_bindgen]` in
// crates/wasm/src/lib.rs, and its default export loads the .wasm file.
import init, { WasmTrajectory, coreVersion, type InitInput } from "@simularium-rs/core-wasm";
import type { Engine, SimParams, Trajectory, TrajectoryInfo } from "./types";

/**
 * @param wasmSource Where to get the .wasm bytes. Leave it out in the browser:
 *   the loader then fetches the file that sits next to its own JS, and Vite
 *   takes care of bundling and hashing that file. Tests running in Node pass
 *   the bytes read from disk instead, because Node cannot `fetch` a file path.
 */
export function createWasmEngine(wasmSource?: InitInput): Engine {
  // Load and compile the module once, on first use, and share the promise.
  let ready: Promise<unknown> | undefined;
  const load = () =>
    (ready ??= wasmSource === undefined ? init() : init({ module_or_path: wasmSource }));

  return {
    kind: "wasm",
    label: "WebAssembly (in this page)",

    async coreVersion() {
      await load();
      return coreVersion();
    },

    async generateTrajectory(params: SimParams): Promise<Trajectory> {
      await load();
      // `handle` is a small JS object pointing at a Trajectory that lives in
      // WASM memory. Throws a JS Error if Rust returned `Err`.
      const handle = new WasmTrajectory(params);
      try {
        // Structured data: converted by serde into a plain JS object. The
        // generated .d.ts can only call it `any`, so this cast is the one
        // place where we assert that it matches the ts-rs generated type.
        const info = handle.info as TrajectoryInfo;
        // Bulk numbers: each call copies one frame out of WASM memory into a
        // fresh Float32Array that JS owns.
        const frames = Array.from({ length: handle.frameCount }, (_, i) => handle.frame(i));
        return { info, frames };
      } finally {
        // Rust has no garbage collector. We copied out what we need, so hand
        // the Rust-side memory back now.
        handle.free();
      }
    },
  };
}
