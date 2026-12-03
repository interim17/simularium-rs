# simularium-rs

One idea, proven on a real project: **write the logic once in Rust, ship it
three ways** (command line, native desktop app, WebAssembly in the browser), with
a typed seam to a TypeScript/React front end.

The project is a port of two [Simularium](https://simularium.allencell.org) repos:

- [simularium-viewer](https://github.com/simularium/simularium-viewer) (TypeScript),
  forked into `packages/viewer`, with its test bed in `apps/web`.
- [simulariumio](https://github.com/simularium/simulariumio) (Python), ported to
  Rust in `crates/simulariumio`. It converts simulation engines' output into
  `.simularium` files the viewer can play.

The test bed has two tabs: **Viewer**, and **Convert**, a GUI for the Rust
converters whose result opens straight in the viewer.

## Layout

```
Cargo.toml                 Rust workspace (≈ pnpm-workspace.yaml for Rust)
crates/
  simulariumio/            the port of Python's simulariumio. Pure Rust, no platform code.
  core/                    small request/response layer over it, shared by the three targets
  cli/                     target 1: `simularium` command-line program
  wasm/                    target 2: WebAssembly bindings (wasm-bindgen)
apps/
  desktop/src-tauri/       target 3: native desktop app (Tauri)
  web/                     React + Vite test bed: viewer + Convert tab
packages/
  core-wasm/               build output of crates/wasm, as an npm package (generated)
  engine/                  the seam: one `Engine` interface, two implementations
  viewer/                  the viewer library (fork of simularium-viewer v3.10.5)
```

How a call travels:

```
                 ┌──────────────── apps/web (React) ────────────────┐
                 │   packages/viewer        packages/engine         │
                 └──────────────────────┬──────────────────┬────────┘
   browser + desktop: WASM in a Web Worker                 │ desktop only: Tauri IPC
                           crates/wasm                     apps/desktop/src-tauri
                                     └──────────┬──────────┘
   terminal ── crates/cli ──────────────► crates/core ──► crates/simulariumio
```

`crates/wasm`, `crates/cli` and `src-tauri` are thin adapters, and `crates/core`
only translates requests. Conversion logic belongs in `crates/simulariumio`.

`packages/viewer` and most of `apps/web/src` were copied once from upstream and
do not track it; each has a `NOTICE.md` listing what was changed. The viewer has
no build step: its `package.json` exports TypeScript source and Vite compiles it
with the app.

## Commands

Run from the repo root.

| Command | What it does |
|---|---|
| `pnpm install` | Install JS dependencies |
| `pnpm dev:web` | Build the WASM, start the web app at http://localhost:5173 |
| `pnpm dev:desktop` | Build the WASM, open the desktop app (hot-reloads both sides) |
| `pnpm cli engines` | List the simulation engines that can be converted |
| `pnpm cli convert smoldyn modelout.txt -o out.simularium` | Convert from the terminal (`--help` for options) |
| `pnpm cli info out.simularium` | Summarise a `.simularium` file |
| `pnpm build:wasm` | Rust → `packages/core-wasm/pkg` (run after changing any crate, for the browser to see it) |
| `pnpm gen:types` | Rust structs → `packages/engine/src/generated/*.ts` (run after changing a struct in `crates/core`) |
| `pnpm test` | Rust tests, then the compiled WASM exercised from Node, then the viewer's tests |
| `pnpm typecheck` | TypeScript type check across all packages |
| `pnpm lint:rust` | `rustfmt` + `clippy` (Rust's Prettier + ESLint) |
| `pnpm build:web` / `pnpm build:desktop` | Production builds (`apps/web/dist`, a `.app` under `target/release/bundle`) |

`dev:web` and `dev:desktop` share port 5173, so run one at a time.

## The two seams

**Browser (WASM).** `crates/wasm/src/lib.rs` marks items `#[wasm_bindgen]`;
wasm-pack turns them into a `.wasm` file plus JS glue and a `.d.ts`.
`packages/engine/src/conversionWorker.ts` loads that inside a Web Worker, so a
long conversion never freezes the page, and `wasmEngine.ts` talks to the worker
with messages. Structured data (the request, the summary) is converted by serde
into plain objects; file contents cross as `Uint8Array`.

**Desktop (Tauri).** `apps/desktop/src-tauri/src/main.rs` marks functions
`#[tauri::command]`; `packages/engine/src/nativeEngine.ts` calls them with
`invoke(...)`. That is a message to a separate native process: small values as
JSON, file contents as raw bytes, progress over a channel. The desktop window
can also run the WASM engine, so the Convert tab there lets you pick either.

**Shared types.** The request and response structs are defined once, in
`crates/core/src`. `ts-rs` generates the TypeScript versions, which are
committed so the front end type-checks without a Rust build.

## Engines

`pnpm cli engines` prints each engine's inputs and options. Tests compare the
Rust output with the real Python package's, for both JSON and binary.

| Engine | Input | Match with Python |
|---|---|---|
| Smoldyn | one text file | byte-identical |
| SpringSaLaD | one text file | byte-identical |
| MEDYAN | one `.traj` file | byte-identical |
| Cytosim | up to four text files (fibers, solids, singles, couples) | byte-identical |
| MD | XYZ or PDB, optional second trajectory file | byte-identical |
| NERDSS | a folder of PDB files | byte-identical (JSON writes `null` where Python writes the invalid `NaN`) |
| PhysiCell | a folder of XML + `.mat` files | byte-identical |
| cellPACK | results + recipe JSON (original recipe format) | byte-identical |
| MCell | data model JSON + `.dat` files | identical except surface-molecule rotation angles, which agree to 1e-9 |

Not ported: ReaDDy (HDF5), Mem3DG (NetCDF) and USD, which need parsers that do
not yet exist in pure Rust for the browser build. MD reads text formats only;
binary trajectories (DCD, XTC, ...) return an "unsupported format" error. Each
engine's module docs list its deliberate differences from Python, mostly
malformed input returning an error where Python crashes.

Speed comparison with the Python package: see `benchmarks/`.

## Adding a simulation engine

The Convert form and `simularium engines` are generated from a registry in
`crates/simulariumio/src/engine.rs`. To add an engine: write a module under
`crates/simulariumio/src/<engine>/` implementing the `Converter` trait, add one
`pub mod` line and one registry line. The walk-through is in the crate docs at
the top of `crates/simulariumio/src/lib.rs`; `src/smoldyn/` is the template.
Tests compare against output from the real Python package
(`tests/generate_golden.py`).

## Reading order if you are new to Rust

Every file is commented for someone who knows TypeScript.

1. `crates/core/src/error.rs`: enums, `Display`, the `From` trait behind `?`
2. `crates/core/src/describe.rs`: structs, derive, iterators, `Option`
3. `crates/core/src/convert.rs`: ownership, closures, `Result`, tests
4. `crates/cli/src/main.rs`: a binary, `match`, error context
5. `crates/wasm/src/lib.rs`: exposing Rust to JavaScript
6. `apps/desktop/src-tauri/src/main.rs`: the same thing over IPC, plus shared state and `Mutex`
7. `crates/simulariumio/src/smoldyn/`: a complete converter, then the rest of that crate

The original hello world, with a much smaller toy core, is the first commit
of this repo.

| TypeScript | Rust |
|---|---|
| `package.json` / npm | `Cargo.toml` / cargo |
| `interface` | `trait` (behaviour), `struct` (data) |
| discriminated union | `enum` |
| `T \| undefined` | `Option<T>` |
| `throw` / `try` | `Result<T, E>` / `?` |
| `array.map(f)` | `iter().map(f).collect()` |
| `const` / `let` | `let` / `let mut` |
| garbage collector | ownership and borrowing, checked at compile time |

## Prerequisites

- Rust via [rustup](https://rustup.rs) (`rust-toolchain.toml` pins the rest)
- `cargo install wasm-pack --locked`
- Node 22+ and pnpm (via corepack)
- macOS: Xcode Command Line Tools (`xcode-select --install`)
