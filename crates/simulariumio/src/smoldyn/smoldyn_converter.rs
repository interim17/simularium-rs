//! Python: `smoldyn/smoldyn_converter.py`

use super::SmoldynData;
use crate::converter::{
    Converter, EngineInfo, EngineInput, InputFileSpec, OptionSpec, ProgressReporter,
    get_display_data_for_agent, get_display_type_name_from_raw,
};
use crate::data::{AgentData, DimensionData, DisplayData, TrajectoryData};
use crate::error::{Result, SimulariumError};
use crate::spatial::{center_and_scale_agent_data, scale_agent_data};
use indexmap::IndexMap;

/// Reads simulation trajectories written by Smoldyn's `listmols` command.
///
/// The file is plain text. A line with two columns starts a timestep
/// (`<time> <something>`); the lines after it list one molecule each:
///
/// ```text
/// 0.01 0
/// S(solution) -0.813601 -0.465024 500        name x y id      (2D)
/// green(solution) 23.4545 49.2404 12.29 130  name x y z id    (3D)
/// ```
///
/// A struct with no fields: it carries no data and only exists as the type
/// that the [`Converter`] implementation hangs on.
pub struct SmoldynConverter;

/// Key of the Smoldyn output file in [`EngineInput::files`].
const FILE_KEY: &str = "smoldyn_file";
/// Key of the centering option in [`EngineInput::options`].
const CENTER_KEY: &str = "center";

impl Converter for SmoldynConverter {
    type Input = SmoldynData;

    const INFO: EngineInfo = EngineInfo {
        id: "smoldyn",
        name: "Smoldyn",
        description: "Particle-based reaction-diffusion simulator. \
                      Reads the text output of its `listmols` command.",
        url: "http://www.smoldyn.org",
        input_files: &[InputFileSpec {
            key: FILE_KEY,
            description: "Smoldyn output file written by `cmd n 1 executiontime` and `cmd n 1 listmols`",
            extensions: &["txt"],
            required: true,
            multiple: false,
        }],
        options: &[OptionSpec {
            key: CENTER_KEY,
            description: "Center the data around the origin",
            default: "true",
        }],
    };

    fn input_from_generic(mut generic: EngineInput) -> Result<SmoldynData> {
        let center = generic.bool_option(CENTER_KEY, true)?;
        let mut input = SmoldynData::new(generic.take_file(FILE_KEY)?)
            .with_meta_data(generic.meta_data)
            .with_display_data(generic.display_data)
            .with_plots(generic.plots)
            .with_center(center);
        // `if let Some(x) = option` runs the block only when there is a value
        if let Some(units) = generic.time_units {
            input.time_units = units;
        }
        if let Some(units) = generic.spatial_units {
            input.spatial_units = units;
        }
        Ok(input)
    }

    fn read(mut input: SmoldynData, progress: &mut ProgressReporter<'_>) -> Result<TrajectoryData> {
        let text = input.smoldyn_file.as_text().map_err(|error| {
            SimulariumError::input(format!("Error reading input smoldyn data: {error}"))
        })?;
        let lines: Vec<&str> = text.lines().collect();
        // Borrow only the display data mutably: `text` (and so `lines`) still
        // borrows `input.smoldyn_file`, and Rust allows separate borrows of
        // separate fields.
        let mut agent_data = parse_objects(&lines, &mut input.display_data, progress)?;
        let scale_factor = if input.center {
            center_and_scale_agent_data(&mut agent_data, input.meta_data.scale_factor)
        } else {
            scale_agent_data(&mut agent_data, input.meta_data.scale_factor)
        };
        // display data (geometry and color), keyed by display name
        for display in input.display_data.values() {
            agent_data
                .display_data
                .insert(display.name.clone(), display.clone());
        }
        // The positions were multiplied by the scale factor, so one spatial
        // unit now stands for 1/scale_factor of the original unit.
        input.spatial_units.multiply(1.0 / scale_factor);
        input.meta_data.scale_factor = Some(scale_factor);
        input.meta_data.set_box_size(None, scale_factor);
        // The parts of `input` are *moved* into the result: no copies.
        Ok(TrajectoryData {
            meta_data: input.meta_data,
            agent_data,
            time_units: input.time_units,
            spatial_units: input.spatial_units,
            plots: input.plots,
        })
    }
}

/// A line that starts a timestep has exactly two columns.
fn is_time_line(line: &str) -> bool {
    line.split_whitespace().count() == 2
}

/// First pass over the file: the number of timesteps and the largest number
/// of agents in one timestep, to size the tables (Python: `_parse_dimensions`).
fn parse_dimensions(lines: &[&str]) -> DimensionData {
    let mut result = DimensionData::new(0, 0);
    let mut agents = 0;
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        if is_time_line(line) {
            result.max_agents = result.max_agents.max(agents);
            agents = 0;
            result.total_steps += 1;
        } else {
            agents += 1;
        }
    }
    result.max_agents = result.max_agents.max(agents);
    result
}

/// Second pass: fill the tables (Python: `_parse_objects`).
fn parse_objects(
    lines: &[&str],
    display_data: &mut IndexMap<String, DisplayData>,
    progress: &mut ProgressReporter<'_>,
) -> Result<AgentData> {
    let mut result = AgentData::from_dimensions(parse_dimensions(lines));
    // `None` until the first time line; Python starts at -1.
    let mut time_index: Option<usize> = None;
    let mut agent_index = 0;
    // `enumerate` adds the line number, for progress and error messages.
    for (line_number, line) in lines.iter().enumerate() {
        progress.report((line_number + 1) as f64 / lines.len() as f64);
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.is_empty() {
            continue;
        }
        // A closure that builds the error for an unparsable column. It
        // captures `line_number` from the surrounding scope.
        let bad_value = |what: &str, text: &str| {
            SimulariumError::input(format!(
                "Smoldyn data line {}: '{text}' is not a valid {what}",
                line_number + 1
            ))
        };
        if cols.len() == 2 {
            if let Some(t) = time_index {
                result.n_agents[t] = agent_index;
            }
            agent_index = 0;
            let t = time_index.map_or(0, |t| t + 1);
            result.times[t] = cols[0].parse().map_err(|_| bad_value("time", cols[0]))?;
            time_index = Some(t);
            continue;
        }
        if cols.len() < 4 {
            return Err(SimulariumError::input(
                "Smoldyn data is not formatted as expected, \
                 please use the Smoldyn `listmols` command for output",
            ));
        }
        let Some(t) = time_index else {
            return Err(SimulariumError::input(
                "Smoldyn data lists molecules before the first time step, \
                 please use the Smoldyn `executiontime` command for output",
            ));
        };
        let a = agent_index;
        let is_3d = cols.len() > 4;
        let id_text = if is_3d { cols[4] } else { cols[3] };
        result.unique_ids[(t, a)] = id_text
            .parse()
            .map_err(|_| bad_value("molecule ID", id_text))?;
        let raw_type_name = cols[0];
        result.types[t].push(get_display_type_name_from_raw(raw_type_name, display_data));
        let coordinate = |text: &str| {
            text.parse::<f64>()
                .map_err(|_| bad_value("coordinate", text))
        };
        let position = [
            coordinate(cols[1])?,
            coordinate(cols[2])?,
            if is_3d { coordinate(cols[3])? } else { 0.0 },
        ];
        result.positions[(t, a)].copy_from_slice(&position);
        // the user-provided radius for this type, or 1.0
        result.radii[(t, a)] = get_display_data_for_agent(raw_type_name, display_data)
            .and_then(|display| display.radius)
            .unwrap_or(1.0);
        agent_index += 1;
    }
    let Some(t) = time_index else {
        return Err(SimulariumError::input(
            "Smoldyn data has no time steps, \
             please use the Smoldyn `executiontime` and `listmols` commands for output",
        ));
    };
    result.n_agents[t] = agent_index;
    result.n_timesteps = Some(t + 1);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_count_steps_and_agents() {
        let lines = [
            "0 0", "A 1 2 3", "A 1 2 4", "", "0.1 0", "A 1 2 3", "B 1 2 5", "B 1 2 6",
        ];
        assert_eq!(parse_dimensions(&lines), DimensionData::new(2, 3));
        assert_eq!(parse_dimensions(&[]), DimensionData::new(0, 0));
    }
}
