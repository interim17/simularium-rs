//! Python: `nerdss/nerdss_data.py`

use crate::data::{DisplayData, InputFileData, MetaData, UnitData};
use indexmap::IndexMap;
use serde_json::Value;

/// Everything needed to convert a NERDSS trajectory.
///
/// ```
/// use simulariumio::InputFileData;
/// use simulariumio::nerdss::NerdssData;
///
/// let frame = "ATOM      0  COM gag    0      126.490  68.071  40.818     0     0CL\n";
/// let input = NerdssData::new(vec![
///     InputFileData::new(frame).unwrap().with_path("1000.pdb"),
///     InputFileData::new(frame).unwrap().with_path("2000.pdb"),
/// ]);
/// assert_eq!(input.pdb_files.len(), 2);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct NerdssData {
    /// The PDB files of the trajectory, one per saved timestep, in any
    /// order. (Python takes the path of the folder holding them; this crate
    /// does not touch the file system.)
    ///
    /// Each file's `file_path` must be set: the file name without its
    /// extension is the timestep number, e.g. `8750000.pdb`. Folders in the
    /// path are ignored.
    pub pdb_files: Vec<InputFileData>,
    /// Box size, camera defaults, titles. A scale factor is ignored.
    pub meta_data: MetaData,
    /// `<residue name>#<atom name>` from the NERDSS data (e.g. `gag#COM`)
    /// mapped to display names and rendering info; the key `bonds` sets how
    /// the bonds are drawn. Default: the NERDSS name, radius 1.0, spheres
    /// in default colours; bonds as fibers of radius 0.5.
    pub display_data: IndexMap<String, DisplayData>,
    /// Unit name for time values, and the length of one timestep: a frame's
    /// time is its timestep number times the magnitude. Default: 1 second.
    pub time_units: UnitData,
    /// Multiplier and unit name for spatial values (positions, radii, box
    /// size). Default: 1 meter.
    pub spatial_units: UnitData,
    /// Plots already in `.simularium` format.
    pub plots: Vec<Value>,
}

impl NerdssData {
    /// Input with the Python defaults: default metadata, no display data,
    /// seconds and meters, no plots.
    pub fn new(pdb_files: Vec<InputFileData>) -> Self {
        Self {
            pdb_files,
            meta_data: MetaData::default(),
            display_data: IndexMap::new(),
            time_units: UnitData::seconds(),
            spatial_units: UnitData::meters(),
            plots: Vec::new(),
        }
    }

    /// Sets the metadata.
    pub fn with_meta_data(mut self, meta_data: MetaData) -> Self {
        self.meta_data = meta_data;
        self
    }

    /// Sets the display data.
    pub fn with_display_data(mut self, display_data: IndexMap<String, DisplayData>) -> Self {
        self.display_data = display_data;
        self
    }

    /// Sets the time units.
    pub fn with_time_units(mut self, time_units: UnitData) -> Self {
        self.time_units = time_units;
        self
    }

    /// Sets the spatial units.
    pub fn with_spatial_units(mut self, spatial_units: UnitData) -> Self {
        self.spatial_units = spatial_units;
        self
    }

    /// Sets the plots.
    pub fn with_plots(mut self, plots: Vec<Value>) -> Self {
        self.plots = plots;
        self
    }
}
