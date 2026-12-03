//! Python: `cytosim/cytosim_converter.py`

use super::{CytosimData, CytosimObjectInfo};
use crate::constants::{VALUES_PER_3D_POINT, viz_type};
use crate::converter::{
    Converter, EngineInfo, EngineInput, InputFileSpec, OptionSpec, ProgressReporter,
};
use crate::data::{
    AgentData, Axis, DimensionData, DisplayData, DisplayType, TrajectoryData, UnitData,
};
use crate::error::{Result, SimulariumError};
use crate::spatial::{center_fiber_positions, scale_agent_data};
use crate::util::json_to_f64;
use indexmap::IndexMap;
use std::collections::{HashMap, HashSet};

/// Reads the text reports written by Cytosim's `report` tool, one file per
/// kind of object.
///
/// Lines starting with `%` are structure: `% frame` starts a timestep,
/// `% time` gives its time, and in a fiber report `% fiber` starts a fiber.
/// All other lines are data:
///
/// ```text
/// % frame   0
/// % time 0.000
/// % report fiber:point
/// % identity      posX      posY      posZ curvature
/// %   fiber f1:0001  0.1000            f<type ID>:<fiber ID>
///          1   +0.3693   +0.3680   +0.1678    0.0000      one line per point: id x y z
///          1   +0.3055   +0.4387   +0.1984    0.0000
/// % end
/// ```
///
/// and for solids, singles and couples, one line per object:
///
/// ```text
/// %    class  identity      posX      posY      posZ     fiber  abscissa
///          2         1   +0.2061   -0.3991   +0.8935         0         0
/// ```
///
/// Fibers become fibers, everything else spheres.
pub struct CytosimConverter;

/// The object types offered through the generic [`EngineInput`]: the key of
/// the file in `EngineInput::files`, which is also the key in
/// [`CytosimData::object_info`]. The files are read in this order.
const OBJECT_TYPES: [&str; 4] = ["fibers", "solids", "singles", "couples"];
/// Key of the option in [`EngineInput::options`].
const DRAW_FIBER_POINTS_KEY: &str = "draw_fiber_points";

impl Converter for CytosimConverter {
    type Input = CytosimData;

    const INFO: EngineInfo = EngineInfo {
        id: "cytosim",
        name: "Cytosim",
        description: "Cytoskeleton simulator (fibers, solids, and single or coupled motors). \
                      Reads the text files written by its `report` tool, one file per kind of \
                      object; at least one of them is needed. Times are in seconds and \
                      distances in micrometers. Display data is keyed by object kind and \
                      Cytosim class: `fiber1`, `solid2`, `single1`, `couple1`, ...",
        url: "https://gitlab.com/f.nedelec/cytosim",
        // Every file is optional on its own, but at least one must be given.
        input_files: &[
            InputFileSpec {
                key: "fibers",
                description: "Fiber points, from `report fiber:points` (fiber_points.txt)",
                extensions: &["txt"],
                required: false,
                multiple: false,
            },
            InputFileSpec {
                key: "solids",
                description: "Solids, from `report solid` (solids.txt)",
                extensions: &["txt"],
                required: false,
                multiple: false,
            },
            InputFileSpec {
                key: "singles",
                description: "Singles, from `report single:position` (singles.txt)",
                extensions: &["txt"],
                required: false,
                multiple: false,
            },
            InputFileSpec {
                key: "couples",
                description: "Couples, from `report couple:state` (couples.txt)",
                extensions: &["txt"],
                required: false,
                multiple: false,
            },
        ],
        options: &[
            OptionSpec {
                key: DRAW_FIBER_POINTS_KEY,
                description: "In addition to a line for each fiber, also draw spheres at \
                              every other point along it (true or false)",
                default: "false",
            },
            OptionSpec {
                key: "solids_position_indices",
                description: "The three columns of the solids file that hold X, Y and Z, \
                              counting from 0",
                default: "[2, 3, 4]",
            },
            OptionSpec {
                key: "singles_position_indices",
                description: "The three columns of the singles file that hold X, Y and Z, \
                              counting from 0",
                default: "[2, 3, 4]",
            },
            OptionSpec {
                key: "couples_position_indices",
                description: "The three columns of the couples file that hold X, Y and Z, \
                              counting from 0",
                default: "[2, 3, 4]",
            },
        ],
    };

    /// The generic input has one flat `display_data` map keyed by text, so
    /// its keys name the object kind and the Cytosim type ID together:
    /// `"fiber1"`, `"solid2"`, `"single1"`, `"couple1"` (the same as the
    /// default display names). `time_units` and `spatial_units` are ignored:
    /// like the Python `CytosimData`, this engine has fixed units.
    fn input_from_generic(mut generic: EngineInput) -> Result<CytosimData> {
        let mut input = CytosimData::new()
            .with_draw_fiber_points(generic.bool_option(DRAW_FIBER_POINTS_KEY, false)?);
        for object_type in OBJECT_TYPES {
            if let Some(file) = generic.take_optional_file(object_type) {
                let mut info = CytosimObjectInfo::new(file);
                // fibers have no position columns to choose
                if object_type != "fibers" {
                    info.position_indices = position_indices_option(&generic, object_type)?;
                }
                input.object_info.insert(object_type.to_string(), info);
            }
        }
        if input.object_info.is_empty() {
            return Err(SimulariumError::missing(OBJECT_TYPES.join(", ")));
        }
        for (key, display) in generic.display_data {
            let (object_type, type_id) = parse_display_key(&key)?;
            // `get_mut` gives a writable reference to the value in the map,
            // or `None` if that object type has no file.
            let Some(info) = input.object_info.get_mut(object_type) else {
                return Err(SimulariumError::data(format!(
                    "Cytosim display data '{key}' is for {object_type}, \
                     but there is no {object_type} file"
                )));
            };
            info.display_data.insert(type_id, display);
        }
        input.meta_data = generic.meta_data;
        input.plots = generic.plots;
        Ok(input)
    }

    fn read(input: CytosimData, progress: &mut ProgressReporter<'_>) -> Result<TrajectoryData> {
        if input.object_info.is_empty() {
            return Err(SimulariumError::input(
                "Error reading input cytosim data: no object files were provided",
            ));
        }
        // Take `object_info` apart into the files and everything else. The
        // lines below are slices that *borrow* the files' text, while the
        // display data is modified during parsing; with the two in separate
        // lists, Rust can see that these borrows never overlap.
        let mut files = Vec::new();
        let mut objects = Vec::new();
        for (object_type, info) in input.object_info {
            files.push(info.cytosim_file);
            objects.push(ObjectSettings {
                is_fiber: object_type.contains("fiber"),
                object_type,
                display_data: info.display_data,
                position_indices: info.position_indices,
            });
        }
        // load the data from the Cytosim output .txt files
        let mut data_lines: Vec<Vec<&str>> = Vec::new();
        for file in &files {
            let text = file.as_text().map_err(|error| {
                SimulariumError::input(format!("Error reading input cytosim file: {error}"))
            })?;
            data_lines.push(text.lines().collect());
        }

        // parse
        let dimensions = parse_dimensions(&objects, &data_lines)?;
        let mut agent_data = AgentData::from_dimensions(dimensions);
        agent_data.draw_fiber_points = input.draw_fiber_points;
        let mut reader = Reader {
            result: &mut agent_data,
            dimensions,
            used_unique_ids: HashSet::new(),
            overall_line: 0,
            total_lines: data_lines.iter().map(Vec::len).sum(),
            progress,
        };
        // `zip` walks the two lists in step: each object's settings with
        // that object's lines.
        for (object, lines) in objects.iter_mut().zip(&data_lines) {
            reader.parse_objects(object, lines)?;
        }
        if agent_data.n_timesteps == Some(0) {
            return Err(SimulariumError::input(
                "Error reading input cytosim data: the files have no frames",
            ));
        }

        // scale agent data
        let mut meta_data = input.meta_data;
        let scale_factor = scale_agent_data(&mut agent_data, meta_data.scale_factor);

        // display data (geometry and color), keyed by display name
        for object in objects {
            for (_, mut display) in object.display_data {
                // Fibers are drawn as fibers, whatever the user said.
                if object.is_fiber && display.display_type != DisplayType::None {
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
            spatial_units: UnitData::new("µm", 1.0 / scale_factor)?,
            plots: input.plots,
        })
    }
}

/// A [`CytosimObjectInfo`] minus its file, plus what the object type's name
/// implies.
struct ObjectSettings {
    /// The key in [`CytosimData::object_info`], e.g. "fibers".
    object_type: String,
    /// Fiber reports list points; all others list one object per line.
    is_fiber: bool,
    display_data: IndexMap<i64, DisplayData>,
    position_indices: [usize; 3],
}

/// Splits a key of the generic display data such as `"solid2"` into the
/// object type (`"solids"`) and the Cytosim type ID. Case does not matter.
fn parse_display_key(key: &str) -> Result<(&'static str, i64)> {
    let lower = key.trim().to_lowercase();
    for object_type in OBJECT_TYPES {
        // "fibers" -> "fiber": the default display name is the object type
        // without its last letter, followed by the type ID.
        let singular = &object_type[..object_type.len() - 1];
        if let Some(rest) = lower.strip_prefix(singular)
            && let Ok(type_id) = rest.trim().parse()
        {
            return Ok((object_type, type_id));
        }
    }
    Err(SimulariumError::data(format!(
        "Cytosim display data key '{key}' should be 'fiber', 'solid', 'single' or 'couple' \
         followed by the Cytosim type ID, e.g. 'fiber1'"
    )))
}

/// Reads the option `<object type>_position_indices`: a list of three
/// column numbers (absent = the default columns).
fn position_indices_option(generic: &EngineInput, object_type: &str) -> Result<[usize; 3]> {
    let key = format!("{object_type}_position_indices");
    let Some(value) = generic.options.get(&key).filter(|value| !value.is_null()) else {
        return Ok(CytosimObjectInfo::DEFAULT_POSITION_INDICES);
    };
    let wrong = || {
        SimulariumError::data(format!(
            "option '{key}' should be a list of three column numbers, e.g. [2, 3, 4]"
        ))
    };
    let items = value.as_array().ok_or_else(wrong)?;
    let mut indices = [0; 3];
    if items.len() != indices.len() {
        return Err(wrong());
    }
    for (index, item) in indices.iter_mut().zip(items) {
        // Accept 2 and 2.0 (a web form may send either), but not 2.5 or -1.
        let number = json_to_f64(item, &key).map_err(|_| wrong())?;
        if number < 0.0 || number.fract() != 0.0 || number > 1e6 {
            return Err(wrong());
        }
        *index = number as usize;
    }
    Ok(indices)
}

/// If the line doesn't have any data, it can be ignored.
fn ignore_line(line: &str) -> bool {
    line.is_empty() || line.starts_with("warning") || line.contains("report")
}

/// First pass over one file: the number of timesteps, the largest number of
/// agents in one timestep and of subpoints on one fiber
/// (Python: `_parse_object_dimensions`).
///
/// Like Python, this counts generously: in a report of singles or couples
/// the column header mentions "fiber" and is counted as an agent. That only
/// makes the tables a little larger than needed.
fn parse_object_dimensions(lines: &[&str], is_fiber: bool) -> DimensionData {
    let mut result = DimensionData::new(0, 0);
    let mut agents = 0;
    let mut subpoints = 0;
    for line in lines {
        if ignore_line(line) {
            continue;
        }
        if line.starts_with('%') {
            if line.contains("frame") {
                result.max_agents = result.max_agents.max(agents);
                agents = 0;
                result.total_steps += 1;
            } else if line.contains("fiber") {
                result.max_subpoints = result.max_subpoints.max(subpoints);
                subpoints = 0;
                agents += 1;
            }
            continue;
        }
        if is_fiber {
            subpoints += VALUES_PER_3D_POINT;
        } else {
            agents += 1;
        }
    }
    result.max_agents = result.max_agents.max(agents);
    result.max_subpoints = result.max_subpoints.max(subpoints);
    result
}

/// The dimensions of all files together: agents of every file share the
/// frames, so agents add up and the numbers of frames must agree
/// (Python: `_parse_dimensions`).
fn parse_dimensions(objects: &[ObjectSettings], data_lines: &[Vec<&str>]) -> Result<DimensionData> {
    let mut result = DimensionData::new(0, 0);
    for (object, lines) in objects.iter().zip(data_lines) {
        let object_dimensions = parse_object_dimensions(lines, object.is_fiber);
        result = result.add(&object_dimensions, Axis::Agents)?;
    }
    Ok(result)
}

/// One line of a file split into columns, with helpers to read a column as
/// a number. Missing columns and unparsable numbers become `InputData`
/// errors that name the file and line.
///
/// The lifetime `'a` says the columns are slices *of the file's text*: they
/// are not copied, so this struct may not outlive that text.
struct Columns<'a> {
    cols: Vec<&'a str>,
    object_type: &'a str,
    line_number: usize,
}

impl<'a> Columns<'a> {
    fn error(&self, issue: impl AsRef<str>) -> SimulariumError {
        SimulariumError::input(format!(
            "Error reading input cytosim data: {} line {}: {}",
            self.object_type,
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

    /// A column as a number. Cytosim writes an explicit plus sign and
    /// sometimes a trailing comma (`+0.3693,`); Python strips both
    /// characters from either end of the text before parsing, so this does too.
    fn float(&self, index: usize) -> Result<f64> {
        let text = self.text(index)?;
        text.trim_matches(['+', ','])
            .parse()
            .map_err(|_| self.error(format!("'{text}' is not a number")))
    }

    /// A column as a whole number, with the same stripping as [`Self::float`].
    fn int(&self, index: usize) -> Result<i64> {
        let text = self.text(index)?;
        self.parse_int(text.trim_matches(['+', ',']))
    }

    fn parse_int(&self, text: &str) -> Result<i64> {
        text.parse()
            .map_err(|_| self.error(format!("'{text}' is not a whole number")))
    }

    /// The time index, or an error for data that comes before any frame.
    fn frame(&self, time_index: Option<usize>) -> Result<usize> {
        time_index.ok_or_else(|| self.error("data before the first '% frame' line"))
    }
}

/// The state shared by all files while they are parsed one after the other.
///
/// Python passes these values in and out of every call; a struct with
/// methods keeps the signatures short. The `'a` lifetime is for the two
/// borrowed fields: the tables being filled and the progress reporter.
struct Reader<'a, 'b> {
    result: &'a mut AgentData,
    dimensions: DimensionData,
    /// Every unique ID handed out so far, over all files.
    used_unique_ids: HashSet<i64>,
    /// Lines read so far and in total, over all files, for progress.
    overall_line: usize,
    total_lines: usize,
    progress: &'a mut ProgressReporter<'b>,
}

impl Reader<'_, '_> {
    /// Adds one agent to frame `t` from an object's line: viz type, unique
    /// ID, type name and radius (Python: `_parse_object`). Returns the
    /// index of the new agent; the caller fills in the position or the
    /// fiber points and then counts the agent in `n_agents`.
    ///
    /// It takes the object's display data rather than the whole
    /// `ObjectSettings` because `columns` already borrows the object's name
    /// (for error messages): Rust allows a writable borrow of one field next
    /// to a read-only borrow of another, but not of the whole struct.
    fn parse_object(
        &mut self,
        display_data: &mut IndexMap<i64, DisplayData>,
        is_fiber: bool,
        columns: &Columns<'_>,
        t: usize,
        uids: &mut HashMap<i64, i64>,
    ) -> Result<usize> {
        let a = self.result.n_agents[t];
        if a >= self.dimensions.max_agents {
            return Err(columns.error("more objects than expected in this frame"));
        }
        // viz type and raw IDs
        let (raw_uid, raw_tid) = if is_fiber {
            self.result.viz_types[(t, a)] = viz_type::FIBER;
            // `f<type ID>:<fiber ID>`, e.g. `f1:0002` or `f0:2:212`
            let mut fiber_info = columns.text(2)?.split(':');
            let type_text = fiber_info.next().unwrap_or("");
            let uid_text = fiber_info
                .next()
                .ok_or_else(|| columns.error("expected 'f<type>:<id>' after 'fiber'"))?;
            // drop the leading letter "f" (`chars()` walks the characters,
            // `as_str()` is what is left of the text after the first one)
            let mut type_chars = type_text.chars();
            type_chars.next();
            (
                columns.parse_int(uid_text)?,
                columns.parse_int(type_chars.as_str())?,
            )
        } else {
            self.result.viz_types[(t, a)] = viz_type::DEFAULT;
            (columns.int(1)?, columns.int(0)?)
        };
        // unique instance ID: the object's own ID in its file if that number
        // is still free, else the next free number. `uids` remembers the
        // choice so the object keeps its ID in later frames.
        let uid = match uids.get(&raw_uid) {
            Some(uid) => *uid,
            None => {
                let mut uid = raw_uid;
                while self.used_unique_ids.contains(&uid) {
                    uid += 1;
                }
                uids.insert(raw_uid, uid);
                self.used_unique_ids.insert(uid);
                uid
            }
        };
        self.result.unique_ids[(t, a)] = uid;
        // type name and radius, adding default display data for a new type
        let display = display_data.entry(raw_tid).or_insert_with(|| {
            // Python: `object_type[:-1] + str(raw_tid)`, "fibers" -> "fiber1"
            let mut singular = columns.object_type.chars();
            singular.next_back();
            let display_type = if is_fiber {
                DisplayType::Fiber
            } else {
                DisplayType::Sphere
            };
            DisplayData::new(format!("{}{raw_tid}", singular.as_str()), display_type)
        });
        self.result.types[t].push(display.name.clone());
        self.result.radii[(t, a)] = display.radius.unwrap_or(1.0);
        Ok(a)
    }

    /// Reads one file of objects into the shared tables
    /// (Python: `_parse_objects`).
    fn parse_objects(&mut self, object: &mut ObjectSettings, lines: &[&str]) -> Result<()> {
        // `None` until the first "% frame" line; Python starts at -1.
        let mut time_index: Option<usize> = None;
        // Cytosim ID -> unique ID, for the objects of this file
        let mut uids: HashMap<i64, i64> = HashMap::new();
        // Indexing `self.result` by frame cannot go out of range: the first
        // pass counted the frames with the same tests. Agents and subpoints
        // are checked before each write.
        for (line_index, line) in lines.iter().enumerate() {
            self.overall_line += 1;
            self.progress
                .report(self.overall_line as f64 / self.total_lines as f64);
            if ignore_line(line) {
                continue;
            }
            let columns = Columns {
                cols: line.split_whitespace().collect(),
                object_type: &object.object_type,
                line_number: line_index + 1,
            };
            if line.starts_with('%') {
                if line.contains("frame") {
                    // start of frame
                    time_index = Some(time_index.map_or(0, |t| t + 1));
                } else if line.contains("time") {
                    // time metadata
                    let t = columns.frame(time_index)?;
                    self.result.times[t] = columns.float(2)?;
                } else if columns.text(1)?.contains("fiber") {
                    // start of fiber object
                    let t = columns.frame(time_index)?;
                    self.parse_object(&mut object.display_data, true, &columns, t, &mut uids)?;
                    self.result.n_agents[t] += 1;
                }
                continue;
            }
            let t = columns.frame(time_index)?;
            if object.is_fiber {
                // each fiber point: `<fiber id> x y z ...`
                let Some(a) = self.result.n_agents[t].checked_sub(1) else {
                    return Err(columns.error("fiber point before the first '% fiber' line"));
                };
                let point = [columns.float(1)?, columns.float(2)?, columns.float(3)?];
                let start = self.result.n_subpoints[(t, a)];
                let end = start + VALUES_PER_3D_POINT;
                if end > self.dimensions.max_subpoints {
                    return Err(columns.error("more points than expected on this fiber"));
                }
                self.result.subpoints[(t, a)][start..end].copy_from_slice(&point);
                self.result.n_subpoints[(t, a)] = end;
            } else {
                // each non-fiber object: `<type ID> <id> ... x y z ...`
                let [x, y, z] = object.position_indices;
                let position = [columns.float(x)?, columns.float(y)?, columns.float(z)?];
                let a =
                    self.parse_object(&mut object.display_data, false, &columns, t, &mut uids)?;
                self.result.positions[(t, a)].copy_from_slice(&position);
                self.result.n_agents[t] += 1;
            }
        }
        // Give each fiber a position: the middle of its points.
        center_fiber_positions(self.result);
        self.result.n_timesteps = Some(time_index.map_or(0, |t| t + 1));
        Ok(())
    }
}
