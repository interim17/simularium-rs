# simularium-rs

A hello-world monorepo proving one idea: **write the logic once in Rust, ship it
three ways** (command line, native desktop app, WebAssembly in the browser), with
a typed seam to a TypeScript/React front end.

It is the scaffolding for a later port of
[simularium-viewer](https://github.com/simularium/simularium-viewer) (TypeScript)
and [simulariumio](https://github.com/simularium/simulariumio) (Python → Rust).
For now the "science" is a toy random walk of spheres in a box.

## Layout

```
Cargo.toml                 Rust workspace (≈ pnpm-workspace.yaml for Rust)
crates/
  core/                    ALL the logic. Pure Rust, no platform code.   ← future simulariumio port
  cli/                     target 1: `simularium` command-line program
  wasm/                    target 2: WebAssembly bindings (wasm-bindgen)
apps/
  desktop/src-tauri/       target 3: native desktop app (Tauri)
  web/                     React + Vite test bed: simularium-viewer's /examples app (fork, see its NOTICE.md)
packages/
  core-wasm/               build output of crates/wasm, as an npm package (generated)
  engine/                  the seam: one `Engine` interface, two implementations
  viewer/                  the viewer library: a fork of simularium-viewer v3.10.5 (see its NOTICE.md)
```

`packages/viewer` and `apps/web/src` were copied once from
[simularium-viewer](https://github.com/simularium/simularium-viewer) at commit
`137591a` (Apache-2.0, Allen Institute) and do not track upstream. The viewer
has no build step: its `package.json` exports TypeScript source and Vite
compiles it with the app. Its upstream vitest suite lives in
`packages/viewer/src/test`. The test bed (`apps/web/src/Viewer.tsx`) does not
call `packages/engine` yet.

How a call travels:

```
                    ┌────────────── apps/web (React) ──────────────┐
                    │        packages/viewer   packages/engine     │
                    └───────────────┬───────────────────┬──────────┘
        browser + desktop: WASM call│                   │desktop only: Tauri IPC (JSON)
                          crates/wasm                   apps/desktop/src-tauri
                                    └────────┬──────────┘
   terminal ── crates/cli ───────────► crates/core
```

`crates/wasm`, `crates/cli` and `src-tauri` are thin adapters. If you find
yourself writing real logic in one of them, it belongs in `crates/core`.

## Commands

Run from the repo root.

| Command | What it does |
|---|---|
| `pnpm install` | Install JS dependencies |
| `pnpm cli generate --agents 20 --frames 50 -o demo.simularium.json` | Run the CLI |
| `pnpm cli info demo.simularium.json` | Summarise a file the CLI wrote |
| `pnpm dev:web` | Build the WASM, start the web app at http://localhost:5173 |
| `pnpm dev:desktop` | Build the WASM, open the desktop app (hot-reloads both sides) |
| `pnpm build:wasm` | Rust → `packages/core-wasm/pkg` (run after changing `crates/core` or `crates/wasm`) |
| `pnpm gen:types` | Rust structs → `packages/engine/src/generated/*.ts` (run after changing a struct in `model.rs`) |
| `pnpm test` | Rust unit tests, then the compiled WASM exercised from Node |
| `pnpm typecheck` | TypeScript type check across all packages |
| `pnpm lint:rust` | `rustfmt` + `clippy` (Rust's Prettier + ESLint) |
| `pnpm build:web` / `pnpm build:desktop` | Production builds (`apps/web/dist`, a `.app` under `target/release/bundle`) |

The first desktop build compiles a few hundred crates and takes several minutes;
after that only what changed is rebuilt.

## The two seams

**Browser (WASM).** `crates/wasm/src/lib.rs` marks items `#[wasm_bindgen]`;
wasm-pack turns them into a `.wasm` file plus JS glue and a `.d.ts`.
`packages/engine/src/wasmEngine.ts` wraps that. Structured data (params,
metadata) is converted by serde into plain objects; bulk numbers (positions)
cross as `Float32Array`.

**Desktop (Tauri).** `apps/desktop/src-tauri/src/main.rs` marks functions
`#[tauri::command]`; the front end calls them with `invoke(...)`.
`packages/engine/src/nativeEngine.ts` wraps that. The desktop window can also
run the WASM engine, so the engine picker there lets you compare both.

**Shared types.** `SimParams`, `TrajectoryInfo`, `AgentType` and
`PackedTrajectory` are defined once, in `crates/core/src/model.rs`. `ts-rs`
generates the TypeScript versions, which are committed so the front end
type-checks without a Rust build.

## Reading order if you are new to Rust

Every file is commented for someone who knows TypeScript.

1. `crates/core/src/rng.rs`: structs, `impl`, `mut`, tests
2. `crates/core/src/model.rs`: derive, traits, enums, `Result`
3. `crates/core/src/simulate.rs`: borrowing (`&`), the `?` operator, iterators
4. `crates/cli/src/main.rs`: a binary, `match`, `Option`, error context
5. `crates/wasm/src/lib.rs`: exposing Rust to JavaScript
6. `apps/desktop/src-tauri/src/main.rs`: the same thing over IPC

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
