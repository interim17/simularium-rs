//! Python: `medyan/medyan_data.py`

use crate::data::{DisplayData, InputFileData, MetaData};
use indexmap::IndexMap;
use serde_json::Value;

/// Everything needed to convert a MEDYAN trajectory.
///
/// There are no unit settings: MEDYAN always writes seconds and nanometers.
///
/// The three `*_display_data` maps are keyed by MEDYAN's numeric type ID,
/// which is counted separately for filaments, linkers and motors (filament
/// type 0 and linker type 0 are different things). Python keeps them in one
/// dict of dicts; three named fields let the compiler check the spelling.
///
/// ```
/// use indexmap::IndexMap;
/// use simulariumio::{DisplayData, DisplayType, InputFileData};
/// use simulariumio::medyan::MedyanData;
///
/// let file = InputFileData::new("0 0 1 0 0\nFILAMENT 0 0 2\n0 0 0 10 0 0\n").unwrap();
/// let mut filaments = IndexMap::new();
/// filaments.insert(0, DisplayData::new("Actin", DisplayType::Fiber).with_radius(2.0));
/// let input = MedyanData::new(file)
///     .with_filament_display_data(filaments)
///     .with_center(false);
/// assert!(!input.center);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct MedyanData {
    /// The contents of the MEDYAN `snapshot.traj` output file.
    pub snapshot_file: InputFileData,
    /// Box size, scale factor, camera defaults, titles.
    pub meta_data: MetaData,
    /// MEDYAN type ID of filaments -> display name and rendering info.
    /// Default: the name "filament[type ID]", radius 1.0, default colors.
    pub filament_display_data: IndexMap<i64, DisplayData>,
    /// MEDYAN type ID of linkers -> display name and rendering info.
    /// Default: the name "linker[type ID]", radius 1.0, default colors.
    pub linker_display_data: IndexMap<i64, DisplayData>,
    /// MEDYAN type ID of motors -> display name and rendering info.
    /// Default: the name "motor[type ID]", radius 1.0, default colors.
    pub motor_display_data: IndexMap<i64, DisplayData>,
    /// Display names of linkers and motors for which to draw spheres (with
    /// twice the radius of the fiber) at the two end points, in addition to
    /// the line connecting them. Default: none.
    pub agents_with_endpoints: Vec<String>,
    /// Meant to also draw spheres at every other point along each fiber.
    /// **Has no effect**: the Python converter never reads this setting, and
    /// this port matches it. Default: false.
    pub draw_fiber_points: bool,
    /// Plots already in `.simularium` format.
    pub plots: Vec<Value>,
    /// Center the spatial values around the origin during conversion?
    /// Default: true.
    pub center: bool,
}

impl MedyanData {
    /// Input with the Python defaults: default metadata, no display data,
    /// no endpoints, no plots, centered.
    pub fn new(snapshot_file: InputFileData) -> Self {
        Self {
            snapshot_file,
            meta_data: MetaData::default(),
            filament_display_data: IndexMap::new(),
            linker_display_data: IndexMap::new(),
            motor_display_data: IndexMap::new(),
            agents_with_endpoints: Vec::new(),
            draw_fiber_points: false,
            plots: Vec::new(),
            center: true,
        }
    }

    /// Sets the metadata.
    pub fn with_meta_data(mut self, meta_data: MetaData) -> Self {
        self.meta_data = meta_data;
        self
    }

    /// Sets the display data for filaments, by MEDYAN type ID.
    pub fn with_filament_display_data(mut self, display_data: IndexMap<i64, DisplayData>) -> Self {
        self.filament_display_data = display_data;
        self
    }

    /// Sets the display data for linkers, by MEDYAN type ID.
    pub fn with_linker_display_data(mut self, display_data: IndexMap<i64, DisplayData>) -> Self {
        self.linker_display_data = display_data;
        self
    }

    /// Sets the display data for motors, by MEDYAN type ID.
    pub fn with_motor_display_data(mut self, display_data: IndexMap<i64, DisplayData>) -> Self {
        self.motor_display_data = display_data;
        self
    }

    /// Sets the display names of the linkers and motors to draw end points for.
    pub fn with_agents_with_endpoints(mut self, agents_with_endpoints: Vec<String>) -> Self {
        self.agents_with_endpoints = agents_with_endpoints;
        self
    }

    /// Sets `draw_fiber_points` (which has no effect, see the field).
    pub fn with_draw_fiber_points(mut self, draw_fiber_points: bool) -> Self {
        self.draw_fiber_points = draw_fiber_points;
        self
    }

    /// Sets the plots.
    pub fn with_plots(mut self, plots: Vec<Value>) -> Self {
        self.plots = plots;
        self
    }

    /// Sets whether to center the data around the origin.
    pub fn with_center(mut self, center: bool) -> Self {
        self.center = center;
        self
    }
}
