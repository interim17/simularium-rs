// The files in ./generated are written by `pnpm gen:types` from the Rust
// structs in crates/core/src. Never edit them by hand: change the Rust struct,
// regenerate, and TypeScript will point at every place that needs updating.
import type { ConversionRequest } from "./generated/ConversionRequest";
import type { ConversionSummary } from "./generated/ConversionSummary";
import type { EngineDescription } from "./generated/EngineDescription";
import type { TrajectorySummary } from "./generated/TrajectorySummary";

export type { InputFileDescription } from "./generated/InputFileDescription";
export type { OptionDescription } from "./generated/OptionDescription";
export type { OutputFormat } from "./generated/OutputFormat";
export type { UnitRequest } from "./generated/UnitRequest";
export type { ConversionRequest, ConversionSummary, EngineDescription, TrajectorySummary };

/** One input file for a conversion. */
export interface InputFile {
  /** Which of the engine's inputs this is (`InputFileDescription.key`). */
  key: string;
  /** The original file name, used in error messages. */
  name: string;
  bytes: Uint8Array;
}

/** One `.simularium` file produced by a conversion. */
export interface OutputFile {
  name: string;
  bytes: Uint8Array;
}

export interface ConversionResult {
  summary: ConversionSummary;
  /** Usually one file; several only for very large binary trajectories. */
  files: OutputFile[];
  /** Wall-clock time of the whole call, including moving the bytes. */
  milliseconds: number;
}

export type EngineKind = "wasm" | "native";

/**
 * The seam. React code only ever talks to this interface, so it does not know
 * (or care) whether the Rust code is running as WebAssembly in a Web Worker or
 * as native code behind the desktop window.
 *
 * Everything is async because both implementations are message round trips:
 * to a worker thread, or to the native process.
 */
export interface Engine {
  readonly kind: EngineKind;
  /** Human-readable name for the UI. */
  readonly label: string;
  /** Version of the simularium-core Rust crate behind this engine. */
  coreVersion(): Promise<string>;
  /** The simulation engines whose output can be converted. */
  listEngines(): Promise<EngineDescription[]>;
  /** Summarises a `.simularium` file (JSON or binary). */
  describeFile(bytes: Uint8Array): Promise<TrajectorySummary>;
  /**
   * Runs a conversion. Rejects with an Error whose message was written in Rust.
   * @param onProgress called with a fraction from 0 to 1 as the work advances.
   */
  convert(
    request: ConversionRequest,
    files: InputFile[],
    onProgress?: (fraction: number) => void,
  ): Promise<ConversionResult>;
  /** Releases the worker, if there is one. The engine is unusable afterwards. */
  dispose(): void;
}
