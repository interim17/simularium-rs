//! Python: `cytosim/cytosim_data.py`

use super::CytosimObjectInfo;
use crate::data::MetaData;
use indexmap::IndexMap;
use serde_json::Value;

/// Everything needed to convert a Cytosim trajectory.
///
/// There are no unit settings: Cytosim always writes seconds and
/// micrometers. There is no centering either.
///
/// ```
/// use simulariumio::InputFileData;
/// use simulariumio::cytosim::{CytosimData, CytosimObjectInfo};
///
/// let fibers = InputFileData::new("% frame 0\n% fiber f0:1\n 1 0 0 0\n 1 0 0 1\n").unwrap();
/// let input = CytosimData::new()
///     .with_object("fibers", CytosimObjectInfo::new(fibers))
///     .with_draw_fiber_points(true);
/// assert_eq!(input.object_info.len(), 1);
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CytosimData {
    /// Cytosim object type (`"fibers"`, `"solids"`, `"singles"` or
    /// `"couples"`) mapped to the info for reading and rendering agents of
    /// that type. The files are read in the order of this map.
    ///
    /// The key matters in two ways: a key containing "fiber" marks a fiber
    /// report (anything else is read as one object per line), and the key
    /// minus its last letter is the default display name ("solids" ->
    /// "solid1").
    pub object_info: IndexMap<String, CytosimObjectInfo>,
    /// Box size, scale factor, camera defaults, titles.
    pub meta_data: MetaData,
    /// In addition to drawing a line for each fiber, also draw spheres at
    /// every other point along it? Default: false.
    pub draw_fiber_points: bool,
    /// Plots already in `.simularium` format.
    pub plots: Vec<Value>,
}

impl CytosimData {
    /// Input without any objects yet and with the Python defaults: default
    /// metadata, no fiber points, no plots. Add objects with
    /// [`CytosimData::with_object`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds (or replaces) the info for one object type.
    pub fn with_object(mut self, object_type: impl Into<String>, info: CytosimObjectInfo) -> Self {
        self.object_info.insert(object_type.into(), info);
        self
    }

    /// Sets the metadata.
    pub fn with_meta_data(mut self, meta_data: MetaData) -> Self {
        self.meta_data = meta_data;
        self
    }

    /// Sets whether to draw spheres along each fiber.
    pub fn with_draw_fiber_points(mut self, draw_fiber_points: bool) -> Self {
        self.draw_fiber_points = draw_fiber_points;
        self
    }

    /// Sets the plots.
    pub fn with_plots(mut self, plots: Vec<Value>) -> Self {
        self.plots = plots;
        self
    }
}
