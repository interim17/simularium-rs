# Benchmarks: Rust port vs Python simulariumio

`bench.py` generates synthetic engine output at several sizes, checks that the
Rust port and the Python package produce the same bytes, then times:

- **Python**: the original package (converter + writer)
- **Rust native**: the `simularium` CLI, release build
- **Rust WASM**: the same Rust compiled to WebAssembly, run in Node

## Running

```
cargo build --release -p simularium-cli
pnpm build:wasm
python3 -m venv .venv && .venv/bin/pip install numpy pandas pint
git clone https://github.com/simularium/simulariumio .upstream/simulariumio
.venv/bin/python benchmarks/bench.py --upstream .upstream/simulariumio
```

Options: `--engines`, `--sizes small medium large`, `--reps N`. Results are
printed as Markdown tables and saved to `benchmarks/results.json`.

## Reading the numbers

- **Warm** is the conversion alone: parse, convert, serialise. Start-up is
  excluded (Python's interpreter and imports, the CLI's process launch, WASM
  module compilation).
- **Cold** is a whole process from launch to exit, which is what one
  conversion from a terminal costs. Python's is dominated by importing numpy
  and pandas on small inputs.
- The WASM number includes copying the input into WASM memory and the output
  back out, as a browser does. A browser adds a worker round trip on top.
- Close other heavy work before running; best-of-N is reported.

To add an engine, add an input generator and a Python converter builder to
`ENGINES` in `bench.py`.
