//! The shape of a `.simularium` file, as Rust structs.
//!
//! The Python package builds and reads the file as nested dicts
//! (`buffer_data["trajectoryInfo"]["typeMapping"]`). Here the same structure
//! is spelled out as types, and `serde` generates the JSON conversion in both
//! directions. Compare with writing a TypeScript `interface` for a JSON
//! payload, except that the parsing/validation code is generated too.
//!
//! Attributes used below:
//! - `rename_all = "camelCase"`: Rust field `time_step_size` <-> JSON key `timeStepSize`.
//! - `default`: a missing key becomes the type's default (0, empty, `None`)
//!   instead of an error. Older file versions lack some keys.
//! - `skip_serializing_if = "Option::is_none"`: leave the key out when writing
//!   if there is no value, instead of writing `null`.
//!
//! The field ORDER is the order keys are written in, and matches the Python
//! writer, so files from both implementations read the same top to bottom.
//! See `file_format.md` in the upstream repository for the meaning of each key.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A whole `.simularium` file in JSON form (Python calls this "buffer data").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulariumFile {
    pub trajectory_info: TrajectoryInfo,
    pub spatial_data: SpatialData,
    #[serde(default)]
    pub plot_data: PlotDataBlock,
}

/// `{ "magnitude": 1.0, "name": "ns" }`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnitInfo {
    pub magnitude: f64,
    pub name: String,
}

/// `{ "x": .., "y": .., "z": .. }`
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vector3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

// `From` is the standard conversion trait. Implementing `From<[f64; 3]> for
// Vector3` lets callers write `Vector3::from(array)` or `array.into()`.
impl From<[f64; 3]> for Vector3 {
    fn from([x, y, z]: [f64; 3]) -> Self {
        Self { x, y, z }
    }
}

impl From<Vector3> for [f64; 3] {
    fn from(vector: Vector3) -> Self {
        [vector.x, vector.y, vector.z]
    }
}

/// The `cameraDefault` block.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraInfo {
    pub position: Vector3,
    pub look_at_position: Vector3,
    pub up_vector: Vector3,
    pub fov_degrees: f64,
}

/// The `geometry` block of one agent type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeometryInfo {
    /// `"SPHERE"`, `"FIBER"`, ... or `null`.
    pub display_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// One entry of `typeMapping`: what the agents with a given type ID are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeMappingEntry {
    pub name: String,
    /// Absent in files older than trajectory info version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<GeometryInfo>,
}

/// `typeMapping`: type ID (as a string key, e.g. `"0"`) to name and geometry.
/// An `IndexMap` so the entries stay in ID order rather than hash order.
pub type TypeMapping = IndexMap<String, TypeMappingEntry>;

/// The `trajectoryInfo` block: everything about the trajectory except the
/// positions themselves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrajectoryInfo {
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_units: Option<UnitInfo>,
    #[serde(default)]
    pub time_step_size: f64,
    #[serde(default)]
    pub total_steps: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spatial_units: Option<UnitInfo>,
    /// Version 1 files only: the size of one spatial unit in meters. Replaced
    /// by `spatialUnits` when the file is upgraded; never written.
    #[serde(default, skip_serializing)]
    pub spatial_unit_factor_meters: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Vector3>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_default: Option<CameraInfo>,
    #[serde(default)]
    pub type_mapping: TypeMapping,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trajectory_title: Option<String>,
    /// Model metadata, kept as raw JSON: only non-empty fields are present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_info: Option<Value>,
}

/// One frame of `bundleData`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameInfo {
    pub frame_number: usize,
    pub time: f64,
    /// Present when the frame was read from a binary file; never written to JSON.
    #[serde(default, skip_serializing)]
    pub n_agents: Option<usize>,
    /// The packed agents; see [`crate::constants::spatial_buffer`] for the layout.
    pub data: Vec<f64>,
}

/// The `spatialData` block: the frames.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpatialData {
    pub version: u32,
    /// Always 1 (a "trajectory frame" message in the viewer's protocol).
    #[serde(default = "default_msg_type")]
    pub msg_type: u32,
    #[serde(default)]
    pub bundle_start: usize,
    #[serde(default)]
    pub bundle_size: usize,
    pub bundle_data: Vec<FrameInfo>,
}

fn default_msg_type() -> u32 {
    1
}

/// The `plotData` block. Each plot is raw JSON (a Plotly-style object).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlotDataBlock {
    pub version: u32,
    #[serde(default)]
    pub data: Vec<Value>,
}

impl Default for PlotDataBlock {
    fn default() -> Self {
        Self {
            version: crate::constants::current_version::PLOT_DATA,
            data: Vec::new(),
        }
    }
}
