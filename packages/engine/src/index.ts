import { isTauri } from "@tauri-apps/api/core";
import { createNativeEngine } from "./nativeEngine";
import type { Engine, EngineKind } from "./types";
import { createDirectWasmEngine, createWasmEngine } from "./wasmEngine";

export * from "./types";
export { createDirectWasmEngine, createNativeEngine, createWasmEngine };

/**
 * Which engines can run here? WASM works everywhere, including inside the
 * desktop app's web view. The native engine only exists when the page is
 * running inside Tauri, so the desktop app can offer both and compare them.
 */
export function availableEngineKinds(): EngineKind[] {
  return isTauri() ? ["native", "wasm"] : ["wasm"];
}

export function createEngine(kind: EngineKind): Engine {
  return kind === "native" ? createNativeEngine() : createWasmEngine();
}
