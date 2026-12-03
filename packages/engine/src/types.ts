// The files in ./generated are written by `pnpm gen:types` from the Rust
// structs in crates/core/src/model.rs. Never edit them by hand: change the
// Rust struct, regenerate, and TypeScript will point at every place that
// needs updating.
import type { SimParams } from "./generated/SimParams";
import type { TrajectoryInfo } from "./generated/TrajectoryInfo";

export type { AgentType } from "./generated/AgentType";
export type { PackedTrajectory } from "./generated/PackedTrajectory";
export type { SimParams, TrajectoryInfo };

/**
 * A trajectory as the front end works with it, whichever engine produced it:
 * metadata plus one packed Float32Array per frame, laid out as
 * `[id, typeId, x, y, z, radius, ...]` with `info.stride` numbers per agent.
 */
export interface Trajectory {
  info: TrajectoryInfo;
  frames: Float32Array[];
}

export type EngineKind = "wasm" | "native";

/**
 * The seam. React code only ever talks to this interface, so it does not know
 * (or care) whether the Rust core is running as WebAssembly inside the page or
 * as native code behind the desktop window.
 *
 * Everything is async because the native engine is a message round trip, and
 * the WASM engine has to download and compile its module on first use.
 */
export interface Engine {
  readonly kind: EngineKind;
  /** Human-readable name for the UI. */
  readonly label: string;
  /** Version of the simularium-core Rust crate behind this engine. */
  coreVersion(): Promise<string>;
  /** Rejects with an Error whose message comes from Rust's `SimError`. */
  generateTrajectory(params: SimParams): Promise<Trajectory>;
}

/** Mirrors `SimParams::default()` in crates/core/src/model.rs. */
export const DEFAULT_PARAMS: SimParams = {
  agentCount: 60,
  frameCount: 200,
  timeStep: 0.1,
  boxSize: 100,
  seed: 1,
};
