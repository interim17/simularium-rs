//! Converter for molecular dynamics trajectories
//! (Python: the `simulariumio.md` package).
//!
//! In Python the caller builds an MDAnalysis `Universe` and passes it in;
//! MDAnalysis does the file reading, the element guessing and the bond
//! guessing. This port has no such library to lean on, so the module also
//! holds the parts of MDAnalysis (version 2.9.0) the converter relies on:
//!
//! - `formats`: readers for the XYZ and PDB text formats, also used by the
//!   NERDSS converter;
//! - `elements` + `tables`: element guessing from atom names, van der Waals
//!   radii, Jmol colours;
//! - `bonds`: guessing bonds from distances.
//!
//! ## Deliberate differences from Python
//!
//! - **Formats.** Only XYZ and PDB are read. Any other format MDAnalysis
//!   knows (DCD, XTC, TRR, GRO, ...; also `.gz` / `.bz2` compressed files)
//!   is an error naming the format.
//! - **One optional trajectory file**, where a `Universe` accepts a list
//!   that it chains together.
//! - **Frame times** are always the frame number; the `Universe` keywords
//!   `dt` and `time_offset` have no counterpart.
//! - **`draw_bonds` without any bonds** (none in the file, none guessed)
//!   draws no bonds. Python crashes (`NoDataError`).
//! - **Bond guessing** measures distances in 64-bit floats and with one
//!   method; MDAnalysis picks among three by system size, some of them
//!   32-bit, so a pair exactly at the threshold could be decided
//!   differently.
//! - **Display data order.** Python collects the atom names in a `set`,
//!   whose order changes from run to run; here they are in order of first
//!   appearance. It only matters when two atom names are given the same
//!   display name but different colours.
//! - **Malformed files are errors**: frames cut short, unreadable
//!   coordinates, corrupt `CONECT` serials.

mod bonds;
mod elements;
// `pub(crate)`: visible to the rest of this crate (the NERDSS converter),
// but not part of the public API.
pub(crate) mod formats;
mod md_converter;
mod md_data;
mod tables;

pub use bonds::BondGuessing;
pub use formats::MdFormat;
pub use md_converter::MdConverter;
pub use md_data::MdData;
