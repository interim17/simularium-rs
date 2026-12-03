//! Constants shared by the whole crate (Python: `simulariumio/constants.py`).
//!
//! Python groups related constants in classes (`V1_SPATIAL_BUFFER_STRUCT.UID_INDEX`).
//! The Rust equivalent is a module of `const` items, so the same value reads
//! `spatial_buffer::UID_INDEX`. The display-type enum lives in
//! [`crate::data::DisplayType`] next to `DisplayData`.

use crate::data::DimensionData;

/// Layout of one agent inside a frame's flat number buffer
/// (Python: `V1_SPATIAL_BUFFER_STRUCT`).
///
/// A frame is one long list of floats. Each agent occupies
/// `MIN_VALUES_PER_AGENT` values, followed by its subpoints (if any):
///
/// ```text
/// [viz type, unique id, type id, x, y, z, rot x, rot y, rot z, radius, n subpoints, subpoints...]
/// ```
pub mod spatial_buffer {
    pub const VIZ_TYPE_INDEX: usize = 0;
    /// Unique agent ID.
    pub const UID_INDEX: usize = 1;
    /// Type ID (key into `typeMapping`).
    pub const TID_INDEX: usize = 2;
    pub const POSX_INDEX: usize = 3;
    pub const POSY_INDEX: usize = 4;
    pub const POSZ_INDEX: usize = 5;
    pub const ROTX_INDEX: usize = 6;
    pub const ROTY_INDEX: usize = 7;
    pub const ROTZ_INDEX: usize = 8;
    /// Radius.
    pub const R_INDEX: usize = 9;
    /// Number of subpoint values that follow.
    pub const NSP_INDEX: usize = 10;
    /// Index of the first subpoint value, only meaningful if there are subpoints.
    pub const SP_INDEX: usize = 11;
    pub const MIN_VALUES_PER_AGENT: usize = 11;
}

/// How an agent is drawn at the coarsest level (Python: `VIZ_TYPE`).
pub mod viz_type {
    /// A normal agent (sphere, mesh, PDB...).
    pub const DEFAULT: f64 = 1000.0;
    /// A fiber, drawn through its subpoints.
    pub const FIBER: f64 = 1001.0;
}

/// How much to grow `AgentData` buffers by when the final size is not known
/// in advance (Python: `BUFFER_SIZE_INC`).
pub const BUFFER_SIZE_INC: DimensionData = DimensionData {
    total_steps: 1000,
    max_agents: 1000,
    max_subpoints: 100,
};

/// Camera defaults (Python: `DEFAULT_CAMERA_SETTINGS`).
pub mod default_camera {
    pub const CAMERA_POSITION: [f64; 3] = [0.0, 0.0, 120.0];
    pub const LOOK_AT_POSITION: [f64; 3] = [0.0, 0.0, 0.0];
    pub const UP_VECTOR: [f64; 3] = [0.0, 1.0, 0.0];
    pub const FOV_DEGREES: f64 = 75.0;
}

/// Default way to draw scatter plot data points.
pub const DEFAULT_PLOT_MODE: &str = "markers";

/// A 3D point is three numbers.
pub const VALUES_PER_3D_POINT: usize = 3;

/// Format version numbers written into every file (Python: `CURRENT_VERSION`).
pub mod current_version {
    pub const TRAJECTORY_INFO: u32 = 3;
    pub const SPATIAL_DATA: u32 = 1;
    pub const PLOT_DATA: u32 = 1;
}

/// Box size used when none is given.
pub const DEFAULT_BOX_SIZE: [f64; 3] = [100.0, 100.0, 100.0];

/// What a block of a binary `.simularium` file contains
/// (Python: `BINARY_BLOCK_TYPE`). The numbers are written into the file.
pub mod binary_block_type {
    pub const SPATIAL_DATA_JSON: u32 = 0;
    pub const TRAJ_INFO_JSON: u32 = 1;
    pub const PLOT_DATA_JSON: u32 = 2;
    pub const SPATIAL_DATA_BINARY: u32 = 3;
}

/// Layout numbers for the binary `.simularium` format (Python: `BINARY_SETTINGS`).
pub mod binary_settings {
    use super::binary_block_type;

    /// The first 16 bytes of every binary file.
    pub const FILE_IDENTIFIER: &str = "SIMULARIUMBINARY";
    pub const VERSION: u32 = 2;
    /// 4 GB is the most one file may hold.
    pub const MAX_BYTES: u64 = 4_000_000_000;
    /// Header length, binary version, number of blocks.
    pub const HEADER_CONSTANT_N_VALUES: usize = 3;
    /// All files have trajectory info, spatial data and plot data.
    pub const N_BLOCKS: usize = 3;
    /// Block offset, type and length.
    pub const HEADER_N_VALUES_PER_BLOCK: usize = 3;
    /// Block type, block length.
    pub const BLOCK_HEADER_N_VALUES: usize = 2;
    /// Spatial data version, number of frames.
    pub const SPATIAL_BLOCK_HEADER_CONSTANT_N_VALUES: usize = 2;
    /// Frame offset and length.
    pub const SPATIAL_BLOCK_HEADER_N_VALUES_PER_FRAME: usize = 2;
    /// Frame number, time stamp, number of agents.
    pub const FRAME_HEADER_N_VALUES: usize = 3;
    /// Every value in the file is 4 bytes (a `u32` or an `f32`).
    pub const BYTES_PER_VALUE: usize = 4;
    pub const BLOCK_OFFSET_BYTE_ALIGNMENT: usize = 4;
    /// The number of integer values stored in the file header.
    pub const HEADER_N_INT_VALUES: usize =
        HEADER_CONSTANT_N_VALUES + N_BLOCKS * HEADER_N_VALUES_PER_BLOCK;
    /// Every binary file is written with these three blocks, in this order.
    pub const DEFAULT_BLOCK_TYPES: [u32; 3] = [
        binary_block_type::TRAJ_INFO_JSON,
        binary_block_type::SPATIAL_DATA_BINARY,
        binary_block_type::PLOT_DATA_JSON,
    ];
}

/// Colors the viewer cycles through (Python: `DEFAULT_COLORS`).
pub const DEFAULT_COLORS: [&str; 17] = [
    "#fee34d", "#f7b232", "#bf5736", "#94a7fc", "#ce8ec9", "#58606c", "#0ba345", "#9267cb",
    "#81dbe6", "#bd7800", "#bbbb99", "#5b79f0", "#89a500", "#da8692", "#418463", "#9f516c",
    "#00aabf",
];

/// Agent IDs should fit in a 32 bit signed integer.
pub const MAX_AGENT_ID: i64 = 0x8000_0000;

/// The viewer works best when the scene spans between `MIN` and `MAX` units;
/// converters scale the data into this range (Python: `VIEWER_DIMENSION_RANGE`).
pub mod viewer_dimension_range {
    pub const MIN: f64 = 4.0;
    pub const MAX: f64 = 64.0;
}
