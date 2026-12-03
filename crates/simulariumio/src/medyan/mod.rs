//! Converter for [MEDYAN](http://medyan.org/) output
//! (Python: the `simulariumio.medyan` package).
//!
//! ## Differences from the Python package
//!
//! - Malformed input is always an
//!   [`InputData`](crate::SimulariumError::InputData) error. Python only
//!   catches errors of its first pass over the file; in the second pass a
//!   bad number or a frame holding more objects or coordinates than
//!   announced crashes with an uncaught `ValueError`/`IndexError`, and a
//!   frame holding *fewer* objects than its first line announces crashes
//!   later, in the writer.
//! - Windows line endings are accepted.
//!
//! Upstream quirks that were kept so the output matches:
//!
//! - `draw_fiber_points` is accepted and then ignored (Python's converter
//!   never reads it).
//! - The first line of a frame is trusted for the number of agents: objects
//!   beyond that number are dropped.
//! - Object lines are recognised by *substring* (`FILAMENT`, `LINKER`,
//!   `MOTOR`); other objects such as `BRANCHER` are skipped.

mod medyan_converter;
mod medyan_data;

pub use medyan_converter::MedyanConverter;
pub use medyan_data::MedyanData;
