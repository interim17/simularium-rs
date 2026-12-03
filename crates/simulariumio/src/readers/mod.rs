//! Reading `.simularium` files back into a [`TrajectoryData`].
//!
//! Python: `file_converter.py` (`FileConverter`) and the `readers` package.
//! Both file flavours end up as the same [`SimulariumFile`] structure, which
//! is then turned into the in-memory data objects.

pub mod binary;

use crate::constants::current_version;
use crate::data::{DisplayData, InputFileData, TrajectoryData, UnitData};
use crate::error::{Result, SimulariumError};
use crate::file_format::{SimulariumFile, UnitInfo};
use indexmap::IndexMap;

/// Parses the contents of a JSON `.simularium` file.
pub fn load_json(file_contents: &str) -> Result<SimulariumFile> {
    // `serde_json::from_str::<T>` parses AND checks the shape against the
    // struct definitions in `file_format.rs`; its error says what is missing
    // or mistyped and where. `map_err` converts that into our error type.
    serde_json::from_str(file_contents).map_err(|error| {
        SimulariumError::input(format!("not a valid simularium JSON file: {error}"))
    })
}

/// Parses the contents of a `.simularium` file of either flavour, deciding by
/// the first bytes whether it is binary or JSON. The result is exactly what
/// the file holds; no version upgrade is applied.
pub fn load_buffer_data(input_file: &InputFileData) -> Result<SimulariumFile> {
    if input_file.is_binary() {
        binary::load_binary(input_file.as_bytes())
    } else {
        load_json(input_file.as_text()?)
    }
}

/// Updates the trajectory info block of an older file to the current version,
/// in place (Python: `FileConverter.update_trajectory_info_version`).
///
/// - version 1 stored the spatial unit as `spatialUnitFactorMeters` and had
///   no time unit; version 2 has `spatialUnits` and `timeUnits`;
/// - everything version 3 added is optional.
pub fn update_trajectory_info_version(data: &mut SimulariumFile) -> Result<()> {
    let info = &mut data.trajectory_info;
    if info.version <= 1 {
        // `take()` moves the value out of the Option and leaves `None` behind,
        // which also removes the obsolete key from the structure.
        let spatial_units = match info.spatial_unit_factor_meters.take() {
            Some(factor) => UnitData::new("m", factor)?,
            None => UnitData::meters(),
        };
        info.spatial_units = Some(UnitInfo {
            magnitude: spatial_units.magnitude(),
            name: spatial_units.name().to_string(),
        });
        info.time_units = Some(UnitInfo {
            magnitude: 1.0,
            name: "s".to_string(),
        });
    }
    if info.version < current_version::TRAJECTORY_INFO {
        info.version = current_version::TRAJECTORY_INFO;
    }
    Ok(())
}

/// Loads a `.simularium` file (JSON or binary, any trajectory info version)
/// into a [`TrajectoryData`] (Python: `FileConverter(input_file, display_data)`).
///
/// `display_data`, keyed by type ID, supplies names and geometry for agent
/// types the file has no geometry for (files older than version 3). Pass an
/// empty map if there is nothing to add.
pub fn read_simularium(
    input_file: &InputFileData,
    display_data: &IndexMap<usize, DisplayData>,
) -> Result<TrajectoryData> {
    let mut buffer_data = load_buffer_data(input_file)?;
    update_trajectory_info_version(&mut buffer_data)?;
    TrajectoryData::from_buffer_data(&buffer_data, display_data)
}
