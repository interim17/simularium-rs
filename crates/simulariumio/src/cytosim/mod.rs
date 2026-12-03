//! Converter for [Cytosim](https://gitlab.com/f.nedelec/cytosim) output
//! (Python: the `simulariumio.cytosim` package).
//!
//! Unlike most engines, Cytosim input is several files, one per kind of
//! object (fibers, solids, singles, couples), each with its own display
//! data: see [`CytosimData`] and [`CytosimObjectInfo`].
//!
//! ## Differences from the Python package
//!
//! - Data before the first `% frame` line is an
//!   [`InputData`](crate::SimulariumError::InputData) error. Python's index
//!   `-1` silently puts it into the *last* frame. The same goes for a fiber
//!   point that comes before any `% fiber` line.
//! - No object files at all, or files without any frame, are errors (Python
//!   crashes with a numpy `ValueError`).
//! - Windows line endings are accepted.
//!
//! Upstream quirks that were kept so the output matches:
//!
//! - Lines are recognised by *substring*: any line containing `report` is
//!   skipped, a `%` line containing `frame` starts a frame, one containing
//!   `time` sets the time.
//! - Files must have the same number of frames, and the time of a frame is
//!   the one in the last file that states it.
//! - An object keeps its Cytosim ID if no object of an earlier file has
//!   taken that number, otherwise it gets the next free one.

mod cytosim_converter;
mod cytosim_data;
mod cytosim_object_info;

pub use cytosim_converter::CytosimConverter;
pub use cytosim_data::CytosimData;
pub use cytosim_object_info::CytosimObjectInfo;
