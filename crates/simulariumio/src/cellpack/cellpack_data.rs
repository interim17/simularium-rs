//! Python: `cellpack/cellpack_data.py`

use crate::data::{DisplayData, DisplayType, InputFileData, MetaData, UnitData};
use crate::error::{Result, SimulariumError};
use indexmap::IndexMap;
use serde_json::Value;

/// The handedness of a coordinate system (Python: `HAND_TYPE`). cellPACK
/// data can be in either; it decides how rotations are converted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HandType {
    Right,
    Left,
}

impl HandType {
    /// The name used in Python and in the engine options: `"RIGHT"` or `"LEFT"`.
    pub fn as_str(self) -> &'static str {
        match self {
            HandType::Right => "RIGHT",
            HandType::Left => "LEFT",
        }
    }

    /// Parses `"RIGHT"` or `"LEFT"`, ignoring case.
    pub fn from_name(name: &str) -> Result<Self> {
        match name.to_uppercase().as_str() {
            "RIGHT" => Ok(HandType::Right),
            "LEFT" => Ok(HandType::Left),
            _ => Err(SimulariumError::data(format!(
                "'{name}' is not a handedness, use \"RIGHT\" or \"LEFT\""
            ))),
        }
    }
}

/// Everything needed to convert a cellPACK packing result.
///
/// ```
/// use simulariumio::cellpack::{CellpackData, HandType};
/// use simulariumio::{DisplayType, InputFileData};
///
/// let results = InputFileData::new("{\"cytoplasme\": {\"ingredients\": {}}}").unwrap();
/// let recipe = InputFileData::new("{\"recipe\": {}, \"options\": {}}").unwrap();
/// let input = CellpackData::new(results, recipe)
///     .with_geometry_type(DisplayType::Obj)
///     .with_handedness(HandType::Left);
/// assert_eq!(input.geometry_type, DisplayType::Obj);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct CellpackData {
    /// The contents of the cellPACK results JSON file.
    pub results_file: InputFileData,
    /// The contents of the cellPACK recipe JSON file that produced the
    /// results (Python: `recipe_file_path`, a path).
    pub recipe_file: InputFileData,
    /// The ingredient files that the recipe refers to with
    /// `{"include": "<file name>"}`, each **with its name** in
    /// [`InputFileData::file_path`]. Not in Python, where the `cellpack`
    /// package finds or downloads them. A reference is matched by its full
    /// text or by file name alone, so `autoPACKserver/recipes/snake.json`
    /// finds a file passed as `snake.json`. Default: none.
    pub include_files: Vec<InputFileData>,
    /// Box size, scale factor, camera defaults, titles. A scale factor is
    /// relative to cellPACK's own units: it is multiplied by 0.1 for the
    /// conversion to Simularium. The camera is always set from the recipe's
    /// bounding box.
    pub meta_data: MetaData,
    /// Display overrides per ingredient name, for example to draw all
    /// ingredients as PDB structures except a few.
    pub display_data: IndexMap<String, DisplayData>,
    /// The display type to use for the ingredients without an override.
    /// `Pdb` uses each ingredient's PDB name, `Obj` its mesh file; with any
    /// other type ingredients are spheres, or fibers if they are of the
    /// `Grow` kind. Default: `Pdb`.
    pub geometry_type: DisplayType,
    /// Multiplier and unit name for time values. Default: 1 second.
    pub time_units: UnitData,
    /// Multiplier and unit name for spatial values (positions, radii, box
    /// size). Default: 1 meter.
    pub spatial_units: UnitData,
    /// Plots already in `.simularium` format.
    pub plots: Vec<Value>,
    /// The handedness of the data's coordinate system, for ingredients
    /// whose recipe has no `coordsystem`. Default: right.
    pub handedness: HandType,
    /// The base URL for mesh files with the `Obj` geometry type: an
    /// ingredient's URL is this plus its mesh file name plus `.obj`.
    /// Default (`None`): every mesh gets the URL of cellPACK's geometry
    /// folder on GitHub, without a file name (an upstream quirk).
    pub geometry_url: Option<String>,
}

impl CellpackData {
    /// Input with the Python defaults: no included files, default metadata,
    /// no display data, PDB geometry, seconds and meters, no plots,
    /// right-handed, the default geometry URL.
    pub fn new(results_file: InputFileData, recipe_file: InputFileData) -> Self {
        Self {
            results_file,
            recipe_file,
            include_files: Vec::new(),
            meta_data: MetaData::default(),
            display_data: IndexMap::new(),
            geometry_type: DisplayType::Pdb,
            time_units: UnitData::seconds(),
            spatial_units: UnitData::meters(),
            plots: Vec::new(),
            handedness: HandType::Right,
            geometry_url: None,
        }
    }

    /// Sets the ingredient files the recipe includes.
    pub fn with_include_files(mut self, include_files: Vec<InputFileData>) -> Self {
        self.include_files = include_files;
        self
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

    /// Sets the display type for ingredients.
    pub fn with_geometry_type(mut self, geometry_type: DisplayType) -> Self {
        self.geometry_type = geometry_type;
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

    /// Sets the handedness of the coordinate system.
    pub fn with_handedness(mut self, handedness: HandType) -> Self {
        self.handedness = handedness;
        self
    }

    /// Sets the base URL for mesh files.
    pub fn with_geometry_url(mut self, geometry_url: impl Into<String>) -> Self {
        self.geometry_url = Some(geometry_url.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_handedness() {
        assert_eq!(HandType::from_name("LEFT").unwrap(), HandType::Left);
        assert_eq!(HandType::from_name("right").unwrap(), HandType::Right);
        assert!(HandType::from_name("up").is_err());
        assert_eq!(HandType::Left.as_str(), "LEFT");
    }
}
