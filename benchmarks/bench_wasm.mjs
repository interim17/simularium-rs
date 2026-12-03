// Times the WASM build of the converter inside Node.
// Usage: node bench_wasm.mjs <engine> <json|binary> <repetitions> <key=path>...
// Prints one JSON line: { best_ms, median_ms, output_bytes, sha256 }.
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { performance } from "node:perf_hooks";
import init, { Conversion } from "../packages/core-wasm/pkg/simularium_wasm.js";

const [engine, format, repetitions, ...inputs] = process.argv.slice(2);
const wasm = await readFile(new URL("../packages/core-wasm/pkg/simularium_wasm_bg.wasm", import.meta.url));
await init({ module_or_path: wasm });

const files = await Promise.all(
  inputs.map(async (input) => {
    const [key, path] = input.split(/=(.*)/s);
    return { key, path, bytes: new Uint8Array(await readFile(path)) };
  }),
);

const times = [];
let output;
for (let i = 0; i < Number(repetitions); i++) {
  const started = performance.now();
  // Includes copying the input into WASM memory and the output back out,
  // which is what a browser pays too.
  const conversion = new Conversion({ engine, output: format });
  for (const file of files) conversion.addFile(file.key, file.path, file.bytes);
  const result = conversion.run();
  output = result.takeFile(0);
  result.free();
  times.push(performance.now() - started);
}
times.sort((a, b) => a - b);
console.log(
  JSON.stringify({
    best_ms: times[0],
    median_ms: times[Math.floor(times.length / 2)],
    output_bytes: output.length,
    sha256: createHash("sha256").update(output).digest("hex"),
  }),
);
