//! Converter for [NERDSS](https://github.com/mjohn218/NERDSS) output
//! (Python: the `simulariumio.nerdss` package).
//!
//! NERDSS writes one PDB file per saved timestep; the files are read with
//! the PDB parser shared with the MD converter (`crate::md::formats`).
//!
//! ## Deliberate differences from Python
//!
//! - **Files, not a folder.** Python takes `path_to_pdb_files` and lists
//!   the folder; here the caller passes the files, each with its name in
//!   `file_path`. They are put in the order Python reads them in (by
//!   timestep number).
//! - **No `time_step` option.** Python's `NerdssData` accepts it and the
//!   converter never reads it: the length of a timestep is the magnitude of
//!   `time_units`. It was left out rather than offered without effect.
//! - **Any file extension** is accepted. Python lists every file in the
//!   folder but then opens `<timestep>.pdb`, so other extensions crash.
//! - **No crashes**: no files at all is an error; a residue with several
//!   `COM` atoms and enough binding sites before them to produce more
//!   fibers than Python's tables have room for is converted (the tables
//!   are sized to fit).
//!
//! ## Quirks kept so the output matches
//!
//! - Display data for `bonds` without a radius gives the bond fibers the
//!   radius NaN, not the default 0.5. In a binary `.simularium` file that
//!   is NaN as in Python; in JSON this crate writes `null` where Python
//!   writes the (invalid) token `NaN`.
//! - Agent IDs of atoms are the serial numbers in the PDB file, repeated
//!   serials and all; bonds are numbered after the largest serial.

mod nerdss_converter;
mod nerdss_data;

pub use nerdss_converter::NerdssConverter;
pub use nerdss_data::NerdssData;
