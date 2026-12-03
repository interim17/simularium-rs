// The messages exchanged between the page and the conversion worker.
// Discriminated unions (the `type` field) keep both ends type-checked, much
// like a Rust enum.
import type { ConversionRequest, InputFile } from "./types";

export type WorkerCall =
  | { type: "coreVersion" }
  | { type: "listEngines" }
  | { type: "describeFile"; bytes: Uint8Array }
  | { type: "convert"; request: ConversionRequest; files: InputFile[] };

/** Page -> worker. `id` pairs each reply with the call that caused it. */
export type WorkerRequest = { id: number; call: WorkerCall };

/** Worker -> page. */
export type WorkerReply =
  | { id: number; type: "progress"; fraction: number }
  | { id: number; type: "done"; value: unknown }
  | { id: number; type: "failed"; message: string };
