//! Python: `physicell/physicell_converter.py`

use super::PhysicellData;
use super::mcds::{Cell, read_snapshot};
use crate::constants::{DEFAULT_COLORS, VALUES_PER_3D_POINT};
use crate::converter::{
    Converter, EngineInfo, EngineInput, InputFileSpec, OptionSpec, ProgressReporter,
};
use crate::data::{
    AgentData, DimensionData, DisplayData, DisplayType, InputFileData, TrajectoryData, UnitData,
};
use crate::error::{Result, SimulariumError};
use crate::grid::Grid3;
use crate::spatial::calculate_scale_factor;
use indexmap::IndexMap;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// Reads simulation trajectories from a PhysiCell output directory.
///
/// Every cell becomes a sphere agent whose type is named after the cell's
/// type and cycle phase (`cell1#phase4`) and whose radius follows from its
/// volume. With [`PhysicellData::max_owner_cells`] set, cells of a high
/// enough type ID are "subcells" instead: all cells of one such type form a
/// single sphere-group agent.
///
/// See the [module documentation](super) for the files that are needed.
pub struct PhysicellConverter;

/// Key (or key prefix) of the output files in [`EngineInput::files`].
const FILES_KEY: &str = "output_files";
// Keys of the options in [`EngineInput::options`].
const TIMESTEP_KEY: &str = "timestep";
const NTH_TIMESTEP_KEY: &str = "nth_timestep_to_read";
const PHASE_NAMES_KEY: &str = "phase_names";
const MAX_OWNER_CELLS_KEY: &str = "max_owner_cells";
const OWNER_CELL_NAME_KEY: &str = "owner_cell_display_name";

impl Converter for PhysicellConverter {
    type Input = PhysicellData;

    const INFO: EngineInfo = EngineInfo {
        id: "physicell",
        name: "PhysiCell",
        description: "Physics-based multicellular simulator. \
                      Reads the MultiCellDS XML and MATLAB files of its output directory.",
        url: "http://physicell.org",
        input_files: &[InputFileSpec {
            key: FILES_KEY,
            description: "MULTIPLE FILES: the contents of the PhysiCell output directory. \
                          Needed are every `output<number>.xml` and the \
                          `output<number>_cells_physicell.mat` next to it; other files are \
                          ignored. Pass each file under the key `output_files/<file name>` \
                          (or under any key, with the file name in the file's `file_path`)",
            extensions: &["xml", "mat"],
            required: true,
        }],
        options: &[
            OptionSpec {
                key: TIMESTEP_KEY,
                description: "REQUIRED number: the amount of time that passes between two \
                              saved outputs, in the time units given",
                default: "null",
            },
            OptionSpec {
                key: NTH_TIMESTEP_KEY,
                description: "Whole number, 1 or more: visualize every Nth output only \
                              (10 = outputs 0, 10, 20, ...)",
                default: "1",
            },
            OptionSpec {
                key: PHASE_NAMES_KEY,
                description: "Object: display names for cell cycle phases, as \
                              {\"<cell type ID>\": {\"<phase ID>\": \"<name>\"}}. \
                              Phases without a name are shown as `phase<phase ID>`",
                default: "{}",
            },
            OptionSpec {
                key: MAX_OWNER_CELLS_KEY,
                description: "Whole number: the MAX_OWNER_CELLS constant of PhysiCell's \
                              OwnerCell module. Cells with a type ID of at least this are \
                              drawn as groups of subcell spheres, one group per type ID. \
                              -1 = every cell is an individual sphere",
                default: "-1",
            },
            OptionSpec {
                key: OWNER_CELL_NAME_KEY,
                description: "Text: display name for the cells that are drawn as groups \
                              of spheres",
                default: "\"cell\"",
            },
        ],
    };

    /// Besides the options above, the generic input's `display_data` is used
    /// with the **cell type ID as key** (`"0"`, `"1"`, ...). Its
    /// `spatial_units` are ignored: PhysiCell's XML states the units.
    fn input_from_generic(generic: EngineInput) -> Result<PhysicellData> {
        if generic.files.is_empty() {
            return Err(SimulariumError::missing(FILES_KEY));
        }
        let timestep = match generic.options.get(TIMESTEP_KEY) {
            None | Some(Value::Null) => return Err(SimulariumError::missing(TIMESTEP_KEY)),
            Some(_) => generic.number_option(TIMESTEP_KEY, 0.0)?,
        };
        let nth_timestep = integer_option(&generic, NTH_TIMESTEP_KEY, 1)?;
        let max_owner_cells = integer_option(&generic, MAX_OWNER_CELLS_KEY, -1)?;
        let owner_cell_display_name = match generic.options.get(OWNER_CELL_NAME_KEY) {
            None | Some(Value::Null) => "cell".to_string(),
            Some(Value::String(name)) => name.clone(),
            Some(other) => {
                return Err(SimulariumError::data(format!(
                    "option '{OWNER_CELL_NAME_KEY}' should be text, found {other}"
                )));
            }
        };
        let phase_names = parse_phase_names(generic.options.get(PHASE_NAMES_KEY))?;

        let mut display_data = IndexMap::new();
        for (key, display) in generic.display_data {
            display_data.insert(
                parse_id(&key, "display_data key (a cell type ID)")?,
                display,
            );
        }
        // A file's name is its `file_path` if it has one, otherwise the key
        // it was passed under. `into_iter()` on the map moves each file out,
        // so the (possibly large) contents are not copied.
        let output_files = generic
            .files
            .into_iter()
            .map(|(key, file)| {
                if file.file_path.is_empty() {
                    file.with_path(key)
                } else {
                    file
                }
            })
            .collect();

        let mut input = PhysicellData::new(timestep, output_files)
            .with_meta_data(generic.meta_data)
            .with_display_data(display_data)
            .with_owner_cell_display_name(owner_cell_display_name)
            .with_plots(generic.plots);
        // `try_from` fails for a negative number, which then becomes 0 and is
        // reported as an error when reading.
        input.nth_timestep_to_read = usize::try_from(nth_timestep).unwrap_or(0);
        input.phase_names = phase_names;
        // Python's "-1 means none" becomes `None`
        input.max_owner_cells = (max_owner_cells >= 0).then_some(max_owner_cells);
        if let Some(units) = generic.time_units {
            input.time_units = units;
        }
        Ok(input)
    }

    fn read(
        mut input: PhysicellData,
        progress: &mut ProgressReporter<'_>,
    ) -> Result<TrajectoryData> {
        let (mut agent_data, spatial_units, type_names, scale_factor) =
            get_trajectory_data(&mut input, progress)?;

        // Display data (geometry and color) from the user, and the sphere
        // groups' display data that `get_trajectory_data` added to it.
        for (cell_id, display) in &input.display_data {
            let Some(phases) = type_names.get(cell_id) else {
                return Err(SimulariumError::data(format!(
                    "cell type ID {cell_id} provided in display_data \
                     does not exist in PhysiCell data"
                )));
            };
            if phases.is_empty() {
                // an owner cell: no phases, the name is final
                agent_data
                    .display_data
                    .insert(display.name.clone(), display.clone());
                continue;
            }
            // Upstream quirk, kept: the phase names pile up in ONE name
            // ("name#phase1", then "name#phase1#phase2"), and because Python
            // stores the same object under each of those keys, every entry
            // ends up carrying the last, longest name. With a single phase
            // (the usual case) this is simply "name#phase".
            let mut type_name = display.name.clone();
            let mut keys = Vec::new();
            for phase_id in phases.keys() {
                type_name += &phase_suffix(&input.phase_names, *cell_id, *phase_id);
                keys.push(type_name.clone());
            }
            for key in keys {
                let mut renamed = display.clone();
                renamed.name = type_name.clone();
                agent_data.display_data.insert(key, renamed);
            }
        }
        input.meta_data.scale_factor = Some(scale_factor);
        input.meta_data.set_box_size(None, scale_factor);
        Ok(TrajectoryData {
            meta_data: input.meta_data,
            agent_data,
            time_units: input.time_units,
            spatial_units,
            plots: input.plots,
        })
    }
}

// ─── GENERIC INPUT ──────────────────────────────────────────────────────────

/// Parses an ID that arrives as text, because JSON object keys are strings.
fn parse_id(text: &str, what: &str) -> Result<i64> {
    text.trim()
        .parse()
        .map_err(|_| SimulariumError::data(format!("'{text}' is not a whole number, for {what}")))
}

/// A whole-number option, or `default` if it was not given.
fn integer_option(generic: &EngineInput, key: &str, default: i64) -> Result<i64> {
    let number = generic.number_option(key, default as f64)?;
    // `fract()` is the part after the decimal point
    if number.fract() != 0.0 || number.abs() > i64::MAX as f64 {
        return Err(SimulariumError::data(format!(
            "option '{key}' should be a whole number, found {number}"
        )));
    }
    Ok(number as i64)
}

/// Parses the `phase_names` option:
/// `{"<cell type ID>": {"<phase ID>": "<name>"}}`.
fn parse_phase_names(option: Option<&Value>) -> Result<IndexMap<i64, IndexMap<i64, String>>> {
    let mut result = IndexMap::new();
    let by_type = match option {
        None | Some(Value::Null) => return Ok(result),
        Some(Value::Object(by_type)) => by_type,
        Some(other) => return Err(bad_phase_names(other)),
    };
    for (type_key, phases) in by_type {
        let Value::Object(phases) = phases else {
            return Err(bad_phase_names(phases));
        };
        let mut names = IndexMap::new();
        for (phase_key, name) in phases {
            let Value::String(name) = name else {
                return Err(bad_phase_names(name));
            };
            names.insert(parse_id(phase_key, "a phase ID")?, name.clone());
        }
        result.insert(parse_id(type_key, "a cell type ID")?, names);
    }
    Ok(result)
}

fn bad_phase_names(found: &Value) -> SimulariumError {
    SimulariumError::data(format!(
        "option '{PHASE_NAMES_KEY}' should look like \
         {{\"<cell type ID>\": {{\"<phase ID>\": \"<name>\"}}}}, found {found}"
    ))
}

// ─── LOADING THE FILES ──────────────────────────────────────────────────────

/// Python wraps whatever goes wrong while loading in one `InputDataError`.
fn load_error(detail: impl std::fmt::Display) -> SimulariumError {
    SimulariumError::input(format!(
        "Error reading from Physicell output directory: {detail}"
    ))
}

/// The file name without any directories in front (either kind of slash).
fn file_name(file: &InputFileData) -> &str {
    let path = file.file_path.as_str();
    // `rsplit` walks the pieces from the right; the first one is the name.
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Is this one of the per-timestep XML files? (Python: `glob("*output*.xml")`,
/// which leaves out `initial.xml`.)
fn is_output_xml(name: &str) -> bool {
    name.strip_suffix(".xml")
        .is_some_and(|stem| stem.contains("output"))
}

/// The number in `output00000012.xml`: what stands between the first
/// "output" and the next dot.
fn output_index(name: &str) -> Option<i64> {
    let after = &name[name.find("output")? + "output".len()..];
    after.split('.').next()?.trim().parse().ok()
}

/// Reads the cells of every Nth output, in order of output number, plus the
/// name of the spatial units (Python: `_load_data`).
fn load_data(
    input: &PhysicellData,
    progress: &mut ProgressReporter<'_>,
) -> Result<(Vec<Vec<Cell>>, String)> {
    if input.nth_timestep_to_read == 0 {
        return Err(load_error("nth_timestep_to_read must be 1 or more"));
    }
    let nth = input.nth_timestep_to_read as i64;
    // name -> contents, for the files the XML refers to
    let files_by_name: HashMap<&str, &[u8]> = input
        .output_files
        .iter()
        .map(|file| (file_name(file), file.as_bytes()))
        .collect();
    // A `BTreeMap` keeps its keys sorted, which gives Python's
    // `sorted(file_mapping.items())` for free.
    let mut xml_files: BTreeMap<i64, &InputFileData> = BTreeMap::new();
    for file in &input.output_files {
        let name = file_name(file);
        if !is_output_xml(name) {
            continue;
        }
        let index = output_index(name)
            .ok_or_else(|| load_error(format!("no output number in the file name '{name}'")))?;
        // `rem_euclid` is Python's `%`: never negative for a positive divisor
        if index.rem_euclid(nth) == 0 {
            xml_files.insert(index, file);
        }
    }

    let mut snapshots = Vec::with_capacity(xml_files.len());
    let mut spatial_units = None;
    for (count, file) in xml_files.values().enumerate() {
        let name = file_name(file);
        let xml = file.as_text().map_err(load_error)?;
        let snapshot = read_snapshot(xml, |wanted| files_by_name.get(wanted).copied())
            .map_err(|error| load_error(format!("{name}: {error}")))?;
        if count == 0 {
            spatial_units = snapshot.spatial_units;
        }
        snapshots.push(snapshot.cells);
        // loading is the first half of the work
        progress.report(0.5 * (count + 1) as f64 / xml_files.len() as f64);
    }
    if snapshots.is_empty() {
        return Err(load_error(
            "no output XML files (output00000000.xml, ...) were provided",
        ));
    }
    let spatial_units = spatial_units
        .ok_or_else(|| load_error("the <mesh> element of the first output has no units"))?;
    Ok((snapshots, spatial_units))
}

// ─── BUILDING THE TRAJECTORY ────────────────────────────────────────────────

/// Cell type ID -> phase ID -> agent type name, for every combination seen,
/// in order of first appearance. Owner cells (sphere groups) get an entry
/// with no phases. (Python: `type_ids` and `type_mapping` together.)
type TypeNames = IndexMap<i64, IndexMap<i64, String>>;

/// A cell type or phase as an integer (Python: `int(value)`, which cuts off
/// the decimals and fails for NaN and infinity).
fn to_id(value: f64, what: &str) -> Result<i64> {
    if !value.is_finite() || value.abs() >= i64::MAX as f64 {
        return Err(SimulariumError::input(format!(
            "PhysiCell data has a cell with {what} {value}, which is not a whole number"
        )));
    }
    Ok(value.trunc() as i64)
}

fn default_cell_name(cell_type: i64) -> String {
    format!("cell{cell_type}")
}

/// `"#<name>"` for a phase the user named, `"#phase<ID>"` otherwise.
fn phase_suffix(
    phase_names: &IndexMap<i64, IndexMap<i64, String>>,
    cell_type: i64,
    phase: i64,
) -> String {
    // `and_then` chains two lookups that can each miss
    match phase_names
        .get(&cell_type)
        .and_then(|names| names.get(&phase))
    {
        Some(name) => format!("#{name}"),
        None => format!("#phase{phase}"),
    }
}

/// The agent type name for a cell type and phase, remembering new
/// combinations in `type_names` (Python: `_get_agent_type`).
fn agent_type_name(
    cell_type: i64,
    phase: i64,
    input: &PhysicellData,
    type_names: &mut TypeNames,
) -> String {
    type_names
        .entry(cell_type)
        .or_default()
        .entry(phase)
        // the closure only runs for a combination not seen before
        .or_insert_with(|| {
            let cell_name = match input.display_data.get(&cell_type) {
                Some(display) => display.name.clone(),
                None => default_cell_name(cell_type),
            };
            cell_name + &phase_suffix(&input.phase_names, cell_type, phase)
        })
        .clone()
}

/// The radius of a sphere with the given volume.
fn radius_for_volume(total_volume: f64) -> f64 {
    (3.0 / 4.0 * total_volume / std::f64::consts::PI).cbrt()
}

/// Should this cell be drawn as part of a sphere group?
fn cell_is_subcell(cell_type: i64, input: &PhysicellData) -> bool {
    // `matches!` with a guard: "is it `Some(max)` and does the condition hold?"
    matches!(input.max_owner_cells, Some(max) if max >= 0 && cell_type >= max)
}

/// The number shown for an owner cell: its type ID brought into the range
/// 1 to `max_owners` by subtracting `max_owners` as often as needed
/// (Python: `_display_owner_number`, a loop that never ends for 0).
fn display_owner_number(owner_id: i64, max_owners: i64) -> i64 {
    if max_owners > 0 && owner_id > max_owners {
        (owner_id - 1) % max_owners + 1
    } else {
        owner_id
    }
}

/// Builds the agent tables (Python: `_get_trajectory_data`). Returns them
/// with the spatial units, the type names that were handed out and the scale
/// factor that was applied.
///
/// `input` is `&mut` because, like Python, this adds the display data of the
/// sphere groups to `input.display_data`, keyed by their cell type ID.
fn get_trajectory_data(
    input: &mut PhysicellData,
    progress: &mut ProgressReporter<'_>,
) -> Result<(AgentData, UnitData, TypeNames, f64)> {
    let (discrete_cells, units) = load_data(input, progress)?;
    let total_steps = discrete_cells.len();
    let max_agents = discrete_cells.iter().map(Vec::len).max().unwrap_or(0);
    if total_steps < 1 || max_agents < 1 {
        return Err(SimulariumError::missing(
            "no timesteps or no agents found in PhysiCell data, \
             are these the files of an output directory?",
        ));
    }
    let mut result = AgentData::from_dimensions(DimensionData::new(total_steps, max_agents));
    let time_between_frames = input.nth_timestep_to_read as f64 * input.timestep;
    for (time_index, time) in result.times.iter_mut().enumerate() {
        *time = time_between_frames * time_index as f64;
    }

    let mut type_names = TypeNames::new();
    let values_per_subcell = DisplayType::SphereGroup.subpoint_values_per_item();
    let mut max_subpoints = 0;
    // per timestep: how many individual agents, and for each owner cell the
    // indices of its subcells
    let mut n_def_agents = vec![0usize; total_steps];
    let mut subcells: Vec<IndexMap<i64, Vec<usize>>> = vec![IndexMap::new(); total_steps];

    // First pass: the cells that are drawn as individual spheres.
    for (t, cells) in discrete_cells.iter().enumerate() {
        for (cell_index, cell) in cells.iter().enumerate() {
            let cell_type = to_id(cell.cell_type, "cell type")?;
            if cell_is_subcell(cell_type, input) {
                subcells[t].entry(cell_type).or_default().push(cell_index);
                continue;
            }
            let a = n_def_agents[t];
            result.unique_ids[(t, a)] = cell_index as i64;
            let phase = to_id(cell.current_phase, "phase")?;
            let type_name = agent_type_name(cell_type, phase, input, &mut type_names);
            if !result.display_data.contains_key(&type_name) {
                result.display_data.insert(
                    type_name.clone(),
                    DisplayData::new(type_name.clone(), DisplayType::Sphere),
                );
            }
            result.types[t].push(type_name);
            result.positions[(t, a)].copy_from_slice(&cell.position);
            // the user-provided radius for this cell type, or from the volume
            result.radii[(t, a)] = input
                .display_data
                .get(&cell_type)
                .and_then(|display| display.radius)
                .unwrap_or_else(|| radius_for_volume(cell.total_volume));
            n_def_agents[t] += 1;
        }
        for subcell_indices in subcells[t].values() {
            max_subpoints = max_subpoints.max(subcell_indices.len() * values_per_subcell);
        }
        // building is the second half of the work, in two passes
        progress.report(0.5 + 0.25 * (t + 1) as f64 / total_steps as f64);
    }

    // Second pass: one sphere group agent per owner cell, after the
    // individual agents of the same timestep.
    result.subpoints = Grid3::filled(total_steps, max_agents, max_subpoints, 0.0);
    let mut owner_cell_color_indices: HashMap<i64, usize> = HashMap::new();
    let mut next_color_index = 0;
    for (t, cells) in discrete_cells.iter().enumerate() {
        let mut a = n_def_agents[t];
        for (owner_id, subcell_indices) in &subcells[t] {
            // each owner keeps one color; the colors are reused in a cycle
            let color_index = *owner_cell_color_indices
                .entry(*owner_id)
                .or_insert_with(|| {
                    let index = next_color_index;
                    next_color_index = (next_color_index + 1) % DEFAULT_COLORS.len();
                    index
                });
            result.unique_ids[(t, a)] = *owner_id;
            let owner_number = display_owner_number(*owner_id, input.max_owner_cells.unwrap_or(0));
            let type_name = format!("{}#{owner_number}", input.owner_cell_display_name);
            result.types[t].push(type_name.clone());
            type_names.insert(*owner_id, IndexMap::new());
            let mut display = DisplayData::new(type_name, DisplayType::SphereGroup);
            display.color = DEFAULT_COLORS[color_index].to_string();
            input.display_data.insert(*owner_id, display);
            result.n_subpoints[(t, a)] = values_per_subcell * subcell_indices.len();

            // The agent sits at the mean position of its subcells. Summing
            // in file order and dividing once is what numpy's mean does
            // here, so the result is the same to the last bit.
            let mut center = [0.0; VALUES_PER_3D_POINT];
            for cell_index in subcell_indices {
                for (sum, value) in center.iter_mut().zip(cells[*cell_index].position) {
                    *sum += value;
                }
            }
            for sum in &mut center {
                *sum /= subcell_indices.len() as f64;
            }
            result.positions[(t, a)].copy_from_slice(&center);

            // subpoints: x, y, z relative to the center, then the radius
            let subpoints = &mut result.subpoints[(t, a)];
            for (subcell, cell_index) in subcell_indices.iter().enumerate() {
                let cell = &cells[*cell_index];
                let start = values_per_subcell * subcell;
                for axis in 0..VALUES_PER_3D_POINT {
                    subpoints[start + axis] = cell.position[axis] - center[axis];
                }
                subpoints[start + VALUES_PER_3D_POINT] = radius_for_volume(cell.total_volume);
            }
            a += 1;
        }
        result.n_agents[t] = a;
        progress.report(0.75 + 0.25 * (t + 1) as f64 / total_steps as f64);
    }

    // If no scale factor was provided, calculate one.
    let scale_factor = input
        .meta_data
        .scale_factor
        .unwrap_or_else(|| calculate_scale_factor(&result));
    // Not `spatial::scale_agent_data`: sphere group agents keep radius 1.
    // Their radius means nothing to the viewer (the subcells' radii are in
    // the subpoints), so upstream leaves it unscaled.
    for (t, n_def) in n_def_agents.iter().enumerate() {
        for a in 0..*n_def {
            result.radii[(t, a)] *= scale_factor;
        }
    }
    for value in result.positions.as_mut_slice() {
        *value *= scale_factor;
    }
    for value in result.subpoints.as_mut_slice() {
        *value *= scale_factor;
    }
    // One spatial unit now stands for 1/scale_factor of the original unit.
    let spatial_units = UnitData::new(&units, 1.0 / scale_factor)?;
    result.n_timesteps = Some(total_steps);
    Ok((result, spatial_units, type_names, scale_factor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_output_xml_files() {
        assert!(is_output_xml("output00000012.xml"));
        assert!(is_output_xml("my_output_3.xml"));
        assert!(!is_output_xml("initial.xml"));
        assert!(!is_output_xml("output00000012_cells_physicell.mat"));
        assert_eq!(output_index("output00000012.xml"), Some(12));
        assert_eq!(output_index("final_output7.old.xml"), Some(7));
        assert_eq!(output_index("output.xml"), None);
        assert_eq!(output_index("output_3.xml"), None);

        let file = InputFileData::new("x")
            .unwrap()
            .with_path("some/dir\\output1.xml");
        assert_eq!(file_name(&file), "output1.xml");
    }

    #[test]
    fn owner_numbers_wrap_like_python() {
        // Python: while result - max > 0: result -= max
        assert_eq!(display_owner_number(10008, 10000), 8);
        assert_eq!(display_owner_number(10000, 10000), 10000);
        assert_eq!(display_owner_number(20000, 10000), 10000);
        assert_eq!(display_owner_number(30025, 10000), 25);
        assert_eq!(display_owner_number(7, 0), 7);
    }

    #[test]
    fn ids_are_truncated_like_python_int() {
        assert_eq!(to_id(4.9, "phase").unwrap(), 4);
        assert_eq!(to_id(-1.5, "phase").unwrap(), -1);
        assert!(to_id(f64::NAN, "phase").is_err());
        assert!(to_id(f64::INFINITY, "phase").is_err());
    }

    #[test]
    fn radius_from_volume() {
        // the default PhysiCell cell: volume 2494 cubic microns
        assert!((radius_for_volume(2494.0) - 8.412710547954229).abs() < 1e-12);
    }
}
