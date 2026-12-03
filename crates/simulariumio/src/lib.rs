//! # simulariumio (Rust)
//!
//! A Rust port of the Python package
//! [simulariumio](https://github.com/simularium/simulariumio): it converts
//! simulation outputs into the `.simularium` format read by the
//! [Simularium viewer](https://simularium.allencell.org).
//!
//! The crate is a pure library. It never touches the file system, the clock
//! or a random number generator, so the same code compiles for the command
//! line, the desktop app and WebAssembly in the browser. **Inputs are bytes
//! or text already in memory; outputs are a `String` or bytes.** Opening and
//! saving files is the caller's job.
//!
//! ## The pieces
//!
//! | Python | Here |
//! |---|---|
//! | `TrajectoryData`, `AgentData`, `MetaData`, `UnitData`, `DisplayData`, ... | [`data`] (re-exported at the crate root) |
//! | `TrajectoryConverter`, `FileConverter` | [`TrajectoryConverter`] |
//! | `JsonWriter`, `BinaryWriter` | [`writers::json`], [`writers::binary`] |
//! | `FileConverter`, `SimulariumBinaryReader` | [`readers`] |
//! | `simulariumio.filters` | [`filters`] |
//! | `simulariumio.smoldyn` | [`smoldyn`] |
//! | `exceptions.py` | [`SimulariumError`] |
//! | `constants.py` | [`constants`] |
//! | (class hierarchy of converters) | [`Converter`] trait + [`Engine`] registry |
//!
//! ## Example: convert Smoldyn output
//!
//! ```
//! use simulariumio::smoldyn::SmoldynData;
//! use simulariumio::{Converter, InputFileData, ProgressReporter, TrajectoryConverter};
//! use simulariumio::smoldyn::SmoldynConverter;
//!
//! # fn main() -> Result<(), simulariumio::SimulariumError> {
//! let text = "0 0\nS(solution) -0.87 -0.45 500\n0.01 0\nS(solution) -0.81 -0.46 500\n";
//! let input = SmoldynData::new(InputFileData::new(text)?);
//! let trajectory = SmoldynConverter::read(input, &mut ProgressReporter::none())?;
//!
//! let converter = TrajectoryConverter::new(trajectory);
//! let json: String = converter.to_json(true)?;          // a .simularium file (JSON)
//! let binary: Vec<Vec<u8>> = converter.to_binary(true)?; // a .simularium file (binary)
//! assert!(json.starts_with("{\"trajectoryInfo\""));
//! assert!(binary[0].starts_with(b"SIMULARIUMBINARY"));
//! # Ok(())
//! # }
//! ```
//!
//! A program that does not know the engine at compile time goes through the
//! registry instead: list [`Engine::ALL`], show each [`Engine::info`], and
//! call [`Engine::convert`] with an [`EngineInput`].
//!
//! ## Adding an engine converter
//!
//! Each engine lives in its own directory `src/<engine>/`, and registering it
//! takes two one-line edits outside that directory. Several people can add
//! engines at the same time without touching each other's files. Use
//! `src/smoldyn/` as the template.
//!
//! 1. **Create `src/<engine>/`** with three files:
//!    - `mod.rs`: declares the two modules below and re-exports the two types;
//!    - `<engine>_data.rs`: a struct `<Engine>Data` holding the typed input
//!      (the Python `<Engine>Data` class): the input files as
//!      [`InputFileData`], plus `meta_data`, `display_data`, units, plots and
//!      any engine-specific settings;
//!    - `<engine>_converter.rs`: a field-less struct `<Engine>Converter` with
//!      `impl Converter for <Engine>Converter`:
//!      - `type Input = <Engine>Data;`
//!      - `const INFO: EngineInfo`: id, name, description, the files and
//!        options the engine needs (this is what UIs list);
//!      - `fn input_from_generic(generic: EngineInput) -> Result<Self::Input>`:
//!        pick the files (`generic.take_file("key")?`) and options out of the
//!        generic input;
//!      - `fn read(input, progress) -> Result<TrajectoryData>`: the port of
//!        the Python converter's `_read`.
//! 2. **Add `pub mod <engine>;`** to the list at the bottom of this file.
//! 3. **Add one line to the registry** in `src/engine.rs`:
//!    `<Engine> => crate::<engine>::<Engine>Converter,`.
//!
//! Put test inputs in `tests/data/<engine>/` and tests in
//! `tests/<engine>.rs` (see `tests/smoldyn.rs`).
//!
//! What a `read` function typically does, and the helpers for it:
//!
//! - get the text of an input with [`InputFileData::as_text`] (or
//!   `as_bytes`); return [`SimulariumError::InputData`] for anything
//!   malformed, never panic (no `unwrap`, no unchecked `[index]` on input);
//! - size the tables: [`AgentData::from_dimensions`] if the size is known
//!   after a first pass, else start small and call
//!   [`AgentData::check_increase_buffer_size`] before each write;
//! - fill `times`, `n_agents`, `unique_ids`, `types`, `positions`, `radii`
//!   (and `viz_types`, `n_subpoints`, `subpoints` for fibers), set
//!   `n_timesteps`; map engine type names to display names with
//!   [`converter::get_display_type_name_from_raw`];
//! - center and scale with [`spatial::center_and_scale_agent_data`] or
//!   [`spatial::scale_agent_data`], then `spatial_units.multiply(1.0 /
//!   scale_factor)` and [`MetaData::set_box_size`];
//! - call `progress.report(fraction)` as you go.
//!
//! ## Deliberate differences from the Python package
//!
//! - **No file access.** `InputFileData` holds contents only (no
//!   `file_path` to open), and `save()` became `to_json()` / `to_binary()`
//!   returning the contents.
//! - **No numpy/pandas.** Tables are [`grid::Grid2`] / [`grid::Grid3`] (a
//!   flat `Vec` plus a shape). `AgentData.from_dataframe` is not ported.
//! - **No pint.** [`UnitData`] has its own small unit table (SI prefixes on
//!   m, s, Å, min, h, d, M, g, mol, K, Hz, l, count); compound units such as
//!   `m/s` are rejected. Compaction and rounding match pint for these units.
//!   `micron` is treated as a micrometer.
//! - **Equality** of `AgentData` ignores padding cells and table capacity.
//! - **Writers do not modify the data.** Python's writers add default
//!   `DisplayData` to the trajectory as a side effect; here the defaults only
//!   go into the output.
//! - **Reading a file keeps its camera.** Python's `FileConverter` drops the
//!   `cameraDefault` block and always returns the default camera.
//! - **Reading a file names only real agents.** Python gives padding slots
//!   the name of type ID 0, which can reorder (or add to) the type mapping
//!   when the file is written back.
//! - **`append_agents` / `AddAgentsFilter`** put the new agents right after
//!   the existing ones in each frame; Python puts them after the *widest*
//!   frame's agents, which misplaces them when frames have different sizes.
//! - **Binary files split over several chunks** get a header computed from
//!   the blocks actually written (Python reuses the lengths computed for the
//!   whole trajectory).
//! - **Progress** is reported by fraction of work done, not every N seconds,
//!   because there is no clock to read in WebAssembly.
//! - **Malformed input is an error**, not a crash: truncated binary files,
//!   frames whose subpoint counts run past the data, Smoldyn molecules before
//!   the first time line, unparsable numbers.
//! - A missing box size is written as the default `[100, 100, 100]` (Python
//!   crashes), and non-finite numbers are written as JSON `null` (Python
//!   writes `NaN`, which is not valid JSON).
//!
//! Output formatting is otherwise the same as Python's, down to the spelling
//! of numbers (see [`python_json`]): for the same trajectory the JSON text and
//! the binary bytes are identical.
//!
//! Upstream quirks that were kept so the output matches: the number of
//! agents in a binary frame header does not count the extra spheres of
//! `draw_fiber_points`; the binary writer numbers those spheres afresh in
//! every frame; `EveryNthTimestepFilter` resets `draw_fiber_points`.

// A crate's root file declares its modules. `pub mod` makes a module part of
// the public API (`simulariumio::filters::...`); plain `mod` keeps it internal.
pub mod constants;
pub mod converter;
pub mod data;
pub mod engine;
pub mod error;
pub mod file_format;
pub mod filters;
pub mod grid;
pub mod python_json;
pub mod readers;
pub mod spatial;
pub mod trajectory_converter;
mod util;
pub mod writers;

// ─── ENGINE CONVERTERS ──────────────────────────────────────────────────────
// One line per engine, alphabetical. Adding an engine = adding a line here
// and a line to the registry in `engine.rs`.
pub mod cellpack;
pub mod cytosim;
pub mod mcell;
pub mod md;
pub mod medyan;
pub mod nerdss;
pub mod physicell;
pub mod smoldyn;
pub mod springsalad;

// Re-exports: the names most callers need, available as `simulariumio::Name`
// (like an index.ts barrel file).
pub use converter::{
    Converter, EngineInfo, EngineInput, InputFileSpec, OptionSpec, ProgressReporter,
};
pub use data::{
    AgentData, Axis, CameraData, DimensionData, DisplayData, DisplayType, HistogramPlotData,
    InputFileData, MetaData, ModelMetaData, PlotData, ScatterPlotData, TrajectoryData, UnitData,
};
pub use engine::Engine;
pub use error::{Result, SimulariumError};
pub use trajectory_converter::TrajectoryConverter;
