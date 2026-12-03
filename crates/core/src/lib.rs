//! # simularium-core
//!
//! The shared library every build target links against.
//!
//! Lines starting with `//!` are documentation for the enclosing item (here:
//! the whole crate); `///` documents the item that follows. `cargo doc --open`
//! turns them into a website, like TypeDoc.
//!
//! A crate's root file is `lib.rs` (library) or `main.rs` (executable). Other
//! files only become part of the crate when they are declared with `mod`
//! below. There is no implicit "every file is a module" like in TypeScript.

mod model; // -> src/model.rs     (data types)
mod rng; //   -> src/rng.rs       (tiny random number generator)
mod simulate; // -> src/simulate.rs (the random walk)

// `pub use` re-exports items so users can write `simularium_core::SimParams`
// instead of `simularium_core::model::SimParams`. Same idea as an index.ts
// barrel file. Anything not marked `pub` is private to this crate.
pub use model::{
    AGENT_STRIDE, Agent, AgentType, Frame, PackedTrajectory, SimError, SimParams, Trajectory,
    TrajectoryInfo,
};
pub use simulate::generate;

/// The version of this crate, baked in at compile time.
///
/// `env!` is a macro (the `!` marks a macro call: code that runs at compile
/// time and expands into other code). Cargo sets `CARGO_PKG_VERSION` from
/// Cargo.toml. `&'static str` is a string slice that lives for the whole
/// program, i.e. a string literal.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
