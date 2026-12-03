//! Read-only questions: which engines exist, and what is in this file?

use crate::error::CoreError;
use serde::{Deserialize, Serialize};
use simulariumio::{Engine, InputFileData, TrajectoryData, readers};
use ts_rs::TS;

// The conversion library describes engines with `&'static str` fields: cheap
// references to text baked into the program. Those cannot be *de*serialized
// (there is nowhere for incoming text to live), so the types below own their
// strings instead. It costs a few small copies when listing engines and
// lets the same structs travel in both directions.

/// One input file an engine converter reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InputFileDescription {
    /// The key to send the file under.
    pub key: String,
    pub description: String,
    /// Usual file extensions without the dot. Empty means any.
    pub extensions: Vec<String>,
    pub required: bool,
    /// True when this input stands for many files, such as one per timestep.
    pub multiple: bool,
}

/// One engine-specific option.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OptionDescription {
    /// The key to send the value under.
    pub key: String,
    pub description: String,
    /// The default value, as JSON text (for example `"true"` or `"1.0"`).
    pub default: String,
}

/// A simulation engine whose output can be converted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EngineDescription {
    /// Stable machine name, for example `"smoldyn"`.
    pub id: String,
    /// Human-readable name.
    pub name: String,
    pub description: String,
    /// The engine's website.
    pub url: String,
    pub input_files: Vec<InputFileDescription>,
    pub options: Vec<OptionDescription>,
}

/// Every engine this build can convert, in registration order.
pub fn list_engines() -> Vec<EngineDescription> {
    Engine::ALL
        .iter()
        .map(|engine| {
            let info = engine.info();
            EngineDescription {
                id: info.id.to_string(),
                name: info.name.to_string(),
                description: info.description.to_string(),
                url: info.url.to_string(),
                input_files: info
                    .input_files
                    .iter()
                    .map(|file| InputFileDescription {
                        key: file.key.to_string(),
                        description: file.description.to_string(),
                        // `&["txt"]` -> `vec!["txt".to_string()]`
                        extensions: file.extensions.iter().map(|ext| ext.to_string()).collect(),
                        required: file.required,
                        multiple: file.multiple,
                    })
                    .collect(),
                options: info
                    .options
                    .iter()
                    .map(|option| OptionDescription {
                        key: option.key.to_string(),
                        description: option.description.to_string(),
                        default: option.default.to_string(),
                    })
                    .collect(),
            }
        })
        .collect()
}

/// The headline facts about a trajectory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrajectorySummary {
    pub title: String,
    pub frame_count: u32,
    /// The largest number of agents in any one frame.
    pub max_agents: u32,
    /// Display names of the agent types, in order of first appearance.
    pub agent_types: Vec<String>,
    /// Time of the first and last frame, in `time_unit`s.
    pub start_time: f64,
    pub end_time: f64,
    /// For example `"s"` or `"ns"`.
    pub time_unit: String,
    /// For example `"m"` or `"nm"`.
    pub spatial_unit: String,
    pub box_size: [f64; 3],
    pub plot_count: u32,
}

impl TrajectorySummary {
    /// `pub(crate)`: visible inside this crate only (the convert module uses
    /// it too), but not part of the public API.
    pub(crate) fn of(data: &TrajectoryData) -> Self {
        let agents = &data.agent_data;
        let frame_count = agents.total_timesteps();

        // Collect type names in first-seen order, without duplicates.
        let mut agent_types: Vec<String> = Vec::new();
        for (frame, names) in agents.types.iter().take(frame_count).enumerate() {
            // Each frame's row may be padded beyond its real agent count.
            let in_use = agents.n_agents.get(frame).copied().unwrap_or(0);
            for name in names.iter().take(in_use) {
                if !agent_types.contains(name) {
                    agent_types.push(name.clone());
                }
            }
        }

        let times = &agents.times[..frame_count.min(agents.times.len())];
        Self {
            title: data.meta_data.trajectory_title.clone(),
            frame_count: frame_count as u32,
            max_agents: agents
                .n_agents
                .iter()
                .take(frame_count)
                .copied()
                .max()
                .unwrap_or(0) as u32,
            agent_types,
            // `.first()` / `.last()` return `Option`s: an empty list has neither.
            start_time: times.first().copied().unwrap_or(0.0),
            end_time: times.last().copied().unwrap_or(0.0),
            time_unit: data.time_units.to_string(),
            spatial_unit: data.spatial_units.to_string(),
            box_size: data
                .meta_data
                .box_size
                .unwrap_or(simulariumio::constants::DEFAULT_BOX_SIZE),
            plot_count: data.plots.len() as u32,
        }
    }
}

/// Reads a `.simularium` file (JSON or binary) and summarises it.
pub fn describe_file(contents: Vec<u8>) -> Result<TrajectorySummary, CoreError> {
    let file = InputFileData::new(contents)?;
    // The second argument lets a caller override display data by type id;
    // an empty map keeps what the file says.
    let data = readers::read_simularium(&file, &Default::default())?;
    Ok(TrajectorySummary::of(&data))
}
