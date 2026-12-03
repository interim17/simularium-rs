//! Converter for [PhysiCell](http://physicell.org) output
//! (Python: the `simulariumio.physicell` package).
//!
//! PhysiCell writes a *directory* of files, several per saved timestep:
//!
//! ```text
//! output00000000.xml                        what was saved, and where
//! output00000000_cells_physicell.mat        the cells: one column per cell
//! output00000000_cells.mat                  (not used)
//! output00000000_microenvironment0.mat      (not used)
//! initial_mesh0.mat, initial.xml, ...       (not used)
//! ```
//!
//! This crate does not open files, so [`PhysicellData`] takes the files as a
//! list of [`InputFileData`](crate::InputFileData), each carrying its file
//! name in `file_path`. Passing the whole directory is fine; only the
//! `*output*.xml` files and the `.mat` files they name under
//! `<simplified_data source="PhysiCell">` are read.
//!
//! The module is laid out like `smoldyn`, plus two helpers:
//!
//! - `physicell_data.rs`: the typed input, [`PhysicellData`];
//! - `physicell_converter.rs`: [`PhysicellConverter`];
//! - `mcds.rs`: reads one snapshot (Python: the vendored `dep/pyMCDS.py`);
//! - `mat_file.rs`: reads a matrix from a MATLAB `.mat` file
//!   (Python: `scipy.io.loadmat`).
//!
//! ## Deliberate differences from the Python package
//!
//! - **Files are passed in, not found on disk**, and only the files that
//!   hold data the converter uses are needed. Python's pyMCDS also parses the
//!   simulation time and the mesh coordinates from the XML and loads
//!   `initial_mesh0.mat`, then ignores them; a missing mesh file or a missing
//!   `<current_time>` is an error there and not here.
//! - **Subcells without a scale factor work.** Python reads the
//!   `x, y, z, radius` values of sphere groups as `x, y, z` triples to find
//!   the extent of the scene, and crashes (`ValueError`) when their number is
//!   not a multiple of 3. Here the same reading of the values is used (so the
//!   result is the same whenever Python gives one) but there is no crash.
//! - **`max_owner_cells = 0`** makes Python loop forever when it numbers the
//!   owner cells; here owner cells then keep their cell type ID as number.
//! - **`nth_timestep_to_read` must be at least 1.** (Python: 0 is an error,
//!   negative values produce negative times.)
//! - **Malformed input is an error, never a crash or an exit.** Where pyMCDS
//!   calls `sys.exit` (a missing `.mat` file) or the converter raises an
//!   uncaught `KeyError` / `ValueError` (a missing cell variable, a cell type
//!   that is not a number), this returns
//!   [`SimulariumError::InputData`](crate::SimulariumError::InputData).
//! - **`.mat` values are widened to `f64`.** PhysiCell writes doubles, where
//!   this changes nothing. For a file re-saved in single precision numpy
//!   would calculate radii in single precision.
//! - **Progress** covers reading the files (first half) and building the
//!   trajectory (second half), and ends at 1.0.
//!
//! Upstream quirks that were kept so the output matches:
//!
//! - an agent's unique ID is the *position of the cell in the file*, not the
//!   `ID` variable PhysiCell stores; a sphere group's ID is its cell type ID;
//! - a cell type with `display_data` whose cells are in **more than one
//!   phase** only gets that display data for the first phase seen, and under
//!   a name that strings all the phase names together
//!   (`"name#phase1#phase2"`); the other phases are drawn as default spheres;
//! - the radius of a sphere group agent is left at 1 and is not scaled;
//! - spatial units always come from the XML file (`<mesh units="...">`).

mod mat_file;
mod mcds;
mod physicell_converter;
mod physicell_data;

pub use physicell_converter::PhysicellConverter;
pub use physicell_data::PhysicellData;

/// The result type inside this module's file readers: the error is a plain
/// message. [`PhysicellConverter`] adds which file it was about and wraps it
/// in a [`SimulariumError::InputData`](crate::SimulariumError::InputData),
/// the way Python's converter catches whatever pyMCDS raises and re-raises
/// it as one `InputDataError`.
pub(crate) type LoadResult<T> = std::result::Result<T, String>;
