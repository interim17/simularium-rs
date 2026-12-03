//! Converter for [SpringSaLaD](https://vcell.org/ssalad) output
//! (Python: the `simulariumio.springsalad` package).
//!
//! ## Differences from the Python package
//!
//! - Malformed input is an [`InputData`](crate::SimulariumError::InputData)
//!   error where Python crashes with an uncaught `IndexError`/`ValueError`
//!   (a line with too few columns, an unparsable number, a file without any
//!   scene) or silently writes into the wrong frame (particles or links
//!   listed before the first `CurrentTime` line).
//! - Windows line endings are accepted.
//!
//! Upstream quirks that were kept so the output matches: lines are
//! recognised by *substring* (`ID`, `Link`, `CurrentTime`, `xsize`, ...), so
//! one line can match several of them; the IDs of the "Link" fibers restart
//! at 0 in every frame; a file without size lines gets a box of size zero.

mod springsalad_converter;
mod springsalad_data;

pub use springsalad_converter::SpringsaladConverter;
pub use springsalad_data::SpringsaladData;
