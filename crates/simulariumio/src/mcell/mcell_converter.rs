//! Python: `mcell/mcell_converter.py`

use super::McellData;
use super::cellbin::{MoleculeBlock, parse_cellbin};
use super::mt19937::Mt19937;
use super::rotation::{
    EulerSequence, Mat3, Vec3, cross, dot, dot_f32, euler_from_quat, normalize, normalize_f32,
    quat_from_matrix, rad2deg, rotate,
};
use crate::converter::{
    Converter, EngineInfo, EngineInput, InputFileSpec, OptionSpec, ProgressReporter,
    get_display_data_for_agent, get_display_type_name_from_raw,
};
use crate::data::{AgentData, DimensionData, DisplayData, InputFileData, TrajectoryData, UnitData};
use crate::error::{Result, SimulariumError};
use crate::spatial::scale_agent_data;
use crate::util::json_to_f64;
use indexmap::IndexMap;
use serde_json::Value;
use std::collections::BTreeMap;
use std::f64::consts::PI;

/// Reads MCell simulation trajectories: the data model JSON plus the binary
/// `cellbin` visualization files. See the [module documentation](super) for
/// the file formats and the differences from Python.
pub struct McellConverter;

/// Key of the data model JSON file in [`EngineInput::files`].
const DATA_MODEL_KEY: &str = "data_model_json";
/// Key (or key prefix, see [`McellConverter::input_from_generic`]) of the
/// visualization files in [`EngineInput::files`].
const BINARY_FILES_KEY: &str = "binary_files";
const NTH_TIMESTEP_KEY: &str = "nth_timestep_to_read";
const ROTATION_ANGLE_KEY: &str = "surface_mol_rotation_angle";
const RANDOM_SEED_KEY: &str = "random_seed";

/// CellBlender draws a molecule with display scale 1 as a sphere of this
/// radius, in micrometers.
const BLENDER_GEOMETRY_SCALE_FACTOR: f64 = 0.005;

impl Converter for McellConverter {
    type Input = McellData;

    const INFO: EngineInfo = EngineInfo {
        id: "mcell",
        name: "MCell",
        description: "Monte Carlo simulator of reaction-diffusion in 3D cellular geometry. \
                      Reads the data model JSON and the binary `cellbin` visualization files \
                      written by MCell / CellBlender.",
        url: "https://mcell.org",
        input_files: &[
            InputFileSpec {
                key: DATA_MODEL_KEY,
                description: "MCell data model JSON file, e.g. `Scene.data_model.00.json`",
                extensions: &["json"],
                required: true,
                multiple: false,
            },
            InputFileSpec {
                key: BINARY_FILES_KEY,
                description: "MULTIPLE FILES: the binary visualization files of the \
                              `viz_data` folder, one per time step, e.g. \
                              `Scene.cellbin.0000.dat`. Every file other than the data model \
                              is taken as one of these; each needs its file name (as its \
                              `file_path`, or as its key in the files map), because the \
                              number before `.dat` is the time step",
                extensions: &["dat"],
                required: true,
                multiple: true,
            },
        ],
        options: &[
            OptionSpec {
                key: NTH_TIMESTEP_KEY,
                description: "Integer, 1 or more. Visualize every Nth time step: with 10, \
                              only files whose number is a multiple of 10 are read",
                default: "1",
            },
            OptionSpec {
                key: ROTATION_ANGLE_KEY,
                description: "Number (radians) or null. The angle by which surface molecules \
                              are turned around their membrane normal; null = a random angle \
                              for each molecule",
                default: "null",
            },
            OptionSpec {
                key: RANDOM_SEED_KEY,
                description: "Integer from 0 to 4294967295. Seed for the random angles used \
                              when surface_mol_rotation_angle is null",
                default: "0",
            },
        ],
    };

    /// The generic input has one slot per file key, but MCell needs a whole
    /// folder of files. So: the entry `data_model_json` is the data model,
    /// and **every other entry** is a visualization file. A file's name is
    /// its `file_path` if it has one, otherwise its key in the map (minus an
    /// optional `binary_files/` prefix), e.g. key `Scene.cellbin.0001.dat` or
    /// `binary_files/Scene.cellbin.0001.dat`.
    ///
    /// `time_units` and `spatial_units` are ignored, as in Python: the time
    /// step comes from the data model and MCell always works in micrometers.
    fn input_from_generic(mut generic: EngineInput) -> Result<McellData> {
        let nth_timestep_to_read = integer_option(&generic, NTH_TIMESTEP_KEY, 1, usize::MAX)?;
        if nth_timestep_to_read == 0 {
            return Err(SimulariumError::data(format!(
                "option '{NTH_TIMESTEP_KEY}' should be 1 or more"
            )));
        }
        // `u32::MAX as usize` cannot lose anything: usize is at least 32 bits
        // on every platform this crate targets.
        let random_seed = integer_option(&generic, RANDOM_SEED_KEY, 0, u32::MAX as usize)? as u32;
        let surface_mol_rotation_angle = match generic.options.get(ROTATION_ANGLE_KEY) {
            None | Some(Value::Null) => None,
            Some(value) => Some(json_to_f64(value, ROTATION_ANGLE_KEY)?),
        };
        let data_model_json = generic.take_file(DATA_MODEL_KEY)?;
        // `std::mem::take` moves the map out and leaves an empty one behind,
        // so the file contents are not copied.
        let binary_files: Vec<InputFileData> = std::mem::take(&mut generic.files)
            .into_iter()
            .map(|(key, mut file)| {
                if file.file_path.is_empty() {
                    let prefix = format!("{BINARY_FILES_KEY}/");
                    file.file_path = key.strip_prefix(&prefix).unwrap_or(&key).to_string();
                }
                file
            })
            .collect();
        if binary_files.is_empty() {
            return Err(SimulariumError::missing(BINARY_FILES_KEY));
        }
        Ok(McellData {
            data_model_json,
            binary_files,
            meta_data: generic.meta_data,
            nth_timestep_to_read,
            display_data: generic.display_data,
            surface_mol_rotation_angle,
            random_seed,
            plots: generic.plots,
        })
    }

    fn read(mut input: McellData, progress: &mut ProgressReporter<'_>) -> Result<TrajectoryData> {
        // read the data model JSON
        let data_model: Value = input
            .data_model_json
            .as_text()
            .and_then(|text| {
                serde_json::from_str(text)
                    .map_err(|error| SimulariumError::input(error.to_string()))
            })
            .map_err(|error| {
                SimulariumError::input(format!("Error reading Mcell file: {error}"))
            })?;
        let initialization = member(member(&data_model, "mcell")?, "initialization")?;

        // Python builds `UnitData("s", time_step)` and uses the result both
        // ways: its (compacted) magnitude spaces the frames in time, and its
        // (prefixed) name is the time unit. A time step of 1e-6 s becomes
        // 1 µs: frame times 0, 1, 2, ... in microseconds.
        let time_step = number_member(initialization, "time_step")?;
        let compacted_time_step = UnitData::new("s", time_step)?;
        let time_units = UnitData::new(compacted_time_step.name(), 1.0)?;

        // read the spatial data
        let molecule_list = member(
            member(&data_model["mcell"], "define_molecules")?,
            "molecule_list",
        )?;
        let mut agent_data = read_cellblender_data(
            compacted_time_step.magnitude(),
            molecule_list,
            &mut input,
            progress,
        )?;
        let scale_factor = scale_agent_data(&mut agent_data, input.meta_data.scale_factor);

        // the box size: the extent of the simulation's partitions
        let partitions = member(initialization, "partitions")?;
        let mut box_size = [0.0; 3];
        for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
            box_size[axis] = number_member(partitions, &format!("{name}_end"))?
                - number_member(partitions, &format!("{name}_start"))?;
        }

        // display data (geometry and color), keyed by display name
        for display in input.display_data.values() {
            agent_data
                .display_data
                .insert(display.name.clone(), display.clone());
        }
        input.meta_data.scale_factor = Some(scale_factor);
        input.meta_data.set_box_size(Some(box_size), scale_factor);
        Ok(TrajectoryData {
            meta_data: input.meta_data,
            agent_data,
            time_units,
            spatial_units: UnitData::new("µm", 1.0 / scale_factor)?,
            plots: input.plots,
        })
    }
}

/// A non-negative integer option no larger than `max`, or `default` if it
/// was not given.
fn integer_option(generic: &EngineInput, key: &str, default: usize, max: usize) -> Result<usize> {
    let number = generic.number_option(key, default as f64)?;
    // `fract()` is the part after the decimal point: 0 for whole numbers.
    if number < 0.0 || number.fract() != 0.0 || number > max as f64 {
        return Err(SimulariumError::data(format!(
            "option '{key}' should be a whole number from 0 to {max}, found {number}"
        )));
    }
    Ok(number as usize)
}

/// `value[key]`, or an error naming the missing key (Python: `KeyError`).
fn member<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value.get(key).ok_or_else(|| {
        SimulariumError::input(format!(
            "Error reading Mcell file: the data model has no '{key}'"
        ))
    })
}

/// `float(value[key])`: MCell writes most numbers as strings (`"1e-06"`).
fn number_member(value: &Value, key: &str) -> Result<f64> {
    json_to_f64(member(value, key)?, key).map_err(|_| {
        SimulariumError::input(format!(
            "Error reading Mcell file: '{key}' in the data model should be a number, found {}",
            value[key]
        ))
    })
}

/// Is this a cellblender binary file, and should its frame be included?
/// If so, returns the time step number from its name
/// (Python: `_should_read_cellblender_binary_file`).
///
/// `Result<Option<usize>>` has three outcomes: `Ok(Some(n))` = read it as
/// step `n`, `Ok(None)` = skip it, `Err(..)` = the name ends in `.dat` but
/// has no number where one is expected.
fn time_index_to_read(file_name: &str, nth_timestep_to_read: usize) -> Result<Option<usize>> {
    if file_name.contains("ascii") || !file_name.ends_with(".dat") {
        return Ok(None);
    }
    // "Scene.cellbin.0012.dat" -> ["Scene", "cellbin", "0012", "dat"]: the
    // number is the part before the first "dat".
    let parts: Vec<&str> = file_name.split('.').collect();
    let time_index = parts
        .iter()
        .position(|part| *part == "dat")
        .and_then(|dat_position| dat_position.checked_sub(1))
        .and_then(|number_position| parts[number_position].trim().parse::<usize>().ok())
        .ok_or_else(|| {
            SimulariumError::input(format!(
                "Error reading Mcell binary files: no time step number before '.dat' \
                 in the file name '{file_name}'"
            ))
        })?;
    if nth_timestep_to_read == 0 {
        return Err(SimulariumError::input(
            "Error reading Mcell binary files: nth_timestep_to_read should be 1 or more",
        ));
    }
    Ok((time_index % nth_timestep_to_read == 0).then_some(time_index))
}

/// The part of a path after the last `/` or `\`.
fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Parses the cellblender binary files into agent data, not yet scaled
/// (Python: `_read_cellblender_data`).
fn read_cellblender_data(
    time_step: f64,
    molecule_list: &Value,
    input: &mut McellData,
    progress: &mut ProgressReporter<'_>,
) -> Result<AgentData> {
    // First pass: decide which files to read and parse them. (Python walks
    // over the files twice, once to count and once to read.)
    let mut frames: Vec<(usize, Vec<MoleculeBlock>)> = Vec::new();
    for file in &input.binary_files {
        let name = base_name(&file.file_path);
        if let Some(time_index) = time_index_to_read(name, input.nth_timestep_to_read)? {
            frames.push((time_index, parse_cellbin(file.as_bytes(), name)?));
        }
    }
    if frames.is_empty() {
        return Err(SimulariumError::input(
            "Error reading Mcell binary files: none of the files is a cellbin visualization \
             file to read (named like `Scene.cellbin.0001.dat`; each file needs its name)",
        ));
    }

    // Size the tables. A `BTreeMap` keeps its keys sorted, so walking over
    // it afterwards numbers the time steps 0, 1, 2, ... in ascending order.
    let mut agents_per_time_index: BTreeMap<usize, usize> = BTreeMap::new();
    for (time_index, blocks) in &frames {
        let n_agents: usize = blocks.iter().map(|block| block.positions.len()).sum();
        // `entry(..).or_insert(0)` is "get, or create with 0": two files may
        // share a time step, then their molecules are added up.
        *agents_per_time_index.entry(*time_index).or_insert(0) += n_agents;
    }
    let max_agents = agents_per_time_index.values().copied().max().unwrap_or(0);
    let mut result =
        AgentData::from_dimensions(DimensionData::new(agents_per_time_index.len(), max_agents));
    let row_of_time_index: BTreeMap<usize, usize> = agents_per_time_index
        .keys()
        .enumerate()
        .map(|(row, time_index)| (*time_index, row))
        .collect();

    // the display scale of each molecule type, from the data model
    let mut molecule_info: IndexMap<&str, &Value> = IndexMap::new();
    for molecule in molecule_list.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        if let Some(name) = molecule.get("mol_name").and_then(Value::as_str) {
            molecule_info.insert(name, molecule);
        }
    }

    // Second pass: fill the tables, in the order the files were given.
    let mut angles = AngleSource::new(input.surface_mol_rotation_angle, input.random_seed);
    let n_files = frames.len();
    for (file_number, (time_index, blocks)) in frames.iter().enumerate() {
        let t = row_of_time_index[time_index];
        result.times[t] = *time_index as f64 * time_step;
        for block in blocks {
            let display_type_name =
                get_display_type_name_from_raw(&block.type_name, &mut input.display_data);
            let radius =
                BLENDER_GEOMETRY_SCALE_FACTOR * radius(block, &input.display_data, &molecule_info)?;
            // MCell's binary format has no IDs, so use the molecule's index
            let first = result.n_agents[t];
            for (index, position) in block.positions.iter().enumerate() {
                let a = first + index;
                result.unique_ids[(t, a)] = a as i64;
                result.types[t].push(display_type_name.clone());
                result.positions[(t, a)].copy_from_slice(position);
                result.radii[(t, a)] = radius;
            }
            // surface molecules get an orientation; volume molecules keep 0
            if let Some(normals) = &block.normals {
                // Python draws the random angles for a whole block first
                let block_angles: Vec<f64> = normals.iter().map(|_| angles.next()).collect();
                for (index, (normal, angle)) in normals.iter().zip(block_angles).enumerate() {
                    let rotation = euler_angles_for_normal(*normal, angle)?;
                    result.rotations[(t, first + index)].copy_from_slice(&rotation);
                }
            }
            result.n_agents[t] += block.positions.len();
        }
        progress.report((file_number + 1) as f64 / n_files as f64);
    }
    result.n_timesteps = Some(agents_per_time_index.len());
    Ok(result)
}

/// The radius factor for the molecules of a block: the user's display data
/// if it has a radius, else the display scale from the data model.
fn radius(
    block: &MoleculeBlock,
    display_data: &IndexMap<String, DisplayData>,
    molecule_info: &IndexMap<&str, &Value>,
) -> Result<f64> {
    if let Some(radius) =
        get_display_data_for_agent(&block.type_name, display_data).and_then(|d| d.radius)
    {
        return Ok(radius);
    }
    molecule_info
        .get(block.type_name.as_str())
        .and_then(|molecule| molecule.get("display"))
        .and_then(|display| display.get("scale"))
        .and_then(|scale| json_to_f64(scale, "scale").ok())
        .ok_or_else(|| {
            SimulariumError::input(format!(
                "Error reading Mcell file: the data model's molecule list has no display \
                 scale for molecule type '{}' (and no radius was given for it in the display data)",
                block.type_name
            ))
        })
}

/// Where the rotation angles of surface molecules come from.
///
/// An `enum` whose variants carry different data: either the one angle the
/// user gave, or the state of a random number generator.
enum AngleSource {
    Fixed(f64),
    // `Box` puts the generator (2.5 kB of state) on the heap, so that the
    // two variants do not differ wildly in size.
    Random(Box<Mt19937>),
}

impl AngleSource {
    fn new(fixed_angle: Option<f64>, seed: u32) -> Self {
        match fixed_angle {
            Some(angle) => Self::Fixed(angle),
            None => Self::Random(Box::new(Mt19937::new(seed))),
        }
    }

    fn next(&mut self) -> f64 {
        match self {
            Self::Fixed(angle) => *angle,
            // Upstream quirk, kept: the random angle is drawn in DEGREES
            // (0 to 360), but then used as radians like a given angle.
            Self::Random(generator) => rad2deg(2.0 * PI) * generator.next_f64(),
        }
    }
}

// A note on `f32` in the next three functions. The normals come out of the
// file as 32-bit floats, and numpy keeps an array at 32 bits until it meets
// a 64-bit value. So Python normalizes the normal at 32-bit precision,
// which leaves it a hair (about 1e-8) longer or shorter than 1, and does
// everything after that at 64 bits. To get the same numbers, the same
// steps are done at the same precision here. `f64::from(x)` widens an
// `f32` without changing its value.

/// A unit vector perpendicular to `v`, turned around `v` by `angle`
/// (Python: `_get_perpendicular_vector`).
fn perpendicular_vector(v: [f32; 3], angle: f64) -> Result<Vec3> {
    if v[0] == 0.0 && v[1] == 0.0 {
        if v[2] == 0.0 {
            return Err(SimulariumError::input(
                "Error reading Mcell binary files: a surface molecule has a normal of \
                 length zero, so its orientation cannot be calculated",
            ));
        }
        // Along z, the general formula below would divide by zero. (Python
        // ignores the angle here too.)
        return Ok([0.0, 1.0, 0.0]);
    }
    let u = normalize([f64::from(-v[1]), f64::from(v[0]), 0.0]);
    // The turn is given as a "rotation vector": the axis, scaled to the
    // angle. Because the 32-bit unit axis is not exactly of length 1, the
    // turn is not exactly `angle` either; Python has the same deviation.
    let rotation_vector = normalize_f32(v).map(|value| f64::from(value) * angle);
    Ok(rotate(u, rotation_vector))
}

/// Orthonormalizes and crosses the vectors to get a rotation matrix whose
/// columns are `v2`, `v1` and `v2 × v1` (Python: `_get_rotation_matrix`).
fn rotation_matrix(v1: [f32; 3], v2: Vec3) -> Mat3 {
    let v1_single = normalize_f32(v1);
    let v1 = v1_single.map(f64::from);
    let v2 = normalize(v2);
    // remove from v2 its component along v1 (Gram-Schmidt)
    let along = dot(v1, v2) / f64::from(dot_f32(v1_single, v1_single));
    let v2 = normalize([0, 1, 2].map(|axis| v2[axis] - along * v1[axis]));
    let v3 = cross(v2, v1);
    [0, 1, 2].map(|axis| [v2[axis], v1[axis], v3[axis]])
}

/// Euler angles in degrees for a surface molecule: the rotation that turns
/// the y axis onto the membrane `normal`, with the molecule turned by
/// `angle` around it (Python: `_get_euler_angles`).
fn euler_angles_for_normal(normal: [f32; 3], angle: f64) -> Result<Vec3> {
    let perpendicular = perpendicular_vector(normal, angle)?;
    let matrix = rotation_matrix(normal, perpendicular);
    let quat = quat_from_matrix(&matrix).ok_or_else(|| {
        SimulariumError::input(
            "Error reading Mcell binary files: a surface molecule's normal is not a valid vector",
        )
    })?;
    Ok(euler_from_quat(quat, EulerSequence::EXTRINSIC_XYZ).map(rad2deg))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Python: test_perp_vector
    #[test]
    fn perpendicular_to_z_is_y() {
        assert_eq!(
            perpendicular_vector([0.0, 0.0, 1.0], 0.0).unwrap(),
            [0.0, 1.0, 0.0]
        );
        assert!(perpendicular_vector([0.0, 0.0, 0.0], 0.0).is_err());
        // perpendicular and of length 1 for any other vector and angle
        let v = [0.3f32, -0.5, 0.2];
        let p = perpendicular_vector(v, 1.3).unwrap();
        assert!(dot(v.map(f64::from), p).abs() < 1e-7);
        assert!((dot(p, p) - 1.0).abs() < 1e-15);
    }

    // Python: test_rotation_matrix
    #[test]
    fn rotation_matrix_from_two_vectors() {
        assert_eq!(
            rotation_matrix([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
            [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
        );
    }

    // Python: test_get_euler_angles
    #[test]
    fn euler_angles_for_a_normal_along_z() {
        assert_eq!(
            euler_angles_for_normal([0.0, 0.0, 1.0], 45.0).unwrap(),
            [90.0, 0.0, 90.0]
        );
    }

    // What Python's `_get_euler_angles` returned for random and special
    // normals (tests/data/golden/mcell_rotation_scipy.json).
    #[test]
    fn euler_angles_for_normals_match_python() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/golden/mcell_rotation_scipy.json"
        );
        let cases: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let floats = |value: &Value| -> Vec<f64> {
            let numbers = value.as_array().unwrap();
            numbers.iter().map(|v| v.as_f64().unwrap()).collect()
        };
        let cases = cases["normals"].as_array().unwrap();
        assert!(cases.len() > 30);
        for case in cases {
            // the normals are 32-bit floats, as in a cellbin file
            let n = floats(&case["normal"]);
            let normal = [n[0] as f32, n[1] as f32, n[2] as f32];
            // Without a turn around the normal: the same angles to 12
            // decimals of a degree. (Not always the same floats: the matrix
            // built from a 32-bit normal is not exactly a rotation, and
            // scipy repairs it by a different method, see `rotation.rs`.)
            // With a turn: to 11 decimals, or 9 for a turn as large as the
            // random ones (up to 360 radians), where scipy's matrix
            // exponential is less accurate.
            for (key, angle, tolerance) in [
                ("angle_0", 0.0, 1e-12),
                ("angle_2_5", 2.5, 1e-11),
                ("angle_300", 300.0, 1e-9),
            ] {
                let angles = euler_angles_for_normal(normal, angle).unwrap();
                for (a, e) in angles.iter().zip(floats(&case[key])) {
                    // compare as angles: -180° and 180° are the same
                    let difference = (a - e).abs();
                    let difference = difference.min((difference - 360.0).abs());
                    assert!(difference < tolerance, "{key} of {case}: {angles:?}");
                }
            }
        }
    }

    #[test]
    fn picks_files_by_name() {
        assert_eq!(
            time_index_to_read("Scene.cellbin.0012.dat", 1).unwrap(),
            Some(12)
        );
        assert_eq!(
            time_index_to_read("Scene.cellbin.0012.dat", 4).unwrap(),
            Some(12)
        );
        assert_eq!(
            time_index_to_read("Scene.cellbin.0012.dat", 5).unwrap(),
            None
        );
        assert_eq!(time_index_to_read("Scene.ascii.0012.dat", 1).unwrap(), None);
        assert_eq!(
            time_index_to_read("Scene.data_model.00.json", 1).unwrap(),
            None
        );
        // react_data files end in .dat too, but have no number: an error
        assert!(time_index_to_read("a.World.dat", 1).is_err());
        assert!(time_index_to_read(".dat", 1).is_err());
        assert!(time_index_to_read("Scene.cellbin.1.dat", 0).is_err());
        assert_eq!(
            base_name("viz_data/seed_1/Scene.cellbin.1.dat"),
            "Scene.cellbin.1.dat"
        );
        assert_eq!(
            base_name("C:\\out\\Scene.cellbin.1.dat"),
            "Scene.cellbin.1.dat"
        );
        assert_eq!(base_name("Scene.cellbin.1.dat"), "Scene.cellbin.1.dat");
    }
}
