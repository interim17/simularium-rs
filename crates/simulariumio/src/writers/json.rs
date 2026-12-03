//! The JSON flavour of `.simularium` (Python: `writers/json_writer.py`).

use super::{FiberPointIds, get_frame_buffer, get_trajectory_info, validate_ids};
use crate::constants::current_version;
use crate::data::TrajectoryData;
use crate::error::Result;
use crate::file_format::{FrameInfo, PlotDataBlock, SimulariumFile, SpatialData};
use crate::python_json::to_python_json;
use serde_json::Value;

/// Shapes the trajectory for Simularium JSON: the three top-level blocks
/// `trajectoryInfo`, `spatialData` and `plotData`
/// (Python: `JsonWriter.format_trajectory_data`).
///
/// The argument is `&TrajectoryData`, a shared borrow: writing never modifies
/// the trajectory, and the caller keeps it.
pub fn format_trajectory_data(trajectory_data: &TrajectoryData) -> Result<SimulariumFile> {
    let agent_data = &trajectory_data.agent_data;
    // Also validates that the tables fit together.
    let display_data = agent_data.display_data_with_defaults()?;
    let total_steps = agent_data.total_timesteps();
    let (type_ids, type_mapping) = agent_data.get_type_ids_and_mapping(&display_data)?;

    // The extra spheres drawn at fiber points keep their IDs across frames,
    // so one ID book is shared by all frames.
    let mut fiber_point_ids = FiberPointIds::for_agents(agent_data);
    let bundle_data = (0..total_steps)
        .map(|time_index| FrameInfo {
            frame_number: time_index,
            time: agent_data.times[time_index],
            n_agents: None,
            data: get_frame_buffer(
                time_index,
                agent_data,
                &type_ids,
                &display_data,
                &mut fiber_point_ids,
            ),
        })
        .collect();

    Ok(SimulariumFile {
        trajectory_info: get_trajectory_info(trajectory_data, total_steps, type_mapping),
        spatial_data: SpatialData {
            version: current_version::SPATIAL_DATA,
            msg_type: 1,
            bundle_start: 0,
            bundle_size: total_steps,
            bundle_data,
        },
        plot_data: PlotDataBlock {
            version: current_version::PLOT_DATA,
            data: trajectory_data.plots.clone(),
        },
    })
}

/// The contents of a JSON `.simularium` file for the trajectory
/// (Python: `JsonWriter.save`, minus opening the file).
///
/// With `validate_ids`, first checks that agent IDs fit in 32 bits.
pub fn to_json_string(trajectory_data: &TrajectoryData, validate: bool) -> Result<String> {
    if validate {
        validate_ids(trajectory_data)?;
    }
    to_python_json(&format_trajectory_data(trajectory_data)?)
}

/// The contents of a standalone plot data JSON file
/// (Python: `JsonWriter.save_plot_data`).
pub fn plot_data_json(plots: &[Value]) -> Result<String> {
    to_python_json(&PlotDataBlock {
        version: current_version::PLOT_DATA,
        data: plots.to_vec(),
    })
}
