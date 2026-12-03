//! The data types that travel between Rust and TypeScript.

use serde::{Deserialize, Serialize};
use std::fmt;
use ts_rs::TS;

/// How many numbers describe one agent in the packed layout:
/// `[id, typeId, x, y, z, radius]`.
///
/// The real Simularium format works the same way (one long flat array of
/// floats per frame), because a flat `Float32Array` crosses the Rust/JS
/// boundary as one cheap memory copy, while thousands of small objects do not.
pub const AGENT_STRIDE: usize = 6;

// `#[derive(...)]` asks the compiler to write trait implementations for us.
// A *trait* is Rust's version of an interface. Here:
// - `Debug`       printable with `{:?}` for logging
// - `Clone`       `.clone()` makes a deep copy
// - `PartialEq`   `==` works
// - `Serialize` / `Deserialize` (from the `serde` crate): convert to/from
//   JSON, JS objects, and many other formats
// - `TS` (from `ts-rs`): emit a matching TypeScript `type`, so the front end
//   can never drift from this definition. The `///` doc comments are copied
//   into the generated TypeScript; plain `//` comments like this one are not.
//
// `rename_all = "camelCase"` makes the JSON/JS side use `agentCount` while
// Rust code keeps its conventional `agent_count`.

/// Input for the trajectory generator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SimParams {
    /// Number of agents (particles) to simulate.
    pub agent_count: u32,
    /// Number of frames (time steps) to record.
    pub frame_count: u32,
    /// Simulated seconds between two frames.
    pub time_step: f32,
    /// Edge length of the cubic box the agents bounce around in, centered on 0.
    pub box_size: f32,
    /// Seed for the random number generator. Same seed, same trajectory.
    pub seed: u32,
}

/// `Default` is the trait behind `SimParams::default()`; think "default props".
impl Default for SimParams {
    fn default() -> Self {
        Self {
            agent_count: 60,
            frame_count: 200,
            time_step: 0.1,
            box_size: 100.0,
            seed: 1,
        }
    }
}

impl SimParams {
    /// Upper bound that keeps a careless input from allocating gigabytes.
    pub const MAX_AGENTS: u32 = 20_000;
    pub const MAX_FRAMES: u32 = 5_000;

    /// Checks the parameters.
    ///
    /// Rust has no exceptions. A function that can fail returns
    /// `Result<Ok, Err>`, and the caller must deal with both cases. `()` is the
    /// "unit" type, Rust's `void`, so `Result<(), SimError>` reads as
    /// "nothing on success, a SimError on failure".
    pub fn validate(&self) -> Result<(), SimError> {
        if self.agent_count == 0 || self.agent_count > Self::MAX_AGENTS {
            return Err(SimError::AgentCountOutOfRange(self.agent_count));
        }
        if self.frame_count == 0 || self.frame_count > Self::MAX_FRAMES {
            return Err(SimError::FrameCountOutOfRange(self.frame_count));
        }
        // `is_finite()` rejects NaN and infinity, which JS happily sends over.
        if !self.time_step.is_finite() || self.time_step <= 0.0 {
            return Err(SimError::NotPositive("timeStep"));
        }
        if !self.box_size.is_finite() || self.box_size <= 0.0 {
            return Err(SimError::NotPositive("boxSize"));
        }
        Ok(())
    }
}

/// Everything that can go wrong in this crate.
///
/// A Rust `enum` is a tagged union: each variant can carry its own data, like
/// a TS discriminated union (`{ kind: "a", n: number } | { kind: "b" }`).
/// The compiler forces every `match` on it to handle every variant.
#[derive(Debug, Clone, PartialEq)]
pub enum SimError {
    AgentCountOutOfRange(u32),
    FrameCountOutOfRange(u32),
    NotPositive(&'static str),
}

/// `Display` is the trait behind `{}` formatting and `.to_string()`: this is
/// the human-readable error message.
impl fmt::Display for SimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SimError::AgentCountOutOfRange(n) => write!(
                f,
                "agentCount must be between 1 and {}, got {n}",
                SimParams::MAX_AGENTS
            ),
            SimError::FrameCountOutOfRange(n) => write!(
                f,
                "frameCount must be between 1 and {}, got {n}",
                SimParams::MAX_FRAMES
            ),
            SimError::NotPositive(field) => write!(f, "{field} must be a number greater than 0"),
        }
    }
}

/// Marks `SimError` as a standard error type so it works with `?`, `anyhow`,
/// and every other error-handling tool in the ecosystem.
impl std::error::Error for SimError {}

/// A kind of agent, with how to draw it and how fast it diffuses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AgentType {
    pub id: u32,
    // `String` is an owned, growable string. (`&str` is a borrowed view of one.)
    pub name: String,
    /// CSS hex color, e.g. `#4cc9f0`.
    pub color: String,
    pub radius: f32,
    /// Maximum distance travelled per second along each axis.
    pub speed: f32,
}

/// One agent at one moment in time.
///
/// `Copy` means the value is duplicated on assignment (like a JS number),
/// instead of being *moved*. Only small, plain-data types can be `Copy`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Agent {
    pub id: u32,
    pub type_id: u32,
    /// A fixed-size array of three floats: `[x, y, z]`.
    pub position: [f32; 3],
    pub radius: f32,
}

/// All agents at one time step.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub frame_number: u32,
    pub time: f32,
    /// `Vec<T>` is a growable array, the equivalent of a JS `Array<T>`.
    pub agents: Vec<Agent>,
}

impl Frame {
    /// Flattens the frame into `[id, typeId, x, y, z, radius, id, typeId, ...]`.
    ///
    /// `&self` borrows the frame read-only: the caller keeps ownership and can
    /// keep using it afterwards.
    pub fn to_packed(&self) -> Vec<f32> {
        // Reserve the exact size up front so the Vec never has to regrow.
        let mut packed = Vec::with_capacity(self.agents.len() * AGENT_STRIDE);
        for agent in &self.agents {
            // `&self.agents` iterates by reference, without consuming the Vec.
            packed.extend_from_slice(&[
                agent.id as f32,
                agent.type_id as f32,
                agent.position[0],
                agent.position[1],
                agent.position[2],
                agent.radius,
            ]);
        }
        packed
    }
}

/// Metadata about a trajectory: what a viewer needs before drawing any frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrajectoryInfo {
    /// Version of `simularium-core` that produced the data.
    pub core_version: String,
    pub agent_count: u32,
    pub frame_count: u32,
    pub time_step: f32,
    pub box_size: f32,
    /// Numbers per agent in a packed frame: `[id, typeId, x, y, z, radius]`.
    pub stride: u32,
    pub agent_types: Vec<AgentType>,
}

/// A whole simulation run, in the convenient-to-work-with Rust shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Trajectory {
    pub info: TrajectoryInfo,
    pub frames: Vec<Frame>,
}

impl Trajectory {
    /// Converts to the wire/file shape.
    pub fn to_packed(&self) -> PackedTrajectory {
        PackedTrajectory {
            info: self.info.clone(),
            // `.iter().map(...).collect()` is `array.map(...)`. Iterators are
            // lazy, so `.collect()` is what actually builds the new Vec.
            // `Frame::to_packed` is passed as a function reference.
            frames: self.frames.iter().map(Frame::to_packed).collect(),
        }
    }
}

/// The shape written to disk by the CLI and sent over Tauri's IPC bridge:
/// metadata plus one flat array of floats per frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PackedTrajectory {
    pub info: TrajectoryInfo,
    pub frames: Vec<Vec<f32>>,
}
