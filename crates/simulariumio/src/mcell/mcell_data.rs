//! Python: `mcell/mcell_data.py`

use crate::data::{DisplayData, InputFileData, MetaData};
use indexmap::IndexMap;
use serde_json::Value;

/// Everything needed to convert an MCell trajectory.
///
/// ```
/// use simulariumio::InputFileData;
/// use simulariumio::mcell::McellData;
///
/// let data_model = InputFileData::new("{\"mcell\": {}}").unwrap();
/// // one frame without molecules: just the 4-byte header
/// let frame = InputFileData::new(vec![1u8, 0, 0, 0])
///     .unwrap()
///     .with_path("Scene.cellbin.0.dat");
/// let input = McellData::new(data_model, vec![frame])
///     .with_nth_timestep_to_read(10)
///     .with_surface_mol_rotation_angle(0.0);
/// assert_eq!(input.nth_timestep_to_read, 10);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct McellData {
    /// The contents of the data model JSON file, e.g.
    /// `Scene.data_model.00.json` (Python: `path_to_data_model_json`).
    pub data_model_json: InputFileData,
    /// The binary visualization files, one per time step, e.g.
    /// `Scene.cellbin.0000.dat` (Python: `path_to_binary_files`, a directory).
    ///
    /// **Each file needs its name** in [`InputFileData::file_path`] (set it
    /// with `with_path`; a full path is fine): the number before `.dat` is
    /// the time step. As in Python, files whose name does not end in `.dat`
    /// or contains `ascii` are skipped, so the whole output folder can be
    /// passed. The order of the list does not matter for the frames (they
    /// are sorted by time step); it only decides which molecule gets which
    /// random angle when [`surface_mol_rotation_angle`] is not set.
    ///
    /// [`surface_mol_rotation_angle`]: McellData::surface_mol_rotation_angle
    pub binary_files: Vec<InputFileData>,
    /// Box size, scale factor, camera defaults, titles. Without a box size
    /// the simulation's partition boundaries from the data model are used.
    pub meta_data: MetaData,
    /// Visualize every Nth time step: with 10, only the files whose number is
    /// a multiple of 10 are read. Default: 1 (all of them).
    pub nth_timestep_to_read: usize,
    /// The molecule names from the MCell data mapped to display names and
    /// rendering info. Default: the MCell name, the radius from the data
    /// model's display scale, spheres in default colors.
    pub display_data: IndexMap<String, DisplayData>,
    /// The angle, in radians, by which every surface molecule is turned
    /// around its membrane normal. `None` (the default): a random angle per
    /// molecule, see [`random_seed`](McellData::random_seed).
    pub surface_mol_rotation_angle: Option<f64>,
    /// Seed for the random angles used when `surface_mol_rotation_angle` is
    /// `None`. Not in Python, which uses numpy's unseeded global generator;
    /// the angles here are the ones Python produces after
    /// `numpy.random.seed(random_seed)`. Default: 0.
    pub random_seed: u32,
    /// Plots already in `.simularium` format.
    pub plots: Vec<Value>,
}

impl McellData {
    /// Input with the Python defaults: default metadata, every time step,
    /// no display data, random rotations for surface molecules, no plots.
    pub fn new(data_model_json: InputFileData, binary_files: Vec<InputFileData>) -> Self {
        Self {
            data_model_json,
            binary_files,
            meta_data: MetaData::default(),
            nth_timestep_to_read: 1,
            display_data: IndexMap::new(),
            surface_mol_rotation_angle: None,
            random_seed: 0,
            plots: Vec::new(),
        }
    }

    /// Sets the metadata.
    pub fn with_meta_data(mut self, meta_data: MetaData) -> Self {
        self.meta_data = meta_data;
        self
    }

    /// Sets which time steps to read: every `n`th.
    pub fn with_nth_timestep_to_read(mut self, n: usize) -> Self {
        self.nth_timestep_to_read = n;
        self
    }

    /// Sets the display data.
    pub fn with_display_data(mut self, display_data: IndexMap<String, DisplayData>) -> Self {
        self.display_data = display_data;
        self
    }

    /// Sets one rotation angle (radians) for all surface molecules.
    pub fn with_surface_mol_rotation_angle(mut self, angle: f64) -> Self {
        self.surface_mol_rotation_angle = Some(angle);
        self
    }

    /// Sets the seed for random surface molecule rotations.
    pub fn with_random_seed(mut self, seed: u32) -> Self {
        self.random_seed = seed;
        self
    }

    /// Sets the plots.
    pub fn with_plots(mut self, plots: Vec<Value>) -> Self {
        self.plots = plots;
        self
    }
}
