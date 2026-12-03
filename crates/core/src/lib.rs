//! # simularium-core
//!
//! The layer every build target calls: list the engines, run a conversion,
//! describe a `.simularium` file. It speaks in plain serializable structs so
//! the same request can arrive as command-line flags (CLI), as a JS object
//! (WASM) or as a JSON message (Tauri) and be handled by the same code.
//!
//! The types marked `#[derive(TS)]` are also emitted as TypeScript
//! (`pnpm gen:types`), so the front end is type-checked against them.

mod convert;
mod describe;
mod error;

pub use convert::{
    ConversionOutput, ConversionRequest, ConversionSummary, InputFile, OutputFile, OutputFormat,
    UnitRequest, convert,
};
pub use describe::{
    EngineDescription, InputFileDescription, OptionDescription, TrajectorySummary, describe_file,
    list_engines,
};
pub use error::CoreError;

/// The version of this crate, baked in at compile time by the `env!` macro.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
