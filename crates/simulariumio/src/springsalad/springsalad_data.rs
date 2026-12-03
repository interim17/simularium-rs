//! Python: `springsalad/springsalad_data.py`

use crate::data::{DisplayData, InputFileData, MetaData};
use indexmap::IndexMap;
use serde_json::Value;

/// Everything needed to convert a SpringSaLaD trajectory.
///
/// There are no unit settings: SpringSaLaD always writes seconds and
/// nanometers.
///
/// ```
/// use simulariumio::InputFileData;
/// use simulariumio::springsalad::SpringsaladData;
///
/// let text = "SceneNumber\t0\tCurrentTime\t0.0\nID\t7\t2.0\tGREEN\t1.0\t2.0\t3.0\n";
/// let input = SpringsaladData::new(InputFileData::new(text).unwrap()).with_draw_bonds(false);
/// assert!(!input.draw_bonds);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct SpringsaladData {
    /// The contents of the text file named
    /// `[model name]_SIM_VIEW_[run name].txt`.
    pub sim_view_txt_file: InputFileData,
    /// Box size, scale factor, camera defaults, titles. Without a box size
    /// here, the one in the file is used.
    pub meta_data: MetaData,
    /// The particle type name from the SpringSaLaD data mapped to display
    /// names and rendering info for that type. Default: the SpringSaLaD
    /// name and radius, spheres in default colors.
    pub display_data: IndexMap<String, DisplayData>,
    /// Draw lines connecting bonded particles? Default: true.
    pub draw_bonds: bool,
    /// Plots already in `.simularium` format.
    pub plots: Vec<Value>,
}

impl SpringsaladData {
    /// Input with the Python defaults: default metadata, no display data,
    /// bonds drawn, no plots.
    pub fn new(sim_view_txt_file: InputFileData) -> Self {
        Self {
            sim_view_txt_file,
            meta_data: MetaData::default(),
            display_data: IndexMap::new(),
            draw_bonds: true,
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

    /// Sets whether to draw lines connecting bonded particles.
    pub fn with_draw_bonds(mut self, draw_bonds: bool) -> Self {
        self.draw_bonds = draw_bonds;
        self
    }

    /// Sets the plots.
    pub fn with_plots(mut self, plots: Vec<Value>) -> Self {
        self.plots = plots;
        self
    }
}
