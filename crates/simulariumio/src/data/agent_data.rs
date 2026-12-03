//! Python: `data_objects/agent_data.py`

use super::{Axis, DimensionData, DisplayData, DisplayType};
use crate::constants::{BUFFER_SIZE_INC, VALUES_PER_3D_POINT, spatial_buffer, viz_type};
use crate::error::{Result, SimulariumError};
use crate::file_format::{GeometryInfo, SimulariumFile, TypeMapping, TypeMappingEntry};
use crate::grid::{Grid2, Grid3};
use crate::util::{all_close, is_close};
use indexmap::IndexMap;

/// The spatial data of a trajectory: where every agent is at every timestep.
///
/// # Layout
///
/// Like the Python class (which uses numpy arrays), the per-agent values live
/// in rectangular tables indexed `[timestep][agent]`. Timesteps usually hold
/// different numbers of agents, so each table has as many columns as the
/// *busiest* timestep and [`AgentData::n_agents`] says how many columns of
/// each row are real; the rest is padding. Subpoints work the same way one
/// level down: [`AgentData::n_subpoints`] says how many of an agent's
/// subpoint values are real.
///
/// ```text
/// positions[(t, a)]        -> [x, y, z] of agent a at timestep t
/// radii[(t, a)]            -> its radius
/// subpoints[(t, a)][..n]   -> its subpoint values, n = n_subpoints[(t, a)]
/// types[t][a]              -> its type name
/// ```
///
/// The tables are [`Grid2`]/[`Grid3`], thin wrappers around one flat `Vec`.
/// The fields are public so converters can fill them directly, the way the
/// Python converters assign into numpy arrays. Functions that consume an
/// `AgentData` call [`AgentData::validate`] first, so tables that do not fit
/// together produce an error rather than a crash.
///
/// # Building one
///
/// - [`AgentData::new`] from nested `Vec`s (rows may be jagged), plus the
///   `with_*` methods for the optional parts;
/// - [`AgentData::from_dimensions`] for empty tables of a known size that a
///   converter then fills in, growing them with
///   [`AgentData::check_increase_buffer_size`] if needed.
#[derive(Debug, Clone)]
pub struct AgentData {
    /// The elapsed simulated time at each timestep.
    pub times: Vec<f64>,
    /// The number of agents that exist at each timestep.
    pub n_agents: Vec<usize>,
    /// The viz type of each agent: 1000 = default, 1001 = fiber
    /// (see [`crate::constants::viz_type`]).
    pub viz_types: Grid2<f64>,
    /// The unique ID of each agent. An agent keeps its ID across timesteps.
    pub unique_ids: Grid2<i64>,
    /// The type name of each agent. Not a rectangular table: row `t` has (at
    /// least) `n_agents[t]` names.
    pub types: Vec<Vec<String>>,
    /// The XYZ position of each agent (depth 3).
    pub positions: Grid3<f64>,
    /// The radius of each agent.
    pub radii: Grid2<f64>,
    /// The XYZ euler angles of each agent, in degrees (depth 3).
    pub rotations: Grid3<f64>,
    /// How many subpoint VALUES each agent has (not points: a fiber with 4
    /// points has 12).
    pub n_subpoints: Grid2<usize>,
    /// The subpoint values of each agent: `x, y, z` per point for fibers,
    /// `x, y, z, radius` per sphere for sphere groups.
    pub subpoints: Grid3<f64>,
    /// How to draw each agent type, keyed by type name.
    pub display_data: IndexMap<String, DisplayData>,
    /// Also draw spheres at every other fiber point?
    pub draw_fiber_points: bool,
    /// Use only the first `n` timesteps of the tables. `None` means all of
    /// them. (Python uses `-1` for "all"; `Option` makes "no limit" a
    /// separate case the compiler forces callers to handle.)
    pub n_timesteps: Option<usize>,
}

impl AgentData {
    /// Creates `AgentData` from nested lists, one inner `Vec` per timestep.
    ///
    /// Rows may have different lengths; shorter rows are padded (viz type
    /// 1000, ID 0, position and radius 0). Rotations default to 0 and there
    /// are no subpoints; add those with [`AgentData::with_rotations`] and
    /// [`AgentData::with_subpoints`].
    pub fn new(
        times: Vec<f64>,
        n_agents: Vec<usize>,
        viz_types: &[Vec<f64>],
        unique_ids: &[Vec<i64>],
        types: Vec<Vec<String>>,
        positions: &[Vec<[f64; 3]>],
        radii: &[Vec<f64>],
    ) -> Self {
        let mut result = Self {
            times,
            n_agents,
            viz_types: Grid2::from_rows(viz_types, viz_type::DEFAULT),
            unique_ids: Grid2::from_rows(unique_ids, 0),
            types,
            positions: points_to_grid(positions),
            radii: Grid2::from_rows(radii, 0.0),
            rotations: Grid3::filled(0, 0, VALUES_PER_3D_POINT, 0.0),
            n_subpoints: Grid2::filled(0, 0, 0),
            subpoints: Grid3::filled(0, 0, 0, 0.0),
            display_data: IndexMap::new(),
            draw_fiber_points: false,
            n_timesteps: None,
        };
        result.make_rectangular();
        result
    }

    /// Sets the rotations (XYZ euler angles in degrees) from nested lists.
    pub fn with_rotations(mut self, rotations: &[Vec<[f64; 3]>]) -> Self {
        self.rotations = points_to_grid(rotations);
        self.make_rectangular();
        self
    }

    /// Sets the subpoints from nested lists: `n_subpoints[t][a]` is the number
    /// of values and `subpoints[t][a]` the values themselves.
    pub fn with_subpoints(
        mut self,
        n_subpoints: &[Vec<usize>],
        subpoints: &[Vec<Vec<f64>>],
    ) -> Self {
        self.n_subpoints = Grid2::from_rows(n_subpoints, 0);
        // Three nested loops in iterator form: for every timestep, for every
        // agent, take the length; `flatten` merges the per-timestep iterators
        // into one stream so `max` sees every agent.
        let depth = subpoints
            .iter()
            .flatten()
            .map(|values| values.len())
            .max()
            .unwrap_or(0);
        let cols = subpoints.iter().map(|frame| frame.len()).max().unwrap_or(0);
        let mut grid = Grid3::filled(subpoints.len(), cols, depth, 0.0);
        for (t, frame) in subpoints.iter().enumerate() {
            for (a, values) in frame.iter().enumerate() {
                grid[(t, a)][..values.len()].copy_from_slice(values);
            }
        }
        self.subpoints = grid;
        self.make_rectangular();
        self
    }

    /// Sets how to draw each agent type.
    pub fn with_display_data(mut self, display_data: IndexMap<String, DisplayData>) -> Self {
        self.display_data = display_data;
        self
    }

    /// Sets whether to draw spheres at every other fiber point.
    pub fn with_draw_fiber_points(mut self, draw_fiber_points: bool) -> Self {
        self.draw_fiber_points = draw_fiber_points;
        self
    }

    /// Creates `AgentData` with empty tables of the given dimensions: viz type
    /// 1000, radius 1, everything else 0, no type names.
    pub fn from_dimensions(dimensions: DimensionData) -> Self {
        let DimensionData {
            total_steps: steps,
            max_agents: agents,
            max_subpoints,
        } = dimensions;
        Self {
            times: vec![0.0; steps],
            n_agents: vec![0; steps],
            viz_types: Grid2::filled(steps, agents, viz_type::DEFAULT),
            unique_ids: Grid2::filled(steps, agents, 0),
            // `vec![x; n]` clones `x` n times; each timestep gets its own empty list
            types: vec![Vec::new(); steps],
            positions: Grid3::filled(steps, agents, VALUES_PER_3D_POINT, 0.0),
            radii: Grid2::filled(steps, agents, 1.0),
            rotations: Grid3::filled(steps, agents, VALUES_PER_3D_POINT, 0.0),
            n_subpoints: Grid2::filled(steps, agents, 0),
            subpoints: Grid3::filled(steps, agents, max_subpoints, 0.0),
            display_data: IndexMap::new(),
            draw_fiber_points: false,
            n_timesteps: None,
        }
    }

    /// Gives every table the same number of rows and columns, padding with
    /// the constructor's fill values. Called after the tables were built from
    /// jagged lists that may each have a different widest row.
    fn make_rectangular(&mut self) {
        let rows = [
            self.times.len(),
            self.viz_types.rows(),
            self.unique_ids.rows(),
            self.positions.rows(),
            self.radii.rows(),
            self.rotations.rows(),
            self.n_subpoints.rows(),
            self.subpoints.rows(),
        ];
        let cols = [
            self.viz_types.cols(),
            self.unique_ids.cols(),
            self.positions.cols(),
            self.radii.cols(),
            self.rotations.cols(),
            self.n_subpoints.cols(),
            self.subpoints.cols(),
        ];
        let rows = rows.into_iter().max().unwrap_or(0);
        let cols = cols.into_iter().max().unwrap_or(0);
        self.viz_types = self.viz_types.resized(rows, cols, viz_type::DEFAULT);
        self.unique_ids = self.unique_ids.resized(rows, cols, 0);
        self.positions = self.positions.resized(rows, cols, VALUES_PER_3D_POINT, 0.0);
        self.radii = self.radii.resized(rows, cols, 0.0);
        self.rotations = self.rotations.resized(rows, cols, VALUES_PER_3D_POINT, 0.0);
        self.n_subpoints = self.n_subpoints.resized(rows, cols, 0);
        self.subpoints = self
            .subpoints
            .resized(rows, cols, self.subpoints.depth(), 0.0);
    }

    /// The number of timesteps in use: `n_timesteps` if set, else all of them.
    pub fn total_timesteps(&self) -> usize {
        self.n_timesteps.unwrap_or(self.times.len())
    }

    /// The dimensions of this object's tables.
    pub fn get_dimensions(&self) -> DimensionData {
        DimensionData {
            total_steps: self.total_timesteps(),
            max_agents: self.viz_types.cols(),
            max_subpoints: self.subpoints.depth(),
        }
    }

    /// The largest number of agents in any timestep in use.
    pub fn max_n_agents(&self) -> usize {
        let total = self.total_timesteps().min(self.n_agents.len());
        self.n_agents[..total].iter().copied().max().unwrap_or(0)
    }

    /// The largest number of subpoint values any agent has.
    pub fn max_n_subpoints(&self) -> usize {
        self.n_subpoints
            .as_slice()
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
    }

    /// Checks that the tables fit together: enough rows for every timestep in
    /// use, enough columns for every timestep's agents, a type name for each
    /// agent, and room for each agent's subpoints.
    ///
    /// Everything that reads an `AgentData` (writers, filters) calls this
    /// first. After it returns `Ok`, indexing `[(t, a)]` for `t <
    /// total_timesteps()` and `a < n_agents[t]` cannot go out of range.
    pub fn validate(&self) -> Result<()> {
        let total = self.total_timesteps();
        let problem = |what: String| Err(SimulariumError::data(format!("AgentData: {what}")));
        let row_counts = [
            ("times", self.times.len()),
            ("n_agents", self.n_agents.len()),
            ("types", self.types.len()),
            ("viz_types", self.viz_types.rows()),
            ("unique_ids", self.unique_ids.rows()),
            ("positions", self.positions.rows()),
            ("radii", self.radii.rows()),
            ("rotations", self.rotations.rows()),
            ("n_subpoints", self.n_subpoints.rows()),
            ("subpoints", self.subpoints.rows()),
        ];
        for (name, rows) in row_counts {
            if rows < total {
                return problem(format!(
                    "{name} has {rows} timesteps but {total} are needed"
                ));
            }
        }
        if self.positions.depth() != VALUES_PER_3D_POINT
            || self.rotations.depth() != VALUES_PER_3D_POINT
        {
            return problem("positions and rotations need 3 values per agent".to_string());
        }
        let col_counts = [
            ("viz_types", self.viz_types.cols()),
            ("unique_ids", self.unique_ids.cols()),
            ("positions", self.positions.cols()),
            ("radii", self.radii.cols()),
            ("rotations", self.rotations.cols()),
            ("n_subpoints", self.n_subpoints.cols()),
            ("subpoints", self.subpoints.cols()),
        ];
        for t in 0..total {
            let n_agents = self.n_agents[t];
            for (name, cols) in col_counts {
                // An agent table narrower than n_agents is only a problem if
                // there are agents; the subpoints table may also be empty
                // when no agent has subpoints (checked per agent below).
                if cols < n_agents && name != "subpoints" {
                    return problem(format!(
                        "timestep {t} has {n_agents} agents but {name} has room for {cols}"
                    ));
                }
            }
            if self.types[t].len() < n_agents {
                return problem(format!(
                    "timestep {t} has {n_agents} agents but {} type names",
                    self.types[t].len()
                ));
            }
            for a in 0..n_agents {
                let n_subpoints = self.n_subpoints[(t, a)];
                if n_subpoints > 0
                    && (a >= self.subpoints.cols() || n_subpoints > self.subpoints.depth())
                {
                    return problem(format!(
                        "agent {a} at timestep {t} has n_subpoints = {n_subpoints} \
                         but the subpoints table is too small"
                    ));
                }
            }
        }
        Ok(())
    }

    /// The real subpoint values of one agent (without the padding).
    pub fn agent_subpoints(&self, time_index: usize, agent_index: usize) -> &[f64] {
        let n_subpoints = self.n_subpoints[(time_index, agent_index)];
        if n_subpoints == 0 {
            // `&[]` is an empty slice; also covers a subpoints table with no columns
            return &[];
        }
        &self.subpoints[(time_index, agent_index)][..n_subpoints]
    }

    /// Resizes every table to the given dimensions. Existing values are kept,
    /// new cells get the [`AgentData::from_dimensions`] defaults.
    ///
    /// Python (`get_copy_with_increased_buffer_size`) returns an enlarged
    /// copy; with `&mut self` this method updates the object in place, and
    /// the borrow checker guarantees nobody else holds a view of the old
    /// tables while that happens.
    pub fn resize(&mut self, dimensions: DimensionData) {
        let DimensionData {
            total_steps: steps,
            max_agents: agents,
            max_subpoints,
        } = dimensions;
        self.times.resize(steps, 0.0);
        self.n_agents.resize(steps, 0);
        self.types.resize(steps, Vec::new());
        self.viz_types = self.viz_types.resized(steps, agents, viz_type::DEFAULT);
        self.unique_ids = self.unique_ids.resized(steps, agents, 0);
        self.positions = self
            .positions
            .resized(steps, agents, VALUES_PER_3D_POINT, 0.0);
        self.radii = self.radii.resized(steps, agents, 1.0);
        self.rotations = self
            .rotations
            .resized(steps, agents, VALUES_PER_3D_POINT, 0.0);
        self.n_subpoints = self.n_subpoints.resized(steps, agents, 0);
        self.subpoints = self.subpoints.resized(steps, agents, max_subpoints, 0.0);
    }

    /// Makes sure `next_index` fits along `axis`, growing the tables in steps
    /// of `buffer_size_inc` if it does not. Converters that cannot know the
    /// final size in advance call this before writing a new timestep, agent
    /// or subpoint. `None` uses [`BUFFER_SIZE_INC`].
    pub fn check_increase_buffer_size(
        &mut self,
        next_index: usize,
        axis: Axis,
        buffer_size_inc: Option<DimensionData>,
    ) {
        let inc = buffer_size_inc.unwrap_or(BUFFER_SIZE_INC);
        let mut dimensions = DimensionData {
            // the real table size, not `total_timesteps()`, which may be limited
            total_steps: self.times.len(),
            ..self.get_dimensions()
        };
        // `match` picks the field to grow; `&mut` borrows it so the loop
        // below can update whichever one was chosen. `.max(1)` guards against
        // an increment of 0, which would loop forever.
        let (size, step) = match axis {
            Axis::Time => (&mut dimensions.total_steps, inc.total_steps.max(1)),
            Axis::Agents => (&mut dimensions.max_agents, inc.max_agents.max(1)),
            Axis::Subpoints => (&mut dimensions.max_subpoints, inc.max_subpoints.max(1)),
        };
        if next_index < *size {
            return;
        }
        while next_index >= *size {
            *size += step;
        }
        self.resize(dimensions);
    }

    /// The display type of one agent: from its type's `DisplayData`, or else a
    /// default guessed from its number of subpoints. Like Python, a guessed
    /// default is stored in `display_data` so that later agents of the same
    /// type get the same answer.
    pub fn display_type_for_agent(&mut self, time_index: usize, agent_index: usize) -> DisplayType {
        let n_subpoints = self.n_subpoints[(time_index, agent_index)];
        let type_name = &self.types[time_index][agent_index];
        display_type_or_default(&mut self.display_data, type_name, n_subpoints)
    }

    /// Checks that each agent's number of subpoints is a multiple of the
    /// values per item of its display type (3 for fibers, 4 for sphere
    /// groups), and returns the display data completed with defaults for any
    /// type that had none (Python: `_check_subpoints_match_display_type`,
    /// which adds the defaults to `self.display_data` as a side effect).
    ///
    /// Taking `&self` and returning the completed map keeps the writers free
    /// of side effects: writing a file never changes the data being written.
    pub fn display_data_with_defaults(&self) -> Result<IndexMap<String, DisplayData>> {
        self.validate()?;
        let mut display_data = self.display_data.clone();
        for t in 0..self.total_timesteps() {
            for a in 0..self.n_agents[t] {
                let n_subpoints = self.n_subpoints[(t, a)];
                let type_name = &self.types[t][a];
                let display_type =
                    display_type_or_default(&mut display_data, type_name, n_subpoints);
                let values_per_item = display_type.subpoint_values_per_item();
                if !n_subpoints.is_multiple_of(values_per_item) {
                    return Err(SimulariumError::data(format!(
                        "T = {t} : {type_name} at index = {a} has n_subpoints = {n_subpoints} \
                         but is display_type = {display_type}, which requires \
                         subpoints in multiples of {values_per_item}"
                    )));
                }
            }
        }
        Ok(display_data)
    }

    /// Generates numeric type IDs from the type names, plus the `typeMapping`
    /// block that maps the IDs back to names and geometry. IDs are handed out
    /// in order of first appearance. `display_data` must have an entry for
    /// every type name (see [`AgentData::display_data_with_defaults`]).
    ///
    /// The returned IDs are jagged like `types`: `type_ids[t][a]` belongs to
    /// `types[t][a]`.
    pub fn get_type_ids_and_mapping(
        &self,
        display_data: &IndexMap<String, DisplayData>,
    ) -> Result<(Vec<Vec<usize>>, TypeMapping)> {
        let mut type_ids = Vec::with_capacity(self.types.len());
        let mut type_mapping = TypeMapping::new();
        // name -> ID. `&str` keys borrow the names from `self.types` instead
        // of copying each string.
        let mut ids_by_name: IndexMap<&str, usize> = IndexMap::new();
        for frame_types in &self.types {
            let mut frame_ids = Vec::with_capacity(frame_types.len());
            for type_name in frame_types {
                if type_name.is_empty() {
                    frame_ids.push(0);
                    continue;
                }
                let type_id = match ids_by_name.get(type_name.as_str()) {
                    Some(type_id) => *type_id,
                    None => {
                        let type_id = ids_by_name.len();
                        ids_by_name.insert(type_name, type_id);
                        let display = display_data.get(type_name).ok_or_else(|| {
                            SimulariumError::data(format!(
                                "Please provide DisplayData for agent type {type_name}"
                            ))
                        })?;
                        type_mapping.insert(type_id.to_string(), type_mapping_entry(display));
                        type_id
                    }
                };
                frame_ids.push(type_id);
            }
            type_ids.push(frame_ids);
        }
        Ok((type_ids, type_mapping))
    }

    /// Generates the `display_data` mapping from a file's `typeMapping`
    /// (Python: `AgentData.get_display_data`).
    ///
    /// Types that carry a `geometry` block get their `DisplayData` from it.
    /// Older files have no geometry; for those, `display_data` (keyed by type
    /// ID) can supply it.
    pub fn get_display_data(
        type_mapping: &TypeMapping,
        display_data: &IndexMap<usize, DisplayData>,
    ) -> Result<IndexMap<String, DisplayData>> {
        let mut result = IndexMap::new();
        for (type_id, type_info) in type_mapping {
            let Some(geometry) = &type_info.geometry else {
                // `parse::<usize>()` is `parseInt`, returning a Result
                if let Ok(id) = type_id.parse::<usize>()
                    && let Some(display) = display_data.get(&id)
                {
                    result.insert(type_info.name.clone(), display.clone());
                }
                continue;
            };
            let display_type = match &geometry.display_type {
                Some(name) => DisplayType::from_name(name, &type_info.name)?,
                None => DisplayType::None,
            };
            let mut display = DisplayData::new(type_info.name.clone(), display_type)
                .with_url(geometry.url.clone().unwrap_or_default());
            if let Some(color) = &geometry.color {
                display = display.with_color(color.clone())?;
            }
            result.insert(type_info.name.clone(), display);
        }
        Ok(result)
    }

    /// Creates `AgentData` from the contents of a `.simularium` file
    /// (Python: `AgentData.from_buffer_data`). `display_data`, keyed by type
    /// ID, supplies display data for types the file has no geometry for.
    pub fn from_buffer_data(
        buffer_data: &SimulariumFile,
        display_data: &IndexMap<usize, DisplayData>,
    ) -> Result<Self> {
        let bundle_data = &buffer_data.spatial_data.bundle_data;
        let type_mapping = &buffer_data.trajectory_info.type_mapping;

        // Pass 1: cut each frame's flat buffer into agents. This validates the
        // buffers and tells us how big the tables must be.
        let mut frames = Vec::with_capacity(bundle_data.len());
        for (time_index, frame) in bundle_data.iter().enumerate() {
            frames.push(split_frame_buffer(&frame.data, time_index)?);
        }
        let dimensions = DimensionData {
            total_steps: frames.len(),
            max_agents: frames.iter().map(|agents| agents.len()).max().unwrap_or(0),
            max_subpoints: frames
                .iter()
                .flatten()
                .map(|agent| agent.subpoints.len())
                .max()
                .unwrap_or(0),
        };

        // Pass 2: copy the values into the tables.
        let mut result = Self::from_dimensions(dimensions);
        for (t, agents) in frames.iter().enumerate() {
            result.times[t] = bundle_data[t].time;
            result.n_agents[t] = agents.len();
            for (a, agent) in agents.iter().enumerate() {
                let values = agent.values;
                result.viz_types[(t, a)] = values[spatial_buffer::VIZ_TYPE_INDEX];
                // `as i64` converts float -> integer, dropping any fraction
                // (and saturating instead of overflowing).
                result.unique_ids[(t, a)] = values[spatial_buffer::UID_INDEX] as i64;
                let type_id = (values[spatial_buffer::TID_INDEX] as i64).to_string();
                let type_info = type_mapping.get(&type_id).ok_or_else(|| {
                    SimulariumError::input(format!(
                        "frame {t} uses type ID {type_id}, which is not in the typeMapping"
                    ))
                })?;
                result.types[t].push(type_info.name.clone());
                result.positions[(t, a)].copy_from_slice(
                    &values[spatial_buffer::POSX_INDEX
                        ..spatial_buffer::POSX_INDEX + VALUES_PER_3D_POINT],
                );
                result.rotations[(t, a)].copy_from_slice(
                    &values[spatial_buffer::ROTX_INDEX
                        ..spatial_buffer::ROTX_INDEX + VALUES_PER_3D_POINT],
                );
                result.radii[(t, a)] = values[spatial_buffer::R_INDEX];
                result.n_subpoints[(t, a)] = agent.subpoints.len();
                result.subpoints[(t, a)][..agent.subpoints.len()].copy_from_slice(agent.subpoints);
            }
        }
        result.display_data = Self::get_display_data(type_mapping, display_data)?;
        Ok(result)
    }
}

/// One agent's slice of a frame buffer.
///
/// The `'a` is a *lifetime* parameter: it says the two slices borrow from
/// some buffer that must stay alive (and unmodified) for as long as this
/// struct exists. No numbers are copied; the struct is two "views" into the
/// frame, like `Float32Array.subarray()`, except that the compiler proves the
/// underlying buffer cannot be freed while a view is still around.
struct BufferAgent<'a> {
    /// The fixed 11 values (viz type ... number of subpoints).
    values: &'a [f64],
    /// The subpoint values that follow them.
    subpoints: &'a [f64],
}

/// Cuts a frame's flat buffer into one [`BufferAgent`] per agent.
fn split_frame_buffer(data: &[f64], time_index: usize) -> Result<Vec<BufferAgent<'_>>> {
    let mut agents = Vec::new();
    let mut index = 0;
    // Like Python, stop when fewer than a full agent's values remain.
    while index + spatial_buffer::NSP_INDEX < data.len() {
        let n_subpoints = data[index + spatial_buffer::NSP_INDEX];
        let end_of_values = index + spatial_buffer::SP_INDEX;
        let is_valid_count = n_subpoints.is_finite()
            && n_subpoints >= 0.0
            && n_subpoints.fract() == 0.0
            && n_subpoints <= (data.len() - end_of_values) as f64;
        if !is_valid_count {
            return Err(SimulariumError::input(format!(
                "frame {time_index}: the agent starting at value {index} says it has \
                 {n_subpoints} subpoints, which does not fit the frame's data"
            )));
        }
        let end_of_subpoints = end_of_values + n_subpoints as usize;
        agents.push(BufferAgent {
            values: &data[index..end_of_values],
            subpoints: &data[end_of_values..end_of_subpoints],
        });
        index = end_of_subpoints;
    }
    Ok(agents)
}

/// `[timestep][agent] -> [x, y, z]` lists into a depth-3 table, padding short rows with zeros.
fn points_to_grid(points: &[Vec<[f64; 3]>]) -> Grid3<f64> {
    let cols = points.iter().map(|frame| frame.len()).max().unwrap_or(0);
    let mut grid = Grid3::filled(points.len(), cols, VALUES_PER_3D_POINT, 0.0);
    for (t, frame) in points.iter().enumerate() {
        for (a, point) in frame.iter().enumerate() {
            grid[(t, a)].copy_from_slice(point);
        }
    }
    grid
}

/// Looks up the display type for a type name, first adding a default
/// `DisplayData` (guessed from the number of subpoints) if there is none.
fn display_type_or_default(
    display_data: &mut IndexMap<String, DisplayData>,
    type_name: &str,
    n_subpoints: usize,
) -> DisplayType {
    if let Some(display) = display_data.get(type_name) {
        return display.display_type;
    }
    let display_type = default_display_type(n_subpoints);
    display_data.insert(
        type_name.to_string(),
        DisplayData::new(type_name, display_type),
    );
    display_type
}

/// The default display type for an agent with the given number of subpoints.
fn default_display_type(n_subpoints: usize) -> DisplayType {
    if n_subpoints < 1 {
        DisplayType::Sphere
    } else if n_subpoints.is_multiple_of(4) {
        DisplayType::SphereGroup
    } else if n_subpoints.is_multiple_of(3) {
        DisplayType::Fiber
    } else {
        DisplayType::Sphere
    }
}

/// The `typeMapping` entry for one agent type.
fn type_mapping_entry(display: &DisplayData) -> TypeMappingEntry {
    // Empty strings mean "not set"; `then` turns a bool into an Option.
    let non_empty = |text: &String| (!text.is_empty()).then(|| text.clone());
    TypeMappingEntry {
        name: display.name.clone(),
        geometry: Some(GeometryInfo {
            display_type: display.display_type.as_str().map(str::to_string),
            url: non_empty(&display.url),
            color: non_empty(&display.color),
        }),
    }
}

/// Equality compares what the data MEANS, with a float tolerance: the same
/// timesteps, and for each timestep the same agents with (nearly) the same
/// values. Padding cells and table capacity are ignored, so data read back
/// from a file equals the data that was written even if one side has
/// roomier tables.
///
/// (Python compares the whole numpy arrays with `np.isclose`, padding
/// included; the tolerance is the same.)
impl PartialEq for AgentData {
    fn eq(&self, other: &Self) -> bool {
        if self.validate().is_err() || other.validate().is_err() {
            return false;
        }
        let total = self.total_timesteps();
        if total != other.total_timesteps()
            || self.draw_fiber_points != other.draw_fiber_points
            || self.display_data != other.display_data
        {
            return false;
        }
        (0..total).all(|t| {
            let n_agents = self.n_agents[t];
            n_agents == other.n_agents[t]
                && is_close(self.times[t], other.times[t])
                && self.types[t][..n_agents] == other.types[t][..n_agents]
                && (0..n_agents).all(|a| {
                    is_close(self.viz_types[(t, a)], other.viz_types[(t, a)])
                        && self.unique_ids[(t, a)] == other.unique_ids[(t, a)]
                        && all_close(&self.positions[(t, a)], &other.positions[(t, a)])
                        && is_close(self.radii[(t, a)], other.radii[(t, a)])
                        && all_close(&self.rotations[(t, a)], &other.rotations[(t, a)])
                        && all_close(self.agent_subpoints(t, a), other.agent_subpoints(t, a))
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| row.iter().map(|name| name.to_string()).collect())
            .collect()
    }

    // Same behaviour as Python test_agents_from_lists.py::test_agent_data_jagged_list
    // (there: jagged lists must equal pre-padded numpy arrays).
    #[test]
    fn jagged_lists_are_padded() {
        let agent_data = AgentData::new(
            vec![0.0, 1.0],
            vec![2, 3],
            &[vec![1000.0, 1000.0], vec![1000.0, 1000.0, 1000.0]],
            &[vec![0, 1], vec![0, 1, 2]],
            names(&[&["A", "B"], &["A", "B", "C"]]),
            &[
                vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]],
                vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]],
            ],
            &[vec![1.0, 2.0], vec![1.0, 2.0, 3.0]],
        );
        assert_eq!(
            agent_data.get_dimensions(),
            DimensionData {
                total_steps: 2,
                max_agents: 3,
                max_subpoints: 0
            }
        );
        assert_eq!(agent_data.viz_types.row(0), &[1000.0, 1000.0, 1000.0]);
        assert_eq!(agent_data.unique_ids.row(0), &[0, 1, 0]);
        assert_eq!(&agent_data.positions[(0, 2)], &[0.0, 0.0, 0.0]);
        assert_eq!(&agent_data.positions[(1, 2)], &[7.0, 8.0, 9.0]);
        assert_eq!(agent_data.radii.row(0), &[1.0, 2.0, 0.0]);
        assert_eq!(&agent_data.rotations[(1, 2)], &[0.0, 0.0, 0.0]);
        assert_eq!(agent_data.n_subpoints.row(1), &[0, 0, 0]);
        assert!(agent_data.validate().is_ok());
    }

    // Same behaviour as Python test_agents_from_lists.py::test_jagged_data_subpoints
    #[test]
    fn jagged_subpoints_are_padded() {
        let agent_data = AgentData::new(
            vec![0.0, 1.0],
            vec![1, 2],
            &[vec![1001.0], vec![1001.0, 1001.0]],
            &[vec![0], vec![0, 1]],
            names(&[&["A"], &["A", "B"]]),
            &[vec![[0.0; 3]], vec![[0.0; 3], [1.0; 3]]],
            &[vec![1.0], vec![1.0, 1.0]],
        )
        .with_subpoints(
            &[vec![6], vec![6, 9]],
            &[
                vec![vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]],
                vec![vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0], vec![9.0; 9]],
            ],
        );
        assert_eq!(
            agent_data.get_dimensions(),
            DimensionData {
                total_steps: 2,
                max_agents: 2,
                max_subpoints: 9
            }
        );
        assert_eq!(
            &agent_data.subpoints[(0, 0)],
            &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 0.0, 0.0, 0.0]
        );
        assert_eq!(
            agent_data.agent_subpoints(0, 0),
            &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        );
        assert_eq!(agent_data.agent_subpoints(1, 1), &[9.0; 9]);
        assert_eq!(&agent_data.subpoints[(0, 1)], &[0.0; 9]);
        assert!(agent_data.validate().is_ok());
    }

    // Same behaviour as Python tests/buffer/test_buffer_size.py and test_buffer_contents.py
    #[test]
    fn buffers_grow_and_keep_contents() {
        let mut agent_data = AgentData::from_dimensions(DimensionData {
            total_steps: 2,
            max_agents: 2,
            max_subpoints: 3,
        });
        agent_data.n_agents = vec![2, 1];
        agent_data.types = names(&[&["A", "B"], &["A"]]);
        agent_data.positions[(0, 1)].copy_from_slice(&[1.0, 2.0, 3.0]);
        agent_data.subpoints[(1, 0)].copy_from_slice(&[7.0, 8.0, 9.0]);
        agent_data.n_subpoints[(1, 0)] = 3;
        let before = agent_data.clone();

        // fits already: nothing changes
        agent_data.check_increase_buffer_size(1, Axis::Agents, None);
        assert_eq!(agent_data.get_dimensions().max_agents, 2);

        let inc = DimensionData {
            total_steps: 3,
            max_agents: 2,
            max_subpoints: 4,
        };
        agent_data.check_increase_buffer_size(2, Axis::Time, Some(inc));
        agent_data.check_increase_buffer_size(5, Axis::Agents, Some(inc));
        agent_data.check_increase_buffer_size(3, Axis::Subpoints, Some(inc));
        assert_eq!(
            agent_data.get_dimensions(),
            DimensionData {
                total_steps: 5,
                max_agents: 6,
                max_subpoints: 7
            }
        );
        // old contents are still there, new cells have the defaults
        assert_eq!(&agent_data.positions[(0, 1)], &[1.0, 2.0, 3.0]);
        assert_eq!(
            &agent_data.subpoints[(1, 0)],
            &[7.0, 8.0, 9.0, 0.0, 0.0, 0.0, 0.0]
        );
        assert_eq!(agent_data.radii[(4, 5)], 1.0);
        assert_eq!(agent_data.viz_types[(4, 5)], 1000.0);
        assert_eq!(agent_data.times.len(), 5);
        assert!(agent_data.validate().is_ok());

        // the default increment
        agent_data.check_increase_buffer_size(6, Axis::Agents, None);
        assert_eq!(agent_data.get_dimensions().max_agents, 1006);

        // growing does not change what the data means, apart from the two
        // extra (empty) timesteps
        agent_data.n_timesteps = Some(2);
        assert_eq!(agent_data, before);
    }

    #[test]
    fn default_display_types_follow_subpoints() {
        assert_eq!(default_display_type(0), DisplayType::Sphere);
        assert_eq!(default_display_type(9), DisplayType::Fiber);
        assert_eq!(default_display_type(8), DisplayType::SphereGroup);
        assert_eq!(default_display_type(12), DisplayType::SphereGroup);
        assert_eq!(default_display_type(7), DisplayType::Sphere);
    }

    #[test]
    fn subpoints_must_match_display_type() {
        let mut display_data = IndexMap::new();
        display_data.insert("A".to_string(), DisplayData::new("A", DisplayType::Fiber));
        let agent_data = AgentData::new(
            vec![0.0],
            vec![1],
            &[vec![1001.0]],
            &[vec![0]],
            names(&[&["A"]]),
            &[vec![[0.0; 3]]],
            &[vec![1.0]],
        )
        .with_subpoints(&[vec![4]], &[vec![vec![0.0; 4]]])
        .with_display_data(display_data);
        let error = agent_data.display_data_with_defaults().unwrap_err();
        assert!(error.to_string().contains("multiples of 3"), "{error}");
    }

    #[test]
    fn type_ids_follow_first_appearance() {
        let agent_data = AgentData::new(
            vec![0.0, 1.0],
            vec![2, 2],
            &[vec![1000.0; 2], vec![1000.0; 2]],
            &[vec![0, 1], vec![0, 1]],
            names(&[&["B", "A"], &["A", "C"]]),
            &[vec![[0.0; 3]; 2], vec![[0.0; 3]; 2]],
            &[vec![1.0; 2], vec![1.0; 2]],
        );
        // no display data at all -> an error asking for it
        assert!(
            agent_data
                .get_type_ids_and_mapping(&IndexMap::new())
                .is_err()
        );
        let display_data = agent_data.display_data_with_defaults().unwrap();
        let (type_ids, mapping) = agent_data.get_type_ids_and_mapping(&display_data).unwrap();
        assert_eq!(type_ids, vec![vec![0, 1], vec![1, 2]]);
        let mapped: Vec<(&str, &str)> = mapping
            .iter()
            .map(|(id, entry)| (id.as_str(), entry.name.as_str()))
            .collect();
        assert_eq!(mapped, [("0", "B"), ("1", "A"), ("2", "C")]);
        assert_eq!(
            mapping["0"]
                .geometry
                .as_ref()
                .unwrap()
                .display_type
                .as_deref(),
            Some("SPHERE")
        );
    }

    #[test]
    fn validate_catches_mismatched_tables() {
        let mut agent_data = AgentData::from_dimensions(DimensionData::new(1, 1));
        agent_data.n_agents[0] = 2; // more agents than columns
        assert!(matches!(
            agent_data.validate(),
            Err(SimulariumError::Data(_))
        ));
        agent_data.n_agents[0] = 1; // an agent without a type name
        assert!(agent_data.validate().is_err());
        agent_data.types[0].push("A".to_string());
        assert!(agent_data.validate().is_ok());
        agent_data.n_subpoints[(0, 0)] = 3; // subpoints without room for them
        assert!(agent_data.validate().is_err());
    }

    #[test]
    fn malformed_frame_buffers_are_errors() {
        // says 5 subpoints follow, but only 2 values do
        let mut data = vec![1000.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 5.0];
        data.extend([1.0, 2.0]);
        assert!(matches!(
            split_frame_buffer(&data, 0),
            Err(SimulariumError::InputData(_))
        ));
        data[10] = f64::NAN;
        assert!(split_frame_buffer(&data, 0).is_err());
        data[10] = 2.0;
        let agents = split_frame_buffer(&data, 0).unwrap();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].subpoints, &[1.0, 2.0]);
    }
}
