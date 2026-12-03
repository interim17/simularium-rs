//! Python: `physicell/physicell_data.py`

use crate::data::{DisplayData, InputFileData, MetaData, UnitData};
use indexmap::IndexMap;
use serde_json::Value;

/// Everything needed to convert a PhysiCell trajectory.
///
/// ```
/// use simulariumio::{InputFileData, UnitData};
/// use simulariumio::physicell::PhysicellData;
///
/// # fn main() -> Result<(), simulariumio::SimulariumError> {
/// # let (xml_bytes, mat_bytes) = ("<MultiCellDS/>", vec![0u8; 20]);
/// // the caller reads the files; `with_path` records each file's name
/// let files = vec![
///     InputFileData::new(xml_bytes)?.with_path("output00000000.xml"),
///     InputFileData::new(mat_bytes)?.with_path("output00000000_cells_physicell.mat"),
/// ];
/// let input = PhysicellData::new(360.0, files)
///     .with_time_units(UnitData::new("min", 1.0)?)
///     .with_nth_timestep_to_read(10);
/// assert_eq!(input.nth_timestep_to_read, 10);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct PhysicellData {
    /// The amount of time that passes between two saved outputs.
    pub timestep: f64,
    /// The files of the PhysiCell output directory (Python:
    /// `path_to_output_dir`). Each file's name must be in its
    /// [`InputFileData::file_path`] (any directories in front are ignored):
    /// the timestep number is taken from the name of each `*output*.xml`
    /// file, and those files refer to their `.mat` file by name. Files that
    /// are not needed are ignored, and the order does not matter.
    pub output_files: Vec<InputFileData>,
    /// Box size, scale factor, camera defaults, titles.
    pub meta_data: MetaData,
    /// Visualize every Nth timestep: with 10, only outputs 0, 10, 20, ...
    /// are read. Default: 1.
    pub nth_timestep_to_read: usize,
    /// The cell type ID from the PhysiCell data mapped to display names and
    /// rendering info for that type. Default: the name
    /// `cell[cell type ID]`, the radius calculated from the cell's volume,
    /// spheres in default colors.
    pub display_data: IndexMap<i64, DisplayData>,
    /// Cell type ID -> phase ID -> display name for that phase of that type.
    /// Default: `phase[phase ID]`.
    pub phase_names: IndexMap<i64, IndexMap<i64, String>>,
    /// The `MAX_OWNER_CELLS` constant from PhysiCell's OwnerCell module.
    /// Every cell whose type ID is at least this is not drawn on its own:
    /// all cells of such a type together form one agent, a group of spheres
    /// ("subcells" of one owner cell). `None` (the default): every cell is an
    /// individual sphere. (Python uses -1 for "none".)
    pub max_owner_cells: Option<i64>,
    /// Display name for the agents that are groups of spheres; the owner
    /// number is appended (`cell#8`). Default: `"cell"`.
    pub owner_cell_display_name: String,
    /// Multiplier and unit name for time values. Default: 1 second.
    pub time_units: UnitData,
    /// Plots already in `.simularium` format.
    pub plots: Vec<Value>,
}

impl PhysicellData {
    /// Input with the Python defaults for everything but the two required
    /// values: the time between outputs and the files.
    pub fn new(timestep: f64, output_files: Vec<InputFileData>) -> Self {
        Self {
            timestep,
            output_files,
            meta_data: MetaData::default(),
            nth_timestep_to_read: 1,
            display_data: IndexMap::new(),
            phase_names: IndexMap::new(),
            max_owner_cells: None,
            owner_cell_display_name: "cell".to_string(),
            time_units: UnitData::seconds(),
            plots: Vec::new(),
        }
    }

    /// Sets the metadata.
    pub fn with_meta_data(mut self, meta_data: MetaData) -> Self {
        self.meta_data = meta_data;
        self
    }

    /// Sets which timesteps to read: every Nth.
    pub fn with_nth_timestep_to_read(mut self, nth_timestep_to_read: usize) -> Self {
        self.nth_timestep_to_read = nth_timestep_to_read;
        self
    }

    /// Sets the display data, keyed by cell type ID.
    pub fn with_display_data(mut self, display_data: IndexMap<i64, DisplayData>) -> Self {
        self.display_data = display_data;
        self
    }

    /// Sets the display name of one phase of one cell type.
    pub fn with_phase_name(
        mut self,
        cell_type_id: i64,
        phase_id: i64,
        name: impl Into<String>,
    ) -> Self {
        // `entry(key).or_default()` is "get the inner map, creating an empty
        // one first if the key is new" (Python: `dict.setdefault(key, {})`).
        self.phase_names
            .entry(cell_type_id)
            .or_default()
            .insert(phase_id, name.into());
        self
    }

    /// Turns on sphere groups: cells with a type ID of at least
    /// `max_owner_cells` are drawn as subcells of an owner cell.
    pub fn with_max_owner_cells(mut self, max_owner_cells: i64) -> Self {
        self.max_owner_cells = Some(max_owner_cells);
        self
    }

    /// Sets the display name for sphere group agents.
    pub fn with_owner_cell_display_name(mut self, name: impl Into<String>) -> Self {
        self.owner_cell_display_name = name.into();
        self
    }

    /// Sets the time units.
    pub fn with_time_units(mut self, time_units: UnitData) -> Self {
        self.time_units = time_units;
        self
    }

    /// Sets the plots.
    pub fn with_plots(mut self, plots: Vec<Value>) -> Self {
        self.plots = plots;
        self
    }
}
