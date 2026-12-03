//! Python: `springsalad/springsalad_converter.py`

use super::SpringsaladData;
use crate::constants::{VALUES_PER_3D_POINT, viz_type};
use crate::converter::{
    Converter, EngineInfo, EngineInput, InputFileSpec, OptionSpec, ProgressReporter,
    get_display_data_for_agent, get_display_type_name_from_raw,
};
use crate::data::{AgentData, DimensionData, DisplayData, DisplayType, TrajectoryData, UnitData};
use crate::error::{Result, SimulariumError};
use crate::spatial::{center_fiber_positions, scale_agent_data};
use indexmap::IndexMap;
use std::collections::HashMap;

/// Reads the `SIM_VIEW` text file SpringSaLaD writes for its own viewer.
///
/// A few header lines give the size of the box; then every `SCENE` block is
/// one timestep, listing particles (`ID`) and the bonds between them (`Link`):
///
/// ```text
/// xsize   50.0
/// ysize   50.0
/// z_outside   10.0
/// z_inside    40.0
///
/// SCENE
/// SceneNumber 0   CurrentTime 0.0
/// ID  100200001   2.0 RED   -3.749313   6.674895   -5.000000     id radius type x y z
/// ID  100200000   2.0 GRAY  -3.749313   6.674895   0.000000
/// Link    100200000   :   100200001                              the two particle ids
/// ```
///
/// Particles become spheres; each bond becomes a two-point fiber of type
/// "Link" (if [`SpringsaladData::draw_bonds`] is on).
pub struct SpringsaladConverter;

/// Key of the SIM_VIEW file in [`EngineInput::files`].
const FILE_KEY: &str = "sim_view_txt_file";
/// Key of the bond-drawing option in [`EngineInput::options`].
const DRAW_BONDS_KEY: &str = "draw_bonds";
/// The type name (and display name) of the fibers drawn for bonds.
const LINK_TYPE_NAME: &str = "Link";
/// A bond is drawn as a fiber with two points.
const SUBPOINTS_PER_LINK: usize = 2 * VALUES_PER_3D_POINT;

impl Converter for SpringsaladConverter {
    type Input = SpringsaladData;

    const INFO: EngineInfo = EngineInfo {
        id: "springsalad",
        name: "SpringSaLaD",
        description: "Particle-based spatial simulator of multivalent molecules \
                      (Springs, Sites and Linkers). Reads the SIM_VIEW text file of a run; \
                      times are in seconds and distances in nanometers.",
        url: "https://vcell.org/ssalad",
        input_files: &[InputFileSpec {
            key: FILE_KEY,
            description: "SpringSaLaD viewer file named `[model name]_SIM_VIEW_[run name].txt`",
            extensions: &["txt"],
            required: true,
            multiple: false,
        }],
        options: &[OptionSpec {
            key: DRAW_BONDS_KEY,
            description: "Draw lines connecting bonded particles (true or false)",
            default: "true",
        }],
    };

    /// `display_data` of the generic input is keyed by the particle type
    /// name in the file. Its `time_units` and `spatial_units` are ignored:
    /// like the Python `SpringsaladData`, this engine has fixed units.
    fn input_from_generic(mut generic: EngineInput) -> Result<SpringsaladData> {
        let draw_bonds = generic.bool_option(DRAW_BONDS_KEY, true)?;
        Ok(SpringsaladData::new(generic.take_file(FILE_KEY)?)
            .with_meta_data(generic.meta_data)
            .with_display_data(generic.display_data)
            .with_plots(generic.plots)
            .with_draw_bonds(draw_bonds))
    }

    fn read(
        mut input: SpringsaladData,
        progress: &mut ProgressReporter<'_>,
    ) -> Result<TrajectoryData> {
        let text = input.sim_view_txt_file.as_text().map_err(|error| {
            SimulariumError::input(format!("Error reading input SpringSaLaD data: {error}"))
        })?;
        let lines: Vec<&str> = text.lines().collect();
        let (mut agent_data, box_size) =
            parse_springsalad_data(&lines, &mut input.display_data, input.draw_bonds, progress)?;
        // There is no centering option for this engine: SpringSaLaD's
        // coordinates are already centered on the origin.
        let scale_factor = scale_agent_data(&mut agent_data, input.meta_data.scale_factor);
        // Give each "Link" fiber a position: the middle of its two points.
        center_fiber_positions(&mut agent_data);
        // display data (geometry and color), keyed by display name
        for display in input.display_data.values() {
            agent_data
                .display_data
                .insert(display.name.clone(), display.clone());
        }
        if input.draw_bonds {
            agent_data.display_data.insert(
                LINK_TYPE_NAME.to_string(),
                DisplayData::new(LINK_TYPE_NAME, DisplayType::Fiber),
            );
        }
        input.meta_data.scale_factor = Some(scale_factor);
        input.meta_data.set_box_size(Some(box_size), scale_factor);
        Ok(TrajectoryData {
            meta_data: input.meta_data,
            agent_data,
            time_units: UnitData::seconds(),
            spatial_units: UnitData::new("nm", 1.0 / scale_factor)?,
            plots: input.plots,
        })
    }
}

/// First pass over the file: the number of timesteps and the largest number
/// of agents in one timestep, to size the tables (Python: `_parse_dimensions`).
fn parse_dimensions(lines: &[&str], draw_bonds: bool) -> DimensionData {
    let mut result = DimensionData {
        total_steps: 0,
        max_agents: 0,
        max_subpoints: if draw_bonds { SUBPOINTS_PER_LINK } else { 0 },
    };
    let mut agents = 0;
    for line in lines {
        if line.contains("CurrentTime") {
            // beginning of a frame
            result.max_agents = result.max_agents.max(agents);
            agents = 0;
            result.total_steps += 1;
        }
        if line.contains("ID") {
            agents += 1; // line has data for one agent
        }
        if draw_bonds && line.contains("Link") {
            agents += 1; // line has data for a bond
        }
    }
    result.max_agents = result.max_agents.max(agents);
    result
}

/// One line of the file split into columns, with helpers to read a column
/// as a number. Missing columns and unparsable numbers become `InputData`
/// errors that name the line.
///
/// The lifetime `'a` says the columns are slices *of the file's text*: they
/// are not copied, so this struct may not outlive that text.
struct Columns<'a> {
    cols: Vec<&'a str>,
    line_number: usize,
}

impl<'a> Columns<'a> {
    fn new(line: &'a str, line_index: usize) -> Self {
        Self {
            cols: line.split_whitespace().collect(),
            line_number: line_index + 1,
        }
    }

    fn error(&self, issue: impl AsRef<str>) -> SimulariumError {
        SimulariumError::input(format!(
            "SpringSaLaD data line {}: {}",
            self.line_number,
            issue.as_ref()
        ))
    }

    fn text(&self, index: usize) -> Result<&'a str> {
        // `.get(i)` returns `None` instead of panicking when `i` is out of
        // range; `.copied()` turns the `&&str` it yields into a `&str`.
        self.cols.get(index).copied().ok_or_else(|| {
            self.error(format!(
                "expected at least {} columns, found {}",
                index + 1,
                self.cols.len()
            ))
        })
    }

    fn float(&self, index: usize) -> Result<f64> {
        let text = self.text(index)?;
        text.parse()
            .map_err(|_| self.error(format!("'{text}' is not a number")))
    }

    fn int(&self, index: usize) -> Result<i64> {
        let text = self.text(index)?;
        text.parse()
            .map_err(|_| self.error(format!("'{text}' is not a whole number")))
    }
}

/// Second pass: fill the tables and read the box size
/// (Python: `_parse_springsalad_data`, without the scaling at its end).
fn parse_springsalad_data(
    lines: &[&str],
    display_data: &mut IndexMap<String, DisplayData>,
    draw_bonds: bool,
    progress: &mut ProgressReporter<'_>,
) -> Result<(AgentData, [f64; 3])> {
    let mut result = AgentData::from_dimensions(parse_dimensions(lines, draw_bonds));
    let mut box_size = [0.0; VALUES_PER_3D_POINT];
    // `None` until the first "CurrentTime" line; Python starts at -1.
    let mut time_index: Option<usize> = None;
    let mut agent_index = 0;
    let mut max_uid = 0;
    // particle ID -> position in the frame being read, to draw the bonds
    let mut scene_agent_positions: HashMap<i64, [f64; 3]> = HashMap::new();
    let before_first_scene = "particle or link listed before the first 'CurrentTime' line";

    // The tables are indexed directly below (`result.times[t]`, ...), which
    // would panic if an index were out of range. It cannot be: the first
    // pass counted frames and agents with the very same `contains` tests.
    for (line_index, line) in lines.iter().enumerate() {
        let cols = Columns::new(line, line_index);
        // Separate `if`s, not `else if`: Python tests each word on its own.
        if line.contains("xsize") {
            box_size[0] = 2.0 * cols.float(1)?;
        }
        if line.contains("ysize") {
            box_size[1] = 2.0 * cols.float(1)?;
        }
        // the box is as tall as the two compartments together
        if line.contains("z_outside") {
            box_size[2] += 2.0 * cols.float(1)?;
        }
        if line.contains("z_inside") {
            box_size[2] += 2.0 * cols.float(1)?;
        }
        if line.contains("CurrentTime") {
            // beginning of a scene (timepoint)
            agent_index = 0;
            let t = time_index.map_or(0, |t| t + 1);
            // the first word after "CurrentTime"
            let time_text = line
                .split("CurrentTime")
                .nth(1)
                .and_then(|rest| rest.split_whitespace().next())
                .ok_or_else(|| cols.error("no value after 'CurrentTime'"))?;
            result.times[t] = time_text
                .parse()
                .map_err(|_| cols.error(format!("'{time_text}' is not a number")))?;
            time_index = Some(t);
            scene_agent_positions.clear();
            max_uid = 0;
        }
        if line.contains("ID") {
            // line has data for one agent in the scene
            let t = time_index.ok_or_else(|| cols.error(before_first_scene))?;
            let a = agent_index;
            let particle_id = cols.int(1)?;
            let file_radius = cols.float(2)?;
            let raw_type_name = cols.text(3)?;
            let position = [cols.float(4)?, cols.float(5)?, cols.float(6)?];
            result.n_agents[t] += 1;
            result.unique_ids[(t, a)] = particle_id;
            result.types[t].push(get_display_type_name_from_raw(raw_type_name, display_data));
            scene_agent_positions.insert(particle_id, position);
            result.positions[(t, a)].copy_from_slice(&position);
            // the user-provided radius for this type, or the one in the file
            result.radii[(t, a)] = get_display_data_for_agent(raw_type_name, display_data)
                .and_then(|display| display.radius)
                .unwrap_or(file_radius);
            agent_index += 1;
        }
        if draw_bonds && line.contains("Link") {
            // line has data for a bond: `Link <id> : <id>`
            let t = time_index.ok_or_else(|| cols.error(before_first_scene))?;
            let a = agent_index;
            // `let ... else` deals with the "not found" case right here and
            // leaves the two positions in scope for the code after it.
            let (Some(start), Some(end)) = (
                scene_agent_positions.get(&cols.int(1)?),
                scene_agent_positions.get(&cols.int(3)?),
            ) else {
                return Err(SimulariumError::input(format!(
                    "Could not find particle ID connected by Link \
                     at timepoint {t} in SpringSaLaD data, \
                     try converting without drawing bonds"
                )));
            };
            result.n_agents[t] += 1;
            result.viz_types[(t, a)] = viz_type::FIBER;
            // Python numbers the links 0, 1, 2, ... afresh in each frame.
            result.unique_ids[(t, a)] = max_uid;
            max_uid += 1;
            result.types[t].push(LINK_TYPE_NAME.to_string());
            result.n_subpoints[(t, a)] = SUBPOINTS_PER_LINK;
            let subpoints = &mut result.subpoints[(t, a)];
            subpoints[..VALUES_PER_3D_POINT].copy_from_slice(start);
            subpoints[VALUES_PER_3D_POINT..SUBPOINTS_PER_LINK].copy_from_slice(end);
            agent_index += 1;
        }
        progress.report((line_index + 1) as f64 / lines.len() as f64);
    }
    let Some(last_time_index) = time_index else {
        return Err(SimulariumError::input(
            "SpringSaLaD data has no scenes (no 'CurrentTime' line), \
             please provide a SIM_VIEW txt file",
        ));
    };
    result.n_timesteps = Some(last_time_index + 1);
    Ok((result, box_size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_count_scenes_particles_and_links() {
        let lines = [
            "xsize 50.0",
            "SceneNumber 0 CurrentTime 0.0",
            "ID 1 2.0 A 0 0 0",
            "ID 2 2.0 A 0 0 1",
            "Link 1 : 2",
            "",
            "SceneNumber 1 CurrentTime 0.1",
            "ID 1 2.0 A 0 0 0",
        ];
        assert_eq!(
            parse_dimensions(&lines, true),
            DimensionData {
                total_steps: 2,
                max_agents: 3,
                max_subpoints: 6
            }
        );
        assert_eq!(parse_dimensions(&lines, false), DimensionData::new(2, 2));
        assert_eq!(parse_dimensions(&[], false), DimensionData::new(0, 0));
    }
}
