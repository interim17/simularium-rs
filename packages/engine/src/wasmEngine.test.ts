// Runs the real compiled .wasm in Node, so `pnpm test` proves the whole seam:
// Rust -> wasm-pack -> generated JS glue -> our TypeScript wrapper.
// (The Web Worker wrapper around it is exercised in the browser.)
import { readFile } from "node:fs/promises";
import { beforeAll, describe, expect, it } from "vitest";
import { createDirectWasmEngine, type Engine, type InputFile } from "./index";

// A tiny Smoldyn output: two frames of two molecules.
const SMOLDYN = [
  "0 2",
  "S(solution) 1.0 2.0 3.0 100",
  "E(front) 4.0 5.0 6.0 101",
  "1 2",
  "S(solution) 1.5 2.5 3.5 100",
  "E(front) 4.5 5.5 6.5 101",
  "",
].join("\n");

let engine: Engine;
let smoldynFile: InputFile;

beforeAll(async () => {
  const wasmFile = new URL("../../core-wasm/pkg/simularium_wasm_bg.wasm", import.meta.url);
  engine = createDirectWasmEngine(await readFile(wasmFile));
  const smoldyn = (await engine.listEngines()).find((e) => e.id === "smoldyn");
  smoldynFile = {
    key: smoldyn!.inputFiles[0]!.key,
    name: "modelout.txt",
    bytes: new TextEncoder().encode(SMOLDYN),
  };
});

describe("wasm engine", () => {
  it("reports the Rust crate version", async () => {
    expect(await engine.coreVersion()).toMatch(/^\d+\.\d+\.\d+$/);
  });

  it("lists engines with their inputs and options", async () => {
    const engines = await engine.listEngines();
    const smoldyn = engines.find((e) => e.id === "smoldyn");
    expect(smoldyn?.name).toBe("Smoldyn");
    expect(smoldyn?.inputFiles[0]?.required).toBe(true);
    expect(smoldyn?.options.map((o) => o.key)).toContain("center");
  });

  it("converts to binary, reports progress, and reads the result back", async () => {
    const progress: number[] = [];
    const result = await engine.convert({ engine: "smoldyn", outputName: "demo" }, [smoldynFile], (f) =>
      progress.push(f),
    );

    expect(result.summary.fileNames).toEqual(["demo.simularium"]);
    expect(result.summary.format).toBe("binary");
    expect(result.summary.trajectory.frameCount).toBe(2);
    expect(result.summary.trajectory.agentTypes).toEqual(["S(solution)", "E(front)"]);
    expect(progress.at(-1)).toBe(1);

    const bytes = result.files[0]!.bytes;
    expect(bytes).toBeInstanceOf(Uint8Array);
    expect(bytes.length).toBe(result.summary.outputBytes);
    // Binary .simularium files start with this magic text.
    expect(new TextDecoder().decode(bytes.slice(0, 16))).toBe("SIMULARIUMBINARY");
    expect(await engine.describeFile(bytes)).toEqual(result.summary.trajectory);
  });

  it("converts to JSON with options, units and display data", async () => {
    const result = await engine.convert(
      {
        engine: "smoldyn",
        output: "json",
        options: { center: false },
        spatialUnits: { name: "nm", magnitude: 1 },
        displayData: { "S(solution)": { name: "Substrate", displayType: "SPHERE", color: "#ff0000" } },
      },
      [smoldynFile],
    );
    const json = JSON.parse(new TextDecoder().decode(result.files[0]!.bytes));
    expect(json.trajectoryInfo.totalSteps).toBe(2);
    expect(result.summary.trajectory.agentTypes).toEqual(["Substrate", "E(front)"]);
  });

  it("turns a Rust Err into a thrown Error with Rust's message", async () => {
    await expect(engine.convert({ engine: "nope" }, [])).rejects.toThrow("unknown engine 'nope'");
    await expect(engine.convert({ engine: "smoldyn" }, [])).rejects.toThrow();
    await expect(engine.describeFile(new TextEncoder().encode("not a file"))).rejects.toThrow();
  });
});
