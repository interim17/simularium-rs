// Engine implementation 2: the Rust core running natively inside the Tauri
// desktop app (apps/desktop/src-tauri/src/main.rs).
//
// `invoke("name", args)` sends a message from the web view to the native
// process and resolves with the function's return value. Arguments and
// results travel as JSON, converted on the Rust side by serde.
import { invoke } from "@tauri-apps/api/core";
import type { Engine, PackedTrajectory, SimParams, Trajectory } from "./types";

export function createNativeEngine(): Engine {
  return {
    kind: "native",
    label: "Native Rust (Tauri)",

    coreVersion() {
      return invoke<string>("core_version");
    },

    async generateTrajectory(params: SimParams): Promise<Trajectory> {
      try {
        // The key `params` must match the Rust function's argument name.
        const packed = await invoke<PackedTrajectory>("generate_trajectory", { params });
        // JSON has no typed arrays, so frames arrive as number[] and are
        // converted here. Fine for a hello world; for large trajectories
        // Tauri can return raw bytes instead (`tauri::ipc::Response`).
        return { info: packed.info, frames: packed.frames.map((f) => Float32Array.from(f)) };
      } catch (reason) {
        // A Rust `Err(String)` arrives as a rejected promise holding that
        // string. Wrap it so both engines fail the same way: with an Error.
        throw reason instanceof Error ? reason : new Error(String(reason));
      }
    },
  };
}
