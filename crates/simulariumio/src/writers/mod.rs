//! Turning a [`TrajectoryData`] into `.simularium` file contents.
//!
//! Python: the `simulariumio.writers` package. This file holds what the
//! Python base class `Writer` provides to both writers; [`json`] and
//! [`binary`] build the two file flavours on top of it.
//!
//! Nothing here touches the file system: the writers return a `String` or
//! bytes and the caller decides where they go.

pub mod binary;
pub mod json;

use crate::constants::{
    DEFAULT_BOX_SIZE, MAX_AGENT_ID, VALUES_PER_3D_POINT, current_version, spatial_buffer, viz_type,
};
use crate::data::{AgentData, DisplayData, DisplayType, ModelMetaData, TrajectoryData};
use crate::error::{Result, SimulariumError};
use crate::file_format::{CameraInfo, SimulariumFile, TrajectoryInfo, TypeMapping, UnitInfo};
use crate::util::round_sig;
use indexmap::IndexMap;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// Rounds the timestep to 4 significant figures (Python: `_format_timestep`).
fn format_timestep(number: f64) -> f64 {
    round_sig(number, 4)
}

/// Builds the `trajectoryInfo` block for the trajectory.
pub fn get_trajectory_info(
    trajectory_data: &TrajectoryData,
    total_steps: usize,
    type_mapping: TypeMapping,
) -> TrajectoryInfo {
    let meta_data = &trajectory_data.meta_data;
    let times = &trajectory_data.agent_data.times;
    let unit_info = |units: &crate::data::UnitData| UnitInfo {
        magnitude: units.magnitude(),
        name: units.name().to_string(),
    };
    TrajectoryInfo {
        version: current_version::TRAJECTORY_INFO,
        time_units: Some(unit_info(&trajectory_data.time_units)),
        time_step_size: format_timestep(if total_steps > 1 && times.len() > 1 {
            times[1] - times[0]
        } else {
            0.0
        }),
        total_steps,
        spatial_units: Some(unit_info(&trajectory_data.spatial_units)),
        spatial_unit_factor_meters: None,
        // Python crashes when no box size was ever set; fall back to the default.
        size: Some(meta_data.box_size.unwrap_or(DEFAULT_BOX_SIZE).into()),
        camera_default: Some(CameraInfo {
            position: meta_data.camera_defaults.position.into(),
            look_at_position: meta_data.camera_defaults.look_at_position.into(),
            up_vector: meta_data.camera_defaults.up_vector.into(),
            fov_degrees: meta_data.camera_defaults.fov_degrees,
        }),
        type_mapping,
        // `then(...)` turns a condition into an Option: Some(value) if true.
        trajectory_title: (!meta_data.trajectory_title.is_empty())
            .then(|| meta_data.trajectory_title.clone()),
        model_info: (!meta_data.model_meta_data.is_default())
            .then(|| model_info_json(&meta_data.model_meta_data)),
    }
}

/// The `modelInfo` block: only the fields that are set, in a fixed order
/// (Python: `dict(model_meta_data)`).
fn model_info_json(model: &ModelMetaData) -> Value {
    let fields = [
        ("title", &model.title),
        ("version", &model.version),
        ("authors", &model.authors),
        ("description", &model.description),
        ("doi", &model.doi),
        ("sourceCodeUrl", &model.source_code_url),
        ("sourceCodeLicenseUrl", &model.source_code_license_url),
        ("inputDataUrl", &model.input_data_url),
        ("rawOutputDataUrl", &model.raw_output_data_url),
    ];
    let mut map = Map::new();
    for (key, value) in fields {
        if !value.is_empty() {
            map.insert(key.to_string(), Value::String(value.clone()));
        }
    }
    Value::Object(map)
}

/// The number of values needed to hold one frame of `AgentData`
/// (Python: `_get_frame_buffer_size`).
pub fn get_frame_buffer_size(time_index: usize, agent_data: &AgentData) -> usize {
    let n_agents = agent_data.n_agents[time_index];
    let mut buffer_size = spatial_buffer::MIN_VALUES_PER_AGENT * n_agents;
    for agent_index in 0..n_agents {
        let n_subpoints = agent_data.n_subpoints[(time_index, agent_index)];
        if n_subpoints > 0 {
            buffer_size += n_subpoints;
            if agent_data.draw_fiber_points {
                // room for a sphere at every other fiber point
                buffer_size +=
                    spatial_buffer::MIN_VALUES_PER_AGENT * n_subpoints.div_ceil(6).max(1);
            }
        }
    }
    buffer_size
}

/// Bookkeeping for the unique IDs given to the extra spheres drawn at fiber
/// points (`draw_fiber_points`), so that a sphere keeps its ID from frame to
/// frame and never collides with a real agent's ID.
#[derive(Debug, Default)]
pub struct FiberPointIds {
    /// "raw" ID computed from the fiber's ID and the point index -> final ID
    ids: HashMap<i64, i64>,
    /// every ID already taken
    used: HashSet<i64>,
}

impl FiberPointIds {
    /// Starts with all the agent IDs of the trajectory marked as taken.
    pub fn for_agents(agent_data: &AgentData) -> Self {
        Self {
            ids: HashMap::new(),
            used: agent_data.unique_ids.as_slice().iter().copied().collect(),
        }
    }

    fn id_for(&mut self, raw_id: i64) -> i64 {
        if let Some(id) = self.ids.get(&raw_id) {
            return *id;
        }
        let mut id = raw_id;
        while self.used.contains(&id) {
            id += 100;
        }
        self.ids.insert(raw_id, id);
        self.used.insert(id);
        id
    }
}

/// Packs one frame of `AgentData` into the flat list of numbers the file
/// format stores (Python: `_get_frame_buffer`); the layout is described in
/// [`crate::constants::spatial_buffer`].
///
/// `display_data` must be the completed map from
/// [`AgentData::display_data_with_defaults`] and `type_ids` the IDs from
/// [`AgentData::get_type_ids_and_mapping`].
pub fn get_frame_buffer(
    time_index: usize,
    agent_data: &AgentData,
    type_ids: &[Vec<usize>],
    display_data: &IndexMap<String, DisplayData>,
    fiber_point_ids: &mut FiberPointIds,
) -> Vec<f64> {
    use spatial_buffer::*;
    let t = time_index;
    let mut result = vec![0.0; get_frame_buffer_size(t, agent_data)];
    let mut i = 0;
    for a in 0..agent_data.n_agents[t] {
        let type_id = type_ids[t][a] as f64;
        result[i + VIZ_TYPE_INDEX] = agent_data.viz_types[(t, a)];
        result[i + UID_INDEX] = agent_data.unique_ids[(t, a)] as f64;
        result[i + TID_INDEX] = type_id;
        result[i + POSX_INDEX..i + POSX_INDEX + VALUES_PER_3D_POINT]
            .copy_from_slice(&agent_data.positions[(t, a)]);
        result[i + ROTX_INDEX..i + ROTX_INDEX + VALUES_PER_3D_POINT]
            .copy_from_slice(&agent_data.rotations[(t, a)]);
        result[i + R_INDEX] = agent_data.radii[(t, a)];
        let subpoints = agent_data.agent_subpoints(t, a);
        result[i + NSP_INDEX] = subpoints.len() as f64;
        result[i + SP_INDEX..i + SP_INDEX + subpoints.len()].copy_from_slice(subpoints);
        i += MIN_VALUES_PER_AGENT + subpoints.len();

        // optionally draw a sphere at every other point of a fiber
        let is_fiber = display_data
            .get(&agent_data.types[t][a])
            .is_some_and(|display| display.display_type == DisplayType::Fiber);
        if subpoints.is_empty() || !agent_data.draw_fiber_points || !is_fiber {
            continue;
        }
        // `as_chunks::<3>()` views the values as a list of `[f64; 3]` points
        // (ignoring any incomplete one); `step_by(2)` keeps every other point.
        let (points, _incomplete) = subpoints.as_chunks::<VALUES_PER_3D_POINT>();
        for (p, point) in points.iter().enumerate().step_by(2) {
            let raw_id = 100 * (agent_data.unique_ids[(t, a)] + 1) + p as i64;
            result[i + VIZ_TYPE_INDEX] = viz_type::DEFAULT;
            result[i + UID_INDEX] = fiber_point_ids.id_for(raw_id) as f64;
            result[i + TID_INDEX] = type_id;
            result[i + POSX_INDEX..i + POSX_INDEX + VALUES_PER_3D_POINT].copy_from_slice(point);
            result[i + R_INDEX] = 0.5;
            i += MIN_VALUES_PER_AGENT;
        }
    }
    result
}

/// Checks that agent unique IDs fit in a 32 bit integer; the error names the
/// first one that does not (Python: `_validate_ids`).
pub fn validate_ids(trajectory_data: &TrajectoryData) -> Result<()> {
    let ids = trajectory_data.agent_data.unique_ids.as_slice();
    // `find` returns the first element matching the predicate, as an Option.
    match ids.iter().find(|uid| **uid > MAX_AGENT_ID) {
        Some(uid) => Err(SimulariumError::data(format!(
            "Agent IDs is larger than a 32 bit integer: {uid} "
        ))),
        None => Ok(()),
    }
}

/// For each frame of a file, checks that no two agents share a unique ID
/// (Python: `_check_agent_ids_are_unique_per_frame`, which returns `True` or
/// raises; here: `Ok(())` or an error naming the duplicate).
pub fn check_agent_ids_are_unique_per_frame(buffer_data: &SimulariumFile) -> Result<()> {
    for (time_index, frame) in buffer_data.spatial_data.bundle_data.iter().enumerate() {
        let data = &frame.data;
        let mut seen = HashSet::new();
        let mut index = 0;
        while index + spatial_buffer::NSP_INDEX < data.len() {
            let uid = data[index + spatial_buffer::UID_INDEX];
            // floats are not hashable (NaN != NaN); their bit patterns are
            if !seen.insert(uid.to_bits()) {
                return Err(SimulariumError::data(format!(
                    "found duplicate ID {uid} in frame {time_index} at index {}",
                    index + spatial_buffer::UID_INDEX
                )));
            }
            let n_subpoints = data[index + spatial_buffer::NSP_INDEX].max(0.0) as usize;
            index += spatial_buffer::MIN_VALUES_PER_AGENT + n_subpoints;
        }
    }
    Ok(())
}

/// For every agent, checks that it has subpoints exactly when its viz type
/// and display type are fiber. Returns a message describing the first
/// inconsistent agent, or an empty string if all agree
/// (Python: `_check_types_match_subpoints`).
pub fn check_types_match_subpoints(trajectory_data: &TrajectoryData) -> Result<String> {
    let agent_data = &trajectory_data.agent_data;
    agent_data.validate()?;
    for t in 0..agent_data.total_timesteps() {
        for a in 0..agent_data.n_agents[t] {
            let type_name = &agent_data.types[t][a];
            let has_subpoints = agent_data.n_subpoints[(t, a)] > 0;
            let viz = agent_data.viz_types[(t, a)];
            let prefix = format!(
                "Agent at index Time = {t}, Agent = {a}: Type {type_name} {} subpoints and ",
                if has_subpoints {
                    "has"
                } else {
                    "does not have"
                }
            );
            if has_subpoints != (viz == viz_type::FIBER) {
                return Ok(format!("{prefix}viz type is {viz:?}"));
            }
            if let Some(display) = agent_data.display_data.get(type_name) {
                let display_type = display.display_type;
                if display_type != DisplayType::None
                    && has_subpoints != (display_type == DisplayType::Fiber)
                {
                    return Ok(format!("{prefix}display type is {display_type}"));
                }
            }
        }
    }
    Ok(String::new())
}
