//! Python: `md/md_converter.py`

use super::bonds::{BondGuessing, guess_bonds};
use super::elements::{guess_atom_element, jmol_color, vdw_radius};
use super::formats::{MdFormat, Structure};
use super::md_data::MdData;
use crate::constants::{VALUES_PER_3D_POINT, viz_type};
use crate::converter::{
    Converter, EngineInfo, EngineInput, InputFileSpec, OptionSpec, ProgressReporter,
    get_display_data_for_agent,
};
use crate::data::{
    AgentData, DimensionData, DisplayData, DisplayType, InputFileData, TrajectoryData,
};
use crate::error::{Result, SimulariumError};
use crate::spatial::{center_fiber_positions, scale_agent_data};
use crate::util::json_to_f64;
use indexmap::IndexMap;
use serde_json::Value;

/// Reads molecular dynamics trajectories: every atom becomes a sphere named
/// `<element>#<atom name>`, sized and coloured by its element.
///
/// A struct with no fields: it only exists as the type that the
/// [`Converter`] implementation hangs on.
pub struct MdConverter;

// Keys of the files and options in `EngineInput`.
const FILE_KEY: &str = "md_file";
const TRAJECTORY_FILE_KEY: &str = "trajectory_file";
const FILE_FORMAT_KEY: &str = "file_format";
const TRAJECTORY_FORMAT_KEY: &str = "trajectory_format";
const NTH_TIMESTEP_KEY: &str = "nth_timestep_to_read";
const DRAW_BONDS_KEY: &str = "draw_bonds";
const GUESS_BONDS_KEY: &str = "guess_bonds";
const VDWRADII_KEY: &str = "vdwradii";
const FUDGE_FACTOR_KEY: &str = "fudge_factor";
const LOWER_BOUND_KEY: &str = "lower_bound";

/// The raw type name the Python converter gives bond agents.
const BOND_TYPE_NAME: &str = "bond";
/// A bond is a fiber with two points: 6 subpoint values.
const BOND_SUBPOINTS: usize = 2 * VALUES_PER_3D_POINT;

impl Converter for MdConverter {
    type Input = MdData;

    const INFO: EngineInfo = EngineInfo {
        id: "md",
        name: "Molecular dynamics",
        description: "Molecular dynamics trajectories of atoms. Reads the text formats XYZ and \
                      PDB (the Python package reads more formats through MDAnalysis).",
        url: "https://www.mdanalysis.org",
        input_files: &[
            InputFileSpec {
                key: FILE_KEY,
                description: "MD file with the atoms and their positions over time: \
                              an XYZ trajectory or a PDB file (one frame per MODEL)",
                extensions: &["xyz", "pdb", "ent"],
                required: true,
                multiple: false,
            },
            InputFileSpec {
                key: TRAJECTORY_FILE_KEY,
                description: "Optional second XYZ or PDB file to read the positions from \
                              instead, for the same atoms in the same order",
                extensions: &["xyz", "pdb", "ent"],
                required: false,
                multiple: false,
            },
        ],
        options: &[
            OptionSpec {
                key: NTH_TIMESTEP_KEY,
                description: "Visualize every Nth timestep (a whole number, 1 or more)",
                default: "1",
            },
            OptionSpec {
                key: DRAW_BONDS_KEY,
                description: "Draw bonds between atoms: those listed in the file \
                              (PDB CONECT records) and the guessed ones",
                default: "false",
            },
            OptionSpec {
                key: GUESS_BONDS_KEY,
                description: "Guess bonds from the distances between atoms in the first frame",
                default: "false",
            },
            OptionSpec {
                key: VDWRADII_KEY,
                description: "For guessing bonds: van der Waals radii by atom type, \
                              e.g. {\"T\": 2.0}, added to the built-in table of elements",
                default: "{}",
            },
            OptionSpec {
                key: FUDGE_FACTOR_KEY,
                description: "For guessing bonds: atoms are bonded if closer than \
                              this fraction of the sum of their van der Waals radii",
                default: "0.55",
            },
            OptionSpec {
                key: LOWER_BOUND_KEY,
                description: "For guessing bonds: the minimum length of a bond",
                default: "0.1",
            },
            OptionSpec {
                key: FILE_FORMAT_KEY,
                description: "Format of the MD file: \"auto\" (from the file name \
                              or contents), \"xyz\" or \"pdb\"",
                default: "\"auto\"",
            },
            OptionSpec {
                key: TRAJECTORY_FORMAT_KEY,
                description: "Format of the second file: \"auto\", \"xyz\" or \"pdb\"",
                default: "\"auto\"",
            },
        ],
    };

    fn input_from_generic(mut generic: EngineInput) -> Result<MdData> {
        let nth_timestep = generic.number_option(NTH_TIMESTEP_KEY, 1.0)?;
        // `fract()` is the part after the decimal point: 2.5 -> 0.5
        if nth_timestep < 1.0 || nth_timestep.fract() != 0.0 || !nth_timestep.is_finite() {
            return Err(SimulariumError::data(format!(
                "option '{NTH_TIMESTEP_KEY}' should be a whole number, 1 or more, \
                 found {nth_timestep}"
            )));
        }
        let guess_bonds = if generic.bool_option(GUESS_BONDS_KEY, false)? {
            let defaults = BondGuessing::default();
            Some(BondGuessing {
                vdwradii: vdwradii_option(&generic)?,
                fudge_factor: generic.number_option(FUDGE_FACTOR_KEY, defaults.fudge_factor)?,
                lower_bound: generic.number_option(LOWER_BOUND_KEY, defaults.lower_bound)?,
            })
        } else {
            None
        };
        let mut input = MdData::new(generic.take_file(FILE_KEY)?)
            .with_nth_timestep_to_read(nth_timestep as usize)
            .with_draw_bonds(generic.bool_option(DRAW_BONDS_KEY, false)?);
        input.trajectory_file = generic.take_optional_file(TRAJECTORY_FILE_KEY);
        input.file_format = format_option(&generic, FILE_FORMAT_KEY)?;
        input.trajectory_format = format_option(&generic, TRAJECTORY_FORMAT_KEY)?;
        input.guess_bonds = guess_bonds;
        input.meta_data = generic.meta_data;
        input.display_data = generic.display_data;
        input.plots = generic.plots;
        if let Some(units) = generic.time_units {
            input.time_units = units;
        }
        if let Some(units) = generic.spatial_units {
            input.spatial_units = units;
        }
        Ok(input)
    }

    fn read(mut input: MdData, progress: &mut ProgressReporter<'_>) -> Result<TrajectoryData> {
        let structure = read_structure(&input)?;
        let mut agent_data = read_universe(&structure, &input, progress)?;
        let scale_factor = scale_agent_data(&mut agent_data, input.meta_data.scale_factor);
        // A bond's position becomes the midpoint of its two ends.
        center_fiber_positions(&mut agent_data);
        // The positions were multiplied by the scale factor, so one spatial
        // unit now stands for 1/scale_factor of the original unit.
        input.spatial_units.multiply(1.0 / scale_factor);
        input.meta_data.scale_factor = Some(scale_factor);
        input.meta_data.set_box_size(None, scale_factor);
        Ok(TrajectoryData {
            meta_data: input.meta_data,
            agent_data,
            time_units: input.time_units,
            spatial_units: input.spatial_units,
            plots: input.plots,
        })
    }
}

/// The `file_format` / `trajectory_format` option: `None` for "auto".
fn format_option(generic: &EngineInput, key: &str) -> Result<Option<MdFormat>> {
    match generic.options.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) if name.trim().eq_ignore_ascii_case("auto") => Ok(None),
        Some(Value::String(name)) => MdFormat::from_name(name).map(Some),
        Some(other) => Err(SimulariumError::data(format!(
            "option '{key}' should be \"auto\", \"xyz\" or \"pdb\", found {other}"
        ))),
    }
}

/// The `vdwradii` option: a JSON object of numbers.
fn vdwradii_option(generic: &EngineInput) -> Result<IndexMap<String, f64>> {
    match generic.options.get(VDWRADII_KEY) {
        None | Some(Value::Null) => Ok(IndexMap::new()),
        Some(Value::Object(radii)) => radii
            .iter()
            // Each item becomes a `Result`; collecting into
            // `Result<IndexMap, _>` stops at the first error.
            .map(|(atom_type, radius)| Ok((atom_type.clone(), json_to_f64(radius, VDWRADII_KEY)?)))
            .collect(),
        Some(other) => Err(SimulariumError::data(format!(
            "option '{VDWRADII_KEY}' should be an object of atom type -> radius, found {other}"
        ))),
    }
}

/// Parses the input file(s) into the atoms, bonds and frames to convert:
/// what building the MDAnalysis `Universe` does in Python.
fn read_structure(input: &MdData) -> Result<Structure> {
    let parse = |file: &InputFileData, format: Option<MdFormat>| {
        let format = match format {
            Some(format) => format,
            None => MdFormat::detect(file)?,
        };
        format.parse(file)
    };
    let mut structure = parse(&input.md_file, input.file_format)?;
    if let Some(trajectory_file) = &input.trajectory_file {
        let trajectory = parse(trajectory_file, input.trajectory_format)?;
        if trajectory.atoms.len() != structure.atoms.len() {
            return Err(SimulariumError::input(format!(
                "the trajectory file has {} atoms but the MD file has {}",
                trajectory.atoms.len(),
                structure.atoms.len()
            )));
        }
        structure.frames = trajectory.frames;
    }
    if let (Some(settings), Some(first_frame)) = (&input.guess_bonds, structure.frames.first()) {
        // Guessed bonds are added to the ones the file lists.
        let guessed = guess_bonds(&structure.atoms, first_frame, settings)?;
        structure.bonds.extend(guessed);
        structure.bonds.sort_unstable();
        structure.bonds.dedup();
    }
    Ok(structure)
}

/// The type name to use for atoms with the given raw name
/// (Python: `_get_type_name`): the user's display name if the display data
/// has the atom name, the user's name for the element plus `#<atom name>` if
/// it has the element, else `<element>#<atom name>`.
fn get_type_name(raw_type_name: &str, display_data: &IndexMap<String, DisplayData>) -> String {
    let element = guess_atom_element(raw_type_name);
    let raw_lower = raw_type_name.to_lowercase();
    let element_lower = element.to_lowercase();
    for (name, display) in display_data {
        let name = name.to_lowercase();
        if raw_lower == name {
            return display.name.clone();
        }
        if element_lower == name {
            return format!("{}#{raw_type_name}", display.name);
        }
    }
    format!("{element}#{raw_type_name}")
}

/// The radius to use for atoms with the given raw name (Python:
/// `_get_radius`): the user's for the atom name, else the user's for the
/// element, else the element's van der Waals radius, else 1.
fn get_radius(raw_type_name: &str, display_data: &IndexMap<String, DisplayData>) -> f64 {
    let user_radius =
        |name: &str| get_display_data_for_agent(name, display_data).and_then(|d| d.radius);
    let element = guess_atom_element(raw_type_name);
    user_radius(raw_type_name)
        .or_else(|| user_radius(&element))
        .or_else(|| vdw_radius(&element))
        .unwrap_or(1.0)
}

/// The `DisplayData` for atoms with the given raw name, coloured like Jmol
/// colours the element unless the user chose a colour
/// (Python: `_get_display_data_for_type`).
fn get_display_data_for_type(
    raw_type_name: &str,
    display_data: &IndexMap<String, DisplayData>,
) -> DisplayData {
    let element = guess_atom_element(raw_type_name);
    let mut display = match get_display_data_for_agent(raw_type_name, display_data) {
        Some(for_raw_name) => for_raw_name.clone(),
        None => {
            let type_name = get_type_name(raw_type_name, display_data);
            match get_display_data_for_agent(&type_name, display_data) {
                Some(for_type_name) => DisplayData {
                    name: type_name,
                    // "the other fields as in for_type_name" (like `...obj` in TS)
                    ..for_type_name.clone()
                },
                None => DisplayData::new(type_name, DisplayType::Sphere),
            }
        }
    };
    if display.color.is_empty() {
        display.color = jmol_color(&element).to_string();
    }
    display
}

/// Fills the tables from the parsed file (Python: `_read_universe`, before
/// scaling).
fn read_universe(
    structure: &Structure,
    input: &MdData,
    progress: &mut ProgressReporter<'_>,
) -> Result<AgentData> {
    if input.nth_timestep_to_read == 0 {
        return Err(SimulariumError::data(
            "nth_timestep_to_read should be 1 or more",
        ));
    }
    let no_bonds = Vec::new();
    let bonds = if input.draw_bonds {
        &structure.bonds
    } else {
        &no_bonds
    };
    let n_atoms = structure.atoms.len();
    let n_agents = n_atoms + bonds.len();
    // `step_by(n)` yields every nth item: frames 0, n, 2n, ...
    let frames: Vec<_> = structure
        .frames
        .iter()
        .enumerate()
        .step_by(input.nth_timestep_to_read)
        .collect();
    let mut result = AgentData::from_dimensions(DimensionData {
        total_steps: frames.len(),
        max_agents: n_agents,
        max_subpoints: if input.draw_bonds { BOND_SUBPOINTS } else { 0 },
    });

    // The atoms are the same in every frame, so their type names and radii
    // are worked out once. Many atoms share a name: the answer per name is
    // kept in a map and reused.
    let mut per_name: IndexMap<&str, (String, f64)> = IndexMap::new();
    let mut types = Vec::with_capacity(n_agents);
    let mut radii = Vec::with_capacity(n_agents);
    for atom in &structure.atoms {
        let (type_name, radius) = per_name.entry(atom.name.as_str()).or_insert_with(|| {
            (
                get_type_name(&atom.name, &input.display_data),
                get_radius(&atom.name, &input.display_data),
            )
        });
        types.push(type_name.clone());
        radii.push(*radius);
    }
    // Bonds keep their raw name and get the radius of... boron, the element
    // guessed from the word "bond" (unless the display data has "bond").
    types.resize(n_agents, BOND_TYPE_NAME.to_string());
    radii.resize(n_agents, get_radius(BOND_TYPE_NAME, &input.display_data));

    for (time_index, (frame_number, positions)) in frames.iter().enumerate() {
        // MDAnalysis numbers the frames 0, 1, 2... and, as these formats
        // store no times, uses that number as the time.
        result.times[time_index] = *frame_number as f64;
        result.n_agents[time_index] = n_agents;
        for agent_index in 0..n_agents {
            result.unique_ids[(time_index, agent_index)] = agent_index as i64;
        }
        result.types[time_index] = types.clone();
        result.radii.row_mut(time_index).copy_from_slice(&radii);
        // `f64::from` widens the f32 coordinates without changing them
        for (atom_index, position) in positions.iter().enumerate() {
            result.positions[(time_index, atom_index)].copy_from_slice(&position.map(f64::from));
        }
        for (bond_index, &(from, to)) in bonds.iter().enumerate() {
            let agent_index = n_atoms + bond_index;
            result.viz_types[(time_index, agent_index)] = viz_type::FIBER;
            result.n_subpoints[(time_index, agent_index)] = BOND_SUBPOINTS;
            let subpoints = &mut result.subpoints[(time_index, agent_index)];
            subpoints[..3].copy_from_slice(&positions[from].map(f64::from));
            subpoints[3..].copy_from_slice(&positions[to].map(f64::from));
        }
        progress.report((time_index + 1) as f64 / frames.len() as f64);
    }
    result.n_timesteps = Some(frames.len());

    // display data (geometry and colour), keyed by display name
    let mut raw_type_names: Vec<&str> = per_name.keys().copied().collect();
    if input.draw_bonds {
        raw_type_names.push(BOND_TYPE_NAME);
    }
    for raw_type_name in raw_type_names {
        let display = get_display_data_for_type(raw_type_name, &input.display_data);
        result.display_data.insert(display.name.clone(), display);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(entries: &[(&str, DisplayData)]) -> IndexMap<String, DisplayData> {
        entries
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect()
    }

    #[test]
    fn type_names_use_atom_name_then_element() {
        let none = IndexMap::new();
        assert_eq!(get_type_name("type_27", &none), "T#type_27");
        assert_eq!(get_type_name("HB1", &none), "H#HB1");

        let by_name = display(&[("hb1", DisplayData::new("Beta", DisplayType::Sphere))]);
        assert_eq!(get_type_name("HB1", &by_name), "Beta");
        let by_element = display(&[("h", DisplayData::new("Hydrogen", DisplayType::Sphere))]);
        assert_eq!(get_type_name("HB1", &by_element), "Hydrogen#HB1");
        // the first matching entry wins, whichever way it matches
        let both = display(&[
            ("H", DisplayData::new("Hydrogen", DisplayType::Sphere)),
            ("HB1", DisplayData::new("Beta", DisplayType::Sphere)),
        ]);
        assert_eq!(get_type_name("HB1", &both), "Hydrogen#HB1");
    }

    #[test]
    fn radii_fall_back_from_name_to_element_to_table() {
        let none = IndexMap::new();
        assert_eq!(get_radius("HB1", &none), 1.1);
        assert_eq!(get_radius("type_27", &none), 1.0);
        assert_eq!(get_radius("bond", &none), 1.92);
        let by_element = display(&[(
            "H",
            DisplayData::new("Hydrogen", DisplayType::Sphere).with_radius(3.0),
        )]);
        assert_eq!(get_radius("HB1", &by_element), 3.0);
        let both = display(&[
            (
                "H",
                DisplayData::new("Hydrogen", DisplayType::Sphere).with_radius(3.0),
            ),
            (
                "HB1",
                DisplayData::new("Beta", DisplayType::Sphere).with_radius(4.0),
            ),
        ]);
        assert_eq!(get_radius("HB1", &both), 4.0);
        // an entry without a radius falls through to the next source
        let no_radius = display(&[("HB1", DisplayData::new("Beta", DisplayType::Sphere))]);
        assert_eq!(get_radius("HB1", &no_radius), 1.1);
    }

    #[test]
    fn display_data_gets_the_element_colour() {
        let none = IndexMap::new();
        let default = get_display_data_for_type("HB1", &none);
        assert_eq!(default.name, "H#HB1");
        assert_eq!(default.display_type, DisplayType::Sphere);
        assert_eq!(default.color, "#FFFFFF");
        assert_eq!(get_display_data_for_type("type_27", &none).color, "");

        let coloured = display(&[(
            "HB1",
            DisplayData::new("Beta", DisplayType::Obj)
                .with_color("#123456")
                .unwrap(),
        )]);
        let kept = get_display_data_for_type("HB1", &coloured);
        assert_eq!(
            (kept.name.as_str(), kept.color.as_str()),
            ("Beta", "#123456")
        );
        assert_eq!(kept.display_type, DisplayType::Obj);
    }
}
