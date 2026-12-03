// Runs the real compiled .wasm in Node, so `pnpm test` proves the whole seam:
// Rust -> wasm-pack -> generated JS glue -> our TypeScript wrapper.
import { readFile } from "node:fs/promises";
import { beforeAll, describe, expect, it } from "vitest";
import { DEFAULT_PARAMS, createWasmEngine, type Engine } from "./index";

let engine: Engine;

beforeAll(async () => {
  const wasmFile = new URL("../../core-wasm/pkg/simularium_wasm_bg.wasm", import.meta.url);
  engine = createWasmEngine(await readFile(wasmFile));
});

describe("wasm engine", () => {
  it("reports the Rust crate version", async () => {
    expect(await engine.coreVersion()).toMatch(/^\d+\.\d+\.\d+$/);
  });

  it("returns metadata as an object and frames as Float32Arrays", async () => {
    const params = { ...DEFAULT_PARAMS, agentCount: 5, frameCount: 4 };
    const trajectory = await engine.generateTrajectory(params);

    expect(trajectory.info.agentCount).toBe(5);
    expect(trajectory.info.agentTypes.map((t) => t.name)).toEqual(["Large", "Medium", "Small"]);
    expect(trajectory.frames).toHaveLength(4);
    for (const frame of trajectory.frames) {
      expect(frame).toBeInstanceOf(Float32Array);
      expect(frame).toHaveLength(5 * trajectory.info.stride);
    }
  });

  it("is deterministic for a seed", async () => {
    const a = await engine.generateTrajectory(DEFAULT_PARAMS);
    const b = await engine.generateTrajectory(DEFAULT_PARAMS);
    const c = await engine.generateTrajectory({ ...DEFAULT_PARAMS, seed: 2 });
    expect(a.frames[10]).toEqual(b.frames[10]);
    expect(a.frames[10]).not.toEqual(c.frames[10]);
  });

  it("turns a Rust Err into a thrown Error with Rust's message", async () => {
    await expect(engine.generateTrajectory({ ...DEFAULT_PARAMS, agentCount: 0 })).rejects.toThrow(
      /agentCount must be between 1 and/,
    );
  });
});
