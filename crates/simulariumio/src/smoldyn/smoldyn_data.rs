//! Python: `smoldyn/smoldyn_data.py`

use crate::data::{DisplayData, InputFileData, MetaData, UnitData, unpack_display_data};
use crate::error::{Result, SimulariumError};
use crate::util::json_str_or;
use indexmap::IndexMap;
use serde_json::Value;

/// Everything needed to convert a Smoldyn trajectory.
///
/// ```
/// use simulariumio::{InputFileData, UnitData};
/// use simulariumio::smoldyn::SmoldynData;
///
/// let file = InputFileData::new("0 0\nS(solution) 0.1 0.2 500\n").unwrap();
/// let input = SmoldynData::new(file)
///     .with_spatial_units(UnitData::new("nm", 1.0).unwrap())
///     .with_center(false);
/// assert!(!input.center);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct SmoldynData {
    /// The contents of the Smoldyn output text file. Generate it by adding to
    /// your Smoldyn config file:
    ///
    /// ```text
    /// output_files output.txt
    /// cmd n 1 executiontime output.txt
    /// cmd n 1 listmols output.txt
    /// ```
    pub smoldyn_file: InputFileData,
    /// Box size, scale factor, camera defaults, titles.
    pub meta_data: MetaData,
    /// The particle type name from the Smoldyn data mapped to display names
    /// and rendering info for that type. Default: the Smoldyn name, radius
    /// 1.0, spheres in default colors.
    pub display_data: IndexMap<String, DisplayData>,
    /// Multiplier and unit name for time values. Default: 1 second.
    pub time_units: UnitData,
    /// Multiplier and unit name for spatial values (positions, radii, box
    /// size). Default: 1 meter.
    pub spatial_units: UnitData,
    /// Plots already in `.simularium` format.
    pub plots: Vec<Value>,
    /// Center the spatial values around the origin during conversion?
    /// Default: true.
    pub center: bool,
}

impl SmoldynData {
    /// Input with the Python defaults: default metadata, no display data,
    /// seconds and meters, no plots, centered.
    pub fn new(smoldyn_file: InputFileData) -> Self {
        Self {
            smoldyn_file,
            meta_data: MetaData::default(),
            display_data: IndexMap::new(),
            time_units: UnitData::seconds(),
            spatial_units: UnitData::meters(),
            plots: Vec::new(),
            center: true,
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

    /// Sets whether to center the data around the origin.
    pub fn with_center(mut self, center: bool) -> Self {
        self.center = center;
        self
    }

    /// Creates `SmoldynData` from the JSON the web form produces, as defined
    /// in upstream's `ui-templates/smoldyn_data.json`
    /// (Python: `SmoldynData.from_dict`):
    ///
    /// ```json
    /// {
    ///   "fileContents": { "fileContents": "<the file's text>" },
    ///   "trajectoryTitle": "...", "metaData": { ... },
    ///   "displayData": { "0": { "<smoldyn name>": { ... } } },
    ///   "timeUnits": { "name": "s", "magnitude": 1 },
    ///   "spatialUnits": { "name": "m", "magnitude": 1 }
    /// }
    /// ```
    ///
    /// Only `fileContents` is required. Python also accepts a `filePath`
    /// there and opens the file; this crate does not touch the file system,
    /// so the caller must read the file and pass its contents.
    pub fn from_dict(smoldyn_info: &Value) -> Result<Self> {
        let contents = smoldyn_info
            .get("fileContents")
            .and_then(|file_info| file_info.get("fileContents"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                SimulariumError::data(
                    "File contents must be provided to create a SmoldynData object",
                )
            })?;
        let mut result = Self::new(InputFileData::new(contents)?);
        if let Some(display_data) = smoldyn_info.get("displayData") {
            result.display_data = unpack_display_data(display_data)?;
        }
        if let Some(units) = smoldyn_info.get("spatialUnits") {
            result.spatial_units = UnitData::from_dict(Some(units), Some("meter"), 1.0)?;
        }
        if let Some(units) = smoldyn_info.get("timeUnits") {
            result.time_units = UnitData::from_dict(Some(units), Some("second"), 1.0)?;
        }
        result.meta_data = MetaData::from_dict(smoldyn_info.get("metaData"))?;
        result.meta_data.trajectory_title = json_str_or(smoldyn_info, "trajectoryTitle", "")?;
        Ok(result)
    }
}
