//! Python: `medyan/medyan_converter.py`

use super::MedyanData;
use crate::constants::{VALUES_PER_3D_POINT, viz_type};
use crate::converter::{
    Converter, EngineInfo, EngineInput, InputFileSpec, OptionSpec, ProgressReporter,
};
use crate::data::{AgentData, DimensionData, DisplayData, DisplayType, TrajectoryData, UnitData};
use crate::error::{Result, SimulariumError};
use crate::spatial::{center_and_scale_agent_data, center_fiber_positions, scale_agent_data};
use indexmap::IndexMap;
use serde_json::Value;
use std::collections::HashMap;

/// Reads MEDYAN's `snapshot.traj` output file.
///
/// Frames are separated by blank lines. The first line of a frame gives the
/// time and how many objects follow; each object takes two lines, a header
/// and its coordinates:
///
/// ```text
/// 1 1.000038293 2 1 1 0 0       step, time, n filaments, n linkers, n motors, ...
/// FILAMENT 0 0 3 1 3            id, type, number of points, ...
/// 443.3 369.8 293.1 458.4 366.5 274.4 525.5 351.3 191.1     x y z of each point
/// LINKER 7 1                    id, type
/// 657.3 421.4 212.7 662.1 436.2 182.6                       x y z of both ends
/// MOTOR 57 1 1                  id, type, ...
/// 541.3 216.8 307.3 584.5 412.7 381.2
/// ```
///
/// Every object becomes a fiber. Linkers and motors named in
/// [`MedyanData::agents_with_endpoints`] also get a sphere at each end.
pub struct MedyanConverter;

/// Key of the snapshot file in [`EngineInput::files`].
const FILE_KEY: &str = "snapshot_file";
/// Keys of the options in [`EngineInput::options`].
const CENTER_KEY: &str = "center";
const ENDPOINTS_KEY: &str = "agents_with_endpoints";
const DRAW_FIBER_POINTS_KEY: &str = "draw_fiber_points";

/// Linkers and motors are lines between two points.
const SUBPOINTS_PER_LINK: usize = 2 * VALUES_PER_3D_POINT;

impl Converter for MedyanConverter {
    type Input = MedyanData;

    const INFO: EngineInfo = EngineInfo {
        id: "medyan",
        name: "MEDYAN",
        description: "Mechanochemical simulator of active networks (filaments, cross-linkers \
                      and motors). Reads the snapshot.traj output file; times are in seconds \
                      and distances in nanometers. Display data is keyed by object kind and \
                      MEDYAN type ID: `filament0`, `linker1`, `motor0`, ...",
        url: "http://medyan.org/",
        input_files: &[InputFileSpec {
            key: FILE_KEY,
            description: "MEDYAN trajectory output file `snapshot.traj`",
            extensions: &["traj"],
            required: true,
            multiple: false,
        }],
        options: &[
            OptionSpec {
                key: CENTER_KEY,
                description: "Center the data around the origin (true or false)",
                default: "true",
            },
            OptionSpec {
                key: ENDPOINTS_KEY,
                description: "List of display names of linkers and motors for which to also \
                              draw a sphere at each of the two end points, \
                              e.g. [\"linker0\", \"Myosin\"]",
                default: "[]",
            },
            OptionSpec {
                key: DRAW_FIBER_POINTS_KEY,
                description: "Also draw spheres along each fiber (true or false). Accepted \
                              for compatibility with the Python package, where it has no effect",
                default: "false",
            },
        ],
    };

    /// The generic input has one flat `display_data` map keyed by text, so
    /// its keys name the object kind and the MEDYAN type ID together:
    /// `"filament0"`, `"linker1"`, `"motor0"` (the same as the default
    /// display names). `time_units` and `spatial_units` are ignored: like
    /// the Python `MedyanData`, this engine has fixed units.
    fn input_from_generic(mut generic: EngineInput) -> Result<MedyanData> {
        let mut input = MedyanData::new(generic.take_file(FILE_KEY)?)
            .with_center(generic.bool_option(CENTER_KEY, true)?)
            .with_draw_fiber_points(generic.bool_option(DRAW_FIBER_POINTS_KEY, false)?)
            .with_agents_with_endpoints(string_list_option(&generic, ENDPOINTS_KEY)?);
        for (key, display) in generic.display_data {
            let (object_type, type_id) = parse_display_key(&key)?;
            let table = match object_type {
                ObjectType::Filament => &mut input.filament_display_data,
                ObjectType::Linker => &mut input.linker_display_data,
                ObjectType::Motor => &mut input.motor_display_data,
            };
            table.insert(type_id, display);
        }
        input.meta_data = generic.meta_data;
        input.plots = generic.plots;
        Ok(input)
    }

    fn read(input: MedyanData, progress: &mut ProgressReporter<'_>) -> Result<TrajectoryData> {
        let text = input.snapshot_file.as_text().map_err(|error| {
            SimulariumError::input(format!("Error reading input medyan data: {error}"))
        })?;
        let lines: Vec<&str> = text.lines().collect();
        // Move the three display tables out of `input` into one array that
        // can be indexed by object type (see `DisplayTables`).
        let mut display_tables: DisplayTables = [
            input.filament_display_data,
            input.linker_display_data,
            input.motor_display_data,
        ];
        let mut agent_data = parse_objects(
            &lines,
            &mut display_tables,
            &input.agents_with_endpoints,
            progress,
        )?;
        let mut meta_data = input.meta_data;
        let scale_factor = if input.center {
            center_and_scale_agent_data(&mut agent_data, meta_data.scale_factor)
        } else {
            scale_agent_data(&mut agent_data, meta_data.scale_factor)
        };
        // Until here a fiber's points were absolute coordinates and its own
        // position was zero. Move each fiber's position to the middle of
        // its points and make the points relative to it.
        center_fiber_positions(&mut agent_data);
        // display data (geometry and color), keyed by display name
        for table in display_tables {
            for (_, mut display) in table {
                // Everything MEDYAN writes is a fiber, whatever the user said.
                if display.display_type != DisplayType::None {
                    display.display_type = DisplayType::Fiber;
                }
                agent_data
                    .display_data
                    .insert(display.name.clone(), display);
            }
        }
        meta_data.scale_factor = Some(scale_factor);
        meta_data.set_box_size(None, scale_factor);
        Ok(TrajectoryData {
            meta_data,
            agent_data,
            time_units: UnitData::seconds(),
            spatial_units: UnitData::new("nm", 1.0 / scale_factor)?,
            plots: input.plots,
        })
    }
}

/// The three kinds of object the converter reads.
///
/// `#[derive(Clone, Copy)]` makes the enum behave like a number: passing it
/// to a function copies it instead of moving it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObjectType {
    Filament,
    Linker,
    Motor,
}

impl ObjectType {
    /// The kind of object a line starts, if any. Like Python this looks for
    /// the word anywhere in the line, in this order.
    fn of_line(line: &str) -> Option<Self> {
        if line.contains("FILAMENT") {
            Some(Self::Filament)
        } else if line.contains("LINKER") {
            Some(Self::Linker)
        } else if line.contains("MOTOR") {
            Some(Self::Motor)
        } else {
            None
        }
    }

    /// The lower-case name, used in default display names ("linker0").
    fn name(self) -> &'static str {
        match self {
            Self::Filament => "filament",
            Self::Linker => "linker",
            Self::Motor => "motor",
        }
    }

    /// Position in a per-type array such as [`DisplayTables`]. `as usize`
    /// turns an enum variant into its number (0, 1, 2 in declaration order).
    fn index(self) -> usize {
        self as usize
    }
}

/// MEDYAN type ID -> display data, one table per [`ObjectType`]
/// (Python: `input_data.display_data[object_type][raw_tid]`).
type DisplayTables = [IndexMap<i64, DisplayData>; 3];

/// Splits a key of the generic display data such as `"linker12"` into the
/// object type and the MEDYAN type ID. Upper/lower case does not matter.
fn parse_display_key(key: &str) -> Result<(ObjectType, i64)> {
    let lower = key.trim().to_lowercase();
    for object_type in [ObjectType::Filament, ObjectType::Linker, ObjectType::Motor] {
        // `strip_prefix` returns the rest of the string if it starts with
        // the prefix, `None` if not.
        if let Some(rest) = lower.strip_prefix(object_type.name())
            && let Ok(type_id) = rest.trim().parse()
        {
            return Ok((object_type, type_id));
        }
    }
    Err(SimulariumError::data(format!(
        "MEDYAN display data key '{key}' should be 'filament', 'linker' or 'motor' \
         followed by the MEDYAN type ID, e.g. 'filament0'"
    )))
}

/// Reads an option that is a list of strings (absent = empty list).
fn string_list_option(generic: &EngineInput, key: &str) -> Result<Vec<String>> {
    let wrong_type = || SimulariumError::data(format!("option '{key}' should be a list of names"));
    match generic.options.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            // `collect` can gather an iterator of `Result`s into one
            // `Result<Vec<_>>`: the first error, or all the values.
            .map(|item| item.as_str().map(str::to_string).ok_or_else(wrong_type))
            .collect(),
        Some(_) => Err(wrong_type()),
    }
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
            "Error reading input medyan data: line {}: {}",
            self.line_number,
            issue.as_ref()
        ))
    }

    fn text(&self, index: usize) -> Result<&'a str> {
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

    /// A whole number that may be negative (IDs).
    fn int(&self, index: usize) -> Result<i64> {
        let text = self.text(index)?;
        text.parse()
            .map_err(|_| self.error(format!("'{text}' is not a whole number")))
    }

    /// A whole number that may not be negative (counts).
    fn count(&self, index: usize) -> Result<usize> {
        let text = self.text(index)?;
        text.parse()
            .map_err(|_| self.error(format!("'{text}' is not a count")))
    }

    /// The number of objects announced by the first line of a frame:
    /// filaments + linkers + motors.
    fn n_objects(&self) -> Result<usize> {
        Ok(self.count(2)? + self.count(3)? + self.count(4)?)
    }
}

/// The display name for the object started by this line, adding a default
/// `DisplayData` for its type if there is none yet
/// (Python: `_get_display_type_name`).
fn get_display_type_name(
    cols: &Columns<'_>,
    object_type: ObjectType,
    display_tables: &mut DisplayTables,
) -> Result<String> {
    let raw_tid = cols.int(2)?;
    // `entry(key).or_insert_with(make)` looks the key up and, only if it is
    // missing, inserts what the closure builds; either way it hands back a
    // reference to the value in the map.
    let display = display_tables[object_type.index()]
        .entry(raw_tid)
        .or_insert_with(|| {
            DisplayData::new(
                format!("{}{raw_tid}", object_type.name()),
                DisplayType::Fiber,
            )
        });
    Ok(display.name.clone())
}

/// Should the end points of the object started by this line also be drawn
/// as spheres? (Python: `_draw_endpoints`)
fn draw_endpoints(
    cols: &Columns<'_>,
    object_type: ObjectType,
    display_tables: &mut DisplayTables,
    agents_with_endpoints: &[String],
) -> Result<bool> {
    if object_type == ObjectType::Filament {
        return Ok(false);
    }
    let type_name = get_display_type_name(cols, object_type, display_tables)?;
    Ok(agents_with_endpoints.contains(&type_name))
}

/// First pass over the file: the number of timesteps, the largest number of
/// agents in one timestep and of subpoints on one agent, to size the tables
/// (Python: `_parse_data_dimensions`).
fn parse_dimensions(
    lines: &[&str],
    display_tables: &mut DisplayTables,
    agents_with_endpoints: &[String],
) -> Result<DimensionData> {
    let mut result = DimensionData::new(0, 0);
    let mut agents = 0;
    let mut at_frame_start = true;
    for (line_index, line) in lines.iter().enumerate() {
        if line.is_empty() {
            at_frame_start = true;
            continue;
        }
        let cols = Columns::new(line, line_index);
        if at_frame_start {
            // start of timestep
            result.max_agents = result.max_agents.max(agents);
            agents = cols.n_objects()?;
            result.total_steps += 1;
            at_frame_start = false;
        } else if let Some(object_type) = ObjectType::of_line(line) {
            // start of object
            if draw_endpoints(&cols, object_type, display_tables, agents_with_endpoints)? {
                agents += 2;
            }
            let subpoints = match object_type {
                // a filament of N points has 3 * N subpoint values
                ObjectType::Filament => VALUES_PER_3D_POINT * cols.count(3)?,
                ObjectType::Linker | ObjectType::Motor => SUBPOINTS_PER_LINK,
            };
            result.max_subpoints = result.max_subpoints.max(subpoints);
        }
    }
    result.max_agents = result.max_agents.max(agents);
    Ok(result)
}

/// Second pass: fill the tables (Python: `_get_trajectory_data`, without
/// the centering and scaling at its end).
fn parse_objects(
    lines: &[&str],
    display_tables: &mut DisplayTables,
    agents_with_endpoints: &[String],
    progress: &mut ProgressReporter<'_>,
) -> Result<AgentData> {
    let dimensions = parse_dimensions(lines, display_tables, agents_with_endpoints)?;
    let mut result = AgentData::from_dimensions(dimensions);
    // The current frame. `started` is false until the first frame begins
    // (Python counts from -1 instead).
    let mut t = 0;
    let mut started = false;
    let mut agent_index = 0;
    let mut at_frame_start = true;
    let mut parsing_object = false;
    let mut end_points = false;
    // MEDYAN numbers filaments, linkers and motors separately, each from 0.
    // The viewer needs IDs that are unique across all of them, so every
    // (kind, MEDYAN ID) pair gets the next free number the first time it
    // shows up, and keeps it in later frames.
    let mut uids: [HashMap<i64, i64>; 3] = [HashMap::new(), HashMap::new(), HashMap::new()];
    let mut last_uid = 0;

    for (line_index, line) in lines.iter().enumerate() {
        progress.report((line_index + 1) as f64 / lines.len() as f64);
        if line.is_empty() {
            at_frame_start = true;
            continue;
        }
        let cols = Columns::new(line, line_index);
        // Table cells are indexed directly below, which panics when out of
        // range. Frames cannot be (the first pass counted them the same
        // way), but a frame may hold more objects than its first line
        // announced, so every agent index goes through this check first.
        let check_agent = |index: usize| {
            if index < dimensions.max_agents {
                Ok(index)
            } else {
                Err(cols.error(
                    "more objects than the first line of the frame announces \
                     (number of filaments, linkers and motors)",
                ))
            }
        };
        if at_frame_start {
            // start of timestep
            if started {
                t += 1;
            }
            started = true;
            agent_index = 0;
            result.times[t] = cols.float(1)?;
            result.n_agents[t] = cols.n_objects()?;
            at_frame_start = false;
        }
        if let Some(object_type) = ObjectType::of_line(line) {
            // start of object
            let a = check_agent(agent_index)?;
            result.viz_types[(t, a)] = viz_type::FIBER;
            end_points = draw_endpoints(&cols, object_type, display_tables, agents_with_endpoints)?;
            // unique instance ID
            let raw_uid = cols.int(1)?;
            let uid = *uids[object_type.index()].entry(raw_uid).or_insert_with(|| {
                let uid = last_uid;
                // an object with end points uses three IDs: line, end, end
                last_uid += if end_points { 3 } else { 1 };
                uid
            });
            result.unique_ids[(t, a)] = uid;
            // type name
            let raw_tid = cols.int(2)?;
            let type_name = get_display_type_name(&cols, object_type, display_tables)?;
            result.types[t].push(type_name);
            // radius: the user's for this type, or 1.0
            let radius = display_tables[object_type.index()]
                .get(&raw_tid)
                .and_then(|display| display.radius)
                .unwrap_or(1.0);
            result.radii[(t, a)] = radius;
            result.n_subpoints[(t, a)] = match object_type {
                ObjectType::Filament => cols.count(3)? * VALUES_PER_3D_POINT,
                ObjectType::Linker | ObjectType::Motor => SUBPOINTS_PER_LINK,
            };
            if end_points {
                // Two spheres right after the fiber. Their positions are
                // filled in when the coordinate line is read.
                // Python reads the name back from the type list *by agent
                // index*; the two only disagree in broken files.
                let end_type = match result.types[t].get(a) {
                    Some(fiber_type) => format!("{fiber_type} End"),
                    None => return Err(cols.error("object without coordinates before this one")),
                };
                for i in 1..=2 {
                    let end = check_agent(a + i)?;
                    result.viz_types[(t, end)] = viz_type::DEFAULT;
                    result.unique_ids[(t, end)] = uid + i as i64;
                    result.types[t].push(end_type.clone());
                    result.radii[(t, end)] = 2.0 * radius;
                }
                // `entry(...).or_insert_with(...)`: add only if missing
                result
                    .display_data
                    .entry(end_type.clone())
                    .or_insert_with(|| DisplayData::new(end_type, DisplayType::Sphere));
            }
            parsing_object = true;
        } else if parsing_object {
            // object coordinates: x y z x y z ...
            let a = check_agent(agent_index)?;
            for i in 0..cols.cols.len() {
                let value = cols.float(i)?;
                if i >= dimensions.max_subpoints {
                    return Err(cols.error("more coordinates than any object announces"));
                }
                result.subpoints[(t, a)][i] = value;
                if end_points {
                    // point number i / 3 is the position of that end's sphere
                    let end = check_agent(a + i / VALUES_PER_3D_POINT + 1)?;
                    result.positions[(t, end)][i % VALUES_PER_3D_POINT] = value;
                }
            }
            parsing_object = false;
            agent_index += 1;
            if end_points {
                agent_index += 2;
                result.n_agents[t] += 2;
            }
        }
    }
    if !started {
        return Err(SimulariumError::input(
            "Error reading input medyan data: the file has no frames",
        ));
    }
    result.n_timesteps = Some(t + 1);

    // The first line of each frame said how many agents there are; make the
    // list of type names agree with it.
    for (frame, (types, n_agents)) in result.types.iter_mut().zip(&result.n_agents).enumerate() {
        if types.len() < *n_agents {
            return Err(SimulariumError::input(format!(
                "Error reading input medyan data: frame {frame} announces {n_agents} agents \
                 but has only {}",
                types.len()
            )));
        }
        // Python leaves surplus objects in its tables but never writes them.
        types.truncate(*n_agents);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_display() -> DisplayTables {
        [IndexMap::new(), IndexMap::new(), IndexMap::new()]
    }

    #[test]
    fn dimensions_count_frames_objects_and_points() {
        let lines = [
            "0 0 1 0 0 0 0",
            "FILAMENT 0 0 2 0 0",
            "0 0 0 1 1 1",
            "",
            "1 1.5 1 1 0 0 0",
            "FILAMENT 0 0 4 0 0",
            "0 0 0 1 1 1 2 2 2 3 3 3",
            "LINKER 3 1",
            "0 0 0 1 1 1",
        ];
        let mut tables = no_display();
        assert_eq!(
            parse_dimensions(&lines, &mut tables, &[]).unwrap(),
            DimensionData {
                total_steps: 2,
                max_agents: 2,
                max_subpoints: 12
            }
        );
        // the first pass already registered the linker type
        assert_eq!(tables[ObjectType::Linker.index()][&1].name, "linker1");
        // two more agents for the linker's end points
        assert_eq!(
            parse_dimensions(&lines, &mut no_display(), &["linker1".to_string()])
                .unwrap()
                .max_agents,
            4
        );
    }

    #[test]
    fn display_keys_name_kind_and_type_id() {
        assert_eq!(
            parse_display_key("filament0").unwrap(),
            (ObjectType::Filament, 0)
        );
        assert_eq!(
            parse_display_key("Linker12").unwrap(),
            (ObjectType::Linker, 12)
        );
        assert_eq!(
            parse_display_key("motor 3").unwrap(),
            (ObjectType::Motor, 3)
        );
        for bad in ["actin", "filament", "motorX", "1"] {
            assert!(matches!(
                parse_display_key(bad),
                Err(SimulariumError::Data(_))
            ));
        }
    }
}
