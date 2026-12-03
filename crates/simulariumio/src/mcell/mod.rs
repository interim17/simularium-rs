//! Converter for [MCell](https://mcell.org) output
//! (Python: the `simulariumio.mcell` package).
//!
//! MCell (driven from the CellBlender add-on for Blender) writes
//!
//! - a **data model** JSON file (`Scene.data_model.00.json`): the whole
//!   model. The converter reads the time step, the size of the simulated
//!   volume and the display scale of every molecule type from it;
//! - one binary **`cellbin` visualization file per time step**
//!   (`Scene.cellbin.0000.dat`, `Scene.cellbin.0001.dat`, ...): the molecule
//!   positions, plus a surface normal for molecules that sit on a membrane
//!   (the format is described in `cellbin.rs`).
//!
//! ## Deliberate differences from the Python converter
//!
//! - **Files, not a directory.** Python lists a directory; here the caller
//!   passes the files, each with its name ([`McellData::binary_files`]).
//!   Names are filtered the way Python filters the directory listing, so
//!   passing everything in the folder works.
//! - **Frames are numbered by rank, not by the number in the file name.**
//!   Python uses the number in the name as the row of its tables, but sizes
//!   the tables by the number of files, so it crashes (`IndexError`) unless
//!   the numbers are exactly 0, 1, 2, ... That rules out
//!   `nth_timestep_to_read > 1` and MCell runs that only save every 10th
//!   iteration. Here the files are sorted by their number and become frames
//!   0, 1, 2, ...; each frame's time is still `number × time step`. Whenever
//!   Python works, the result is the same.
//! - **Random rotations are reproducible.** Without
//!   `surface_mol_rotation_angle` Python turns every surface molecule by a
//!   random angle from numpy's global generator. This crate has no source of
//!   randomness, so it runs the same generator (MT19937) from
//!   [`McellData::random_seed`]: the output is what Python produces after
//!   `numpy.random.seed(random_seed)`, given the files in the same order.
//! - **Malformed input is an error, never a crash or a silent skip**: a
//!   truncated `.dat` file (Python silently drops the incomplete block), a
//!   block whose value count is not a multiple of 3, a molecule type missing
//!   from the data model, a surface normal of length zero, no usable `.dat`
//!   file at all, `nth_timestep_to_read` of 0.
//! - **Rotation maths** is written out by hand instead of calling scipy.
//!   Positions, radii and everything else come out identical to Python's;
//!   the rotation angles of surface molecules are the same rotation but can
//!   differ in their last digits (typically from the 13th significant digit
//!   on). Python computes them with a general matrix exponential and a
//!   singular value decomposition from scipy / LAPACK, whose rounding
//!   cannot be reproduced bit for bit; this crate uses closed formulas.
//!
//! Upstream quirks that were kept: a random angle is drawn in degrees
//! (0 to 360) but applied as radians; the time unit takes the SI prefix that
//! fits the time step (a step of `1e-6` s gives frame times 0, 1, 2, ... in
//! `µs`), with the step rounded to 4 significant digits.

mod cellbin;
mod mcell_converter;
mod mcell_data;
mod mt19937;
// `pub(crate)`: visible to the rest of this crate (the cellPACK converter
// uses the same quaternion and Euler angle functions), but not public API.
pub(crate) mod rotation;

pub use mcell_converter::McellConverter;
pub use mcell_data::McellData;
