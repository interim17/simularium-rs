//! Python: `data_objects/trajectory_data.py`

use super::{AgentData, Axis, DimensionData, DisplayData, MetaData, ModelMetaData, UnitData};
use crate::constants::DEFAULT_BOX_SIZE;
use crate::error::{Result, SimulariumError};
use crate::file_format::SimulariumFile;
use indexmap::IndexMap;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// A whole trajectory: simulation outputs plus plot data. This is the common
/// in-memory form every engine converter produces and every writer consumes.
///
/// `#[derive(PartialEq)]` compares field by field using each field's own
/// `==`, and those are tolerant of float noise (see `AgentData`), so two
/// trajectories are equal when they describe the same thing.
#[derive(Debug, Clone, PartialEq)]
pub struct TrajectoryData {
    /// Box size, scale factor, camera defaults, titles.
    pub meta_data: MetaData,
    /// Data for each agent at each timestep.
    pub agent_data: AgentData,
    /// Multiplier and unit name for time values. Default: 1 second.
    pub time_units: UnitData,
    /// Multiplier and unit name for spatial values. Default: 1 meter.
    pub spatial_units: UnitData,
    /// Plots, already in the `.simularium` format (raw JSON objects).
    pub plots: Vec<Value>,
}

impl TrajectoryData {
    /// A trajectory with default units (seconds, meters) and no plots.
    pub fn new(meta_data: MetaData, agent_data: AgentData) -> Self {
        Self {
            meta_data,
            agent_data,
            time_units: UnitData::seconds(),
            spatial_units: UnitData::meters(),
            plots: Vec::new(),
        }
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

    /// Creates `TrajectoryData` from the contents of a `.simularium` file
    /// (Python: `TrajectoryData.from_buffer_data`). `display_data`, keyed by
    /// type ID, supplies display data for types the file has no geometry for.
    ///
    /// The file must be at the current trajectory info version; see
    /// [`crate::readers::update_trajectory_info_version`].
    pub fn from_buffer_data(
        buffer_data: &SimulariumFile,
        display_data: &IndexMap<usize, DisplayData>,
    ) -> Result<Self> {
        let info = &buffer_data.trajectory_info;
        let unit = |unit_info: &Option<crate::file_format::UnitInfo>, field: &str| match unit_info {
            Some(unit_info) => UnitData::new(&unit_info.name, unit_info.magnitude),
            None => Err(SimulariumError::missing(field)),
        };
        let meta_data = MetaData {
            box_size: Some(info.size.map_or(DEFAULT_BOX_SIZE, Into::into)),
            // Python passes the trajectory info to `CameraData.from_dict`,
            // which looks for the web form's key names, so the camera stored
            // in a file is silently replaced by the default one. Reading
            // `cameraDefault` is a deliberate fix.
            camera_defaults: match &info.camera_default {
                Some(camera) => super::CameraData {
                    position: camera.position.into(),
                    look_at_position: camera.look_at_position.into(),
                    up_vector: camera.up_vector.into(),
                    fov_degrees: camera.fov_degrees,
                },
                None => super::CameraData::default(),
            },
            // The scale has already been applied to the stored positions.
            scale_factor: Some(1.0),
            trajectory_title: info.trajectory_title.clone().unwrap_or_default(),
            model_meta_data: match &info.model_info {
                Some(model_info) if !model_info.is_null() => ModelMetaData::from_dict(model_info)?,
                _ => ModelMetaData::default(),
            },
        };
        Ok(Self {
            meta_data,
            agent_data: AgentData::from_buffer_data(buffer_data, display_data)?,
            time_units: unit(&info.time_units, "timeUnits")?,
            spatial_units: unit(&info.spatial_units, "spatialUnits")?,
            plots: buffer_data.plot_data.data.clone(),
        })
    }

    /// Adds the agents of `new_agents` to every timestep of this trajectory,
    /// generating new unique IDs where they would clash with existing ones
    /// (Python: `TrajectoryData.append_agents`). Both must have the same
    /// number of timesteps.
    pub fn append_agents(&mut self, new_agents: &AgentData) -> Result<()> {
        self.agent_data.validate()?;
        new_agents.validate()?;
        let current = self.agent_data.get_dimensions();
        let added = new_agents.get_dimensions();
        // fails if the numbers of timesteps differ
        current.add(&added, Axis::Agents)?;
        let total_steps = current.total_steps;

        // Make room: enough columns for the busiest combined timestep, and
        // subpoints as deep as the deeper of the two.
        let max_agents = (0..total_steps)
            .map(|t| self.agent_data.n_agents[t] + new_agents.n_agents[t])
            .max()
            .unwrap_or(0);
        let mut ids_in_use: HashSet<i64> = self
            .agent_data
            .unique_ids
            .as_slice()
            .iter()
            .copied()
            .collect();
        self.agent_data.resize(DimensionData {
            total_steps: self.agent_data.times.len(),
            max_agents: max_agents.max(current.max_agents),
            max_subpoints: current.max_subpoints.max(added.max_subpoints),
        });

        // old ID of a new agent -> the ID it gets here. An agent keeps the
        // same new ID in every timestep.
        let mut new_ids: HashMap<i64, i64> = HashMap::new();
        let result = &mut self.agent_data;
        for t in 0..total_steps {
            for a in 0..new_agents.n_agents[t] {
                let target = result.n_agents[t] + a;
                let raw_id = new_agents.unique_ids[(t, a)];
                // `entry(...).or_insert_with(...)`: look the key up, and only
                // if it is missing run the closure to compute and store a value.
                let unique_id = *new_ids.entry(raw_id).or_insert_with(|| {
                    let mut candidate = raw_id;
                    while ids_in_use.contains(&candidate) {
                        candidate += 1;
                    }
                    ids_in_use.insert(candidate);
                    candidate
                });
                result.unique_ids[(t, target)] = unique_id;
                result.viz_types[(t, target)] = new_agents.viz_types[(t, a)];
                result.positions[(t, target)].copy_from_slice(&new_agents.positions[(t, a)]);
                result.radii[(t, target)] = new_agents.radii[(t, a)];
                result.rotations[(t, target)].copy_from_slice(&new_agents.rotations[(t, a)]);
                let subpoints = new_agents.agent_subpoints(t, a);
                result.n_subpoints[(t, target)] = subpoints.len();
                result.subpoints[(t, target)][..subpoints.len()].copy_from_slice(subpoints);
                // `truncate` drops any stale names beyond the real agents so the
                // new name lands at the same index as the new values.
                result.types[t].truncate(target);
                result.types[t].push(new_agents.types[t][a].clone());
            }
            result.n_agents[t] += new_agents.n_agents[t];
        }
        // like Python's `dict.update`: new entries win
        for (type_name, display) in &new_agents.display_data {
            result
                .display_data
                .insert(type_name.clone(), display.clone());
        }
        Ok(())
    }
}
