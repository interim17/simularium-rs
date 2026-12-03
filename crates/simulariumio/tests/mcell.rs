//! The MCell converter. Python: converters/test_mcell_converter.py.
//!
//! Every configuration of the Python test is converted here and compared
//! with the file Python wrote for it (`tests/data/golden/mcell_*.json` and
//! `.bin`); the literal expectations of the Python test are asserted as well.
//!
//! The inputs in `tests/data/mcell/` are the three `cellbin` files of the
//! upstream test and its data model, minus the mesh geometry (135 kB that
//! the converter never looks at).

mod common;

use common::{assert_json_close, assert_matches_golden_json, read_bytes, read_text};
use indexmap::IndexMap;
use serde_json::{Value, json};
use simulariumio::file_format::SimulariumFile;
use simulariumio::mcell::{McellConverter, McellData};
use simulariumio::readers::binary::load_binary;
use simulariumio::writers::json::format_trajectory_data;
use simulariumio::{
    Converter, DisplayData, DisplayType, Engine, EngineInput, InputFileData, MetaData,
    ProgressReporter, SimulariumError, TrajectoryConverter, TrajectoryData,
};

const FRAME_FILES: [&str; 3] = [
    "Scene.cellbin.0.dat",
    "Scene.cellbin.1.dat",
    "Scene.cellbin.2.dat",
];

fn data_model() -> InputFileData {
    InputFileData::new(read_text("mcell/Scene.data_model.00.json")).unwrap()
}

fn frame(name: &str) -> InputFileData {
    InputFileData::new(read_bytes(&format!("mcell/{name}")))
        .unwrap()
        .with_path(name)
}

/// The example model: the data model and its three frames, in sorted order.
fn example() -> McellData {
    McellData::new(data_model(), FRAME_FILES.map(frame).to_vec())
}

fn convert(input: McellData) -> Result<TrajectoryData, SimulariumError> {
    McellConverter::read(input, &mut ProgressReporter::none())
}

/// Converts, checks JSON and binary against Python's files, and returns the
/// JSON structure for further assertions.
///
/// Unlike for Smoldyn, the JSON is not required to be the same text as
/// Python's: everything must be the same except that the rotation angles of
/// surface molecules may differ after the 9th significant digit (in
/// practice it is the 13th or later, and many are identical). Python gets
/// them from scipy, by way of a matrix exponential and a singular value
/// decomposition; this crate uses closed formulas that give the same
/// rotation but not always the same last digits (see
/// `src/mcell/rotation.rs`). Everything else in the files (positions,
/// radii, types, metadata) does have to be identical, which
/// [`assert_only_rotations_differ`] checks.
fn convert_and_check(input: McellData, golden_name: &str) -> SimulariumFile {
    let converter = TrajectoryConverter::new(convert(input).unwrap());
    let json = converter.to_json(true).unwrap();
    assert_matches_golden_json(&json, golden_name, false);
    assert_only_rotations_differ(&json, golden_name);

    // The binary format stores 32-bit floats, so differences that small
    // usually vanish, but they can flip a last bit. Compare what the two
    // files decode to.
    let binary = converter.to_binary(true).unwrap();
    let golden_binary = read_bytes(&format!("golden/{golden_name}.bin"));
    assert_eq!(binary[0].len(), golden_binary.len());
    let decode = |bytes: &[u8]| serde_json::to_value(load_binary(bytes).unwrap()).unwrap();
    assert_json_close_f32(&decode(&binary[0]), &decode(&golden_binary), golden_name);
    format_trajectory_data(converter.data()).unwrap()
}

/// Asserts that our JSON and Python's are identical once the three rotation
/// values of every agent are blanked out.
fn assert_only_rotations_differ(actual_json: &str, golden_name: &str) {
    let without_rotations = |text: &str| {
        let mut file: Value = serde_json::from_str(text).unwrap();
        for frame in file["spatialData"]["bundleData"].as_array_mut().unwrap() {
            // 11 values per agent (none has subpoints); 6, 7, 8 = rotation
            for agent in frame["data"].as_array_mut().unwrap().chunks_mut(11) {
                for value in &mut agent[6..9] {
                    *value = Value::Null;
                }
            }
        }
        file
    };
    let expected = read_text(&format!("golden/{golden_name}.json"));
    assert_eq!(
        without_rotations(actual_json),
        without_rotations(&expected),
        "{golden_name}"
    );
}

/// Like [`assert_json_close`], but with the tolerance of 32-bit floats.
fn assert_json_close_f32(actual: &Value, expected: &Value, path: &str) {
    match (actual, expected) {
        (Value::Number(a), Value::Number(e)) => {
            let (a, e) = (a.as_f64().unwrap(), e.as_f64().unwrap());
            assert!(
                (a - e).abs() <= 1e-6 * e.abs().max(1.0),
                "{path}: {a} != {e}"
            );
        }
        (Value::Array(a), Value::Array(e)) => {
            assert_eq!(a.len(), e.len(), "{path}: array lengths differ");
            for (index, (a, e)) in a.iter().zip(e).enumerate() {
                assert_json_close_f32(a, e, &format!("{path}[{index}]"));
            }
        }
        (Value::Object(a), Value::Object(e)) => {
            assert_eq!(a.len(), e.len(), "{path}: keys differ");
            for (key, a_value) in a {
                assert_json_close_f32(a_value, &e[key], &format!("{path}.{key}"));
            }
        }
        _ => assert_eq!(actual, expected, "{path}"),
    }
}

fn display_data() -> IndexMap<String, DisplayData> {
    let mut display_data = IndexMap::new();
    display_data.insert(
        "a".to_string(),
        DisplayData::new("Kinesin", DisplayType::Pdb)
            .with_radius(0.03)
            .with_url("https://files.rcsb.org/download/3KIN.pdb")
            .with_color("#0080ff")
            .unwrap(),
    );
    display_data.insert(
        "t2".to_string(),
        DisplayData::new("Transporter", DisplayType::Sphere)
            .with_color("#ff1493")
            .unwrap(),
    );
    display_data
}

fn input_with_display_data() -> McellData {
    example()
        .with_meta_data(MetaData::with_box_size([50.0; 3]))
        .with_display_data(display_data())
        .with_surface_mol_rotation_angle(0.0)
}

fn assert_all_close(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len());
    for (index, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert!(
            (a - e).abs() <= 1e-8 + 1e-5 * e.abs(),
            "value {index}: {a} != {e}"
        );
    }
}

// Python: test_typeMapping_default, test_camera_setting_default,
// test_box_size_default
#[test]
fn defaults() {
    // Without a rotation angle, surface molecules are turned by random
    // angles: the golden file was written after `numpy.random.seed(0)`.
    let result = convert_and_check(example(), "mcell_default");
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {"name": "b", "geometry": {"displayType": "SPHERE"}},
            "1": {"name": "t2", "geometry": {"displayType": "SPHERE"}},
            "2": {"name": "a", "geometry": {"displayType": "SPHERE"}},
        })
    );
    assert_eq!(
        info["cameraDefault"],
        json!({
            "position": {"x": 0.0, "y": 0.0, "z": 120.0},
            "lookAtPosition": {"x": 0.0, "y": 0.0, "z": 0.0},
            "upVector": {"x": 0.0, "y": 1.0, "z": 0.0},
            "fovDegrees": 75.0,
        })
    );
    // The automatic scale factor brings the extent of the data (largest
    // coordinate plus radius, smallest minus radius) to the viewer's minimum.
    let range = 0.5016988515853882 - -0.02;
    let default_scale_factor = 4.0 / range;
    // the simulation's partitions span 1.28 µm
    let side = 1.28 * default_scale_factor;
    assert_eq!(info["size"], json!({"x": side, "y": side, "z": side}));
    // the time step of 1e-6 s shows as frames 1 µs apart
    assert_eq!(info["timeUnits"], json!({"magnitude": 1.0, "name": "µs"}));
    // 1 µm divided by the scale factor, with the prefix that fits
    assert_eq!(
        info["spatialUnits"],
        json!({"magnitude": 130.4, "name": "nm"})
    );
    assert_eq!(result.trajectory_info.total_steps, 3);
    assert_eq!(result.trajectory_info.time_step_size, 1.0);
}

#[test]
fn random_rotations_follow_the_seed() {
    // written after `numpy.random.seed(7)`
    convert_and_check(example().with_random_seed(7), "mcell_seed_7");
    // ... and seed 0 gives something else
    let first_frame = |seed| {
        let data = convert(example().with_random_seed(seed)).unwrap();
        data.agent_data.rotations.as_slice().to_vec()
    };
    assert_eq!(first_frame(7), first_frame(7));
    assert_ne!(first_frame(0), first_frame(7));
}

// Python: test_box_size_scale_factor_provided
#[test]
fn provided_box_size_and_scale_factor() {
    let input = example().with_meta_data(MetaData {
        scale_factor: Some(10.0),
        ..MetaData::with_box_size([50.0; 3])
    });
    let result = convert_and_check(input, "mcell_meta_data");
    let size = result.trajectory_info.size.unwrap();
    assert_eq!([size.x, size.y, size.z], [500.0; 3]);
}

// Python: test_typeMapping, test_box_size_provided, test_bundleData,
// test_agent_ids
#[test]
fn provided_display_data() {
    let result = convert_and_check(input_with_display_data(), "mcell_display_data");
    assert_eq!(
        serde_json::to_value(&result.trajectory_info.type_mapping).unwrap(),
        json!({
            "0": {"name": "b", "geometry": {"displayType": "SPHERE"}},
            "1": {"name": "Transporter", "geometry": {"displayType": "SPHERE", "color": "#ff1493"}},
            "2": {"name": "Kinesin", "geometry": {
                "displayType": "PDB",
                "url": "https://files.rcsb.org/download/3KIN.pdb",
                "color": "#0080ff",
            }},
        })
    );
    let range = 0.5016988515853882 + 0.005 + 0.00015;
    let auto_scale_factor = 4.0 / range;
    let size = result.trajectory_info.size.unwrap();
    assert_eq!([size.x, size.y, size.z], [50.0 * auto_scale_factor; 3]);

    let s = auto_scale_factor;
    #[rustfmt::skip]
    let expected = [
        1000.0, 0.0, 0.0, // first agent: viz type, id, type
        0.12416012585163116 * s, -0.1974048614501953 * s, -0.10042950510978699 * s,
        0.0, 0.0, 0.0, // rotation
        0.005 * s, // radius
        0.0, // number of subpoints
        1000.0, 1.0, 1.0, // second agent, a surface molecule
        -0.027653440833091736 * s, 0.1265464723110199 * s, -0.07352104783058167 * s,
        -160.8765121025542, 0.0, -9.231996800714258,
        0.005 * s,
        0.0,
        1000.0, 2.0, 2.0, // third agent
        0.3647538423538208 * s, 0.1595117300748825 * s, 0.3979622721672058 * s,
        0.0, 0.0, 0.0,
        0.00015 * s,
        0.0,
    ];
    let bundle_data = &result.spatial_data.bundle_data;
    assert_all_close(&bundle_data[0].data, &expected);
    // agent IDs are unique within every frame
    for frame in bundle_data {
        let mut ids: Vec<i64> = frame.data.chunks(11).map(|agent| agent[1] as i64).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), frame.data.len() / 11);
    }
}

#[test]
fn fixed_rotation_angle_other_than_zero() {
    let input = example().with_surface_mol_rotation_angle(1.0);
    convert_and_check(input, "mcell_angle_1");
}

#[test]
fn file_order_and_extra_files_do_not_matter() {
    // The whole output folder in any order: the data model and other files
    // are skipped by name, frames are sorted by the number in the name.
    let mut files = vec![
        frame("Scene.cellbin.2.dat"),
        InputFileData::new("not a frame")
            .unwrap()
            .with_path("Scene.ascii.0.dat"),
        frame("Scene.cellbin.0.dat"),
        data_model().with_path("Scene.data_model.00.json"),
        frame("Scene.cellbin.1.dat"),
    ];
    // a full path is fine too
    files[0].file_path = "viz_data/seed_00001/Scene.cellbin.2.dat".to_string();
    let mut shuffled = input_with_display_data();
    shuffled.binary_files = files;
    assert_eq!(
        convert(shuffled).unwrap(),
        convert(input_with_display_data()).unwrap()
    );
}

// In Python this crashes: it sizes its tables by the number of files read
// but indexes them by the number in the file name.
#[test]
fn nth_timestep_and_gaps_in_the_numbering() {
    let expected = convert(input_with_display_data().with_meta_data(MetaData {
        scale_factor: Some(1.0),
        ..MetaData::default()
    }))
    .unwrap();
    let every_second = convert(
        input_with_display_data()
            .with_meta_data(MetaData {
                scale_factor: Some(1.0),
                ..MetaData::default()
            })
            .with_nth_timestep_to_read(2),
    )
    .unwrap();
    let agents = &every_second.agent_data;
    assert_eq!(agents.n_timesteps, Some(2));
    // frames 0 and 2 of the full trajectory, at their original times
    assert_eq!(agents.times, vec![0.0, 2.0]);
    assert_eq!(agents.n_agents, vec![3, 3]);
    assert_eq!(agents.types[1], expected.agent_data.types[2]);
    assert_eq!(
        agents.positions[(1, 2)],
        expected.agent_data.positions[(2, 2)]
    );
    assert_eq!(
        agents.rotations[(1, 1)],
        expected.agent_data.rotations[(2, 1)]
    );

    // a run that saved every 10th iteration
    let mut sparse = input_with_display_data();
    for (file, name) in sparse.binary_files.iter_mut().zip([
        "Scene.cellbin.0000.dat",
        "Scene.cellbin.0010.dat",
        "Scene.cellbin.0020.dat",
    ]) {
        file.file_path = name.to_string();
    }
    let sparse = convert(sparse).unwrap();
    assert_eq!(sparse.agent_data.times, vec![0.0, 10.0, 20.0]);
    assert_eq!(sparse.agent_data.n_timesteps, Some(3));
}

// Python: test_input_file_error
#[test]
fn bad_input_files_are_errors() {
    let is_input_error = |result: Result<TrajectoryData, SimulariumError>| {
        matches!(result, Err(SimulariumError::InputData(_)))
    };

    // a data model that is not JSON
    let mut input = example();
    input.data_model_json = InputFileData::new("3\nH 0.0 0.0 0.0\n").unwrap();
    assert!(is_input_error(convert(input)));
    // JSON, but not a data model
    let mut input = example();
    input.data_model_json = InputFileData::new("{\"mcell\": {}}").unwrap();
    assert!(is_input_error(convert(input)));

    // the wrong folder: reaction data files also end in `.dat`
    let react_data = InputFileData::new("0 15\n1e-06 15\n")
        .unwrap()
        .with_path("a.World.dat");
    assert!(is_input_error(convert(McellData::new(
        data_model(),
        vec![react_data.clone()]
    ))));
    // ... even with a number in the right place they are not cellbin files
    assert!(is_input_error(convert(McellData::new(
        data_model(),
        vec![react_data.with_path("a.World.0.dat")]
    ))));

    // files without names cannot be placed in time
    let unnamed = InputFileData::new(read_bytes("mcell/Scene.cellbin.0.dat")).unwrap();
    assert!(is_input_error(convert(McellData::new(
        data_model(),
        vec![unnamed]
    ))));
    assert!(is_input_error(convert(McellData::new(
        data_model(),
        vec![]
    ))));

    // a truncated frame, cut at every possible length
    let bytes = read_bytes("mcell/Scene.cellbin.0.dat");
    let mut n_errors = 0;
    for length in 1..bytes.len() {
        let cut = InputFileData::new(&bytes[..length])
            .unwrap()
            .with_path("Scene.cellbin.0.dat");
        // must never panic; all cuts but those between two blocks are errors
        if is_input_error(convert(McellData::new(data_model(), vec![cut]))) {
            n_errors += 1;
        }
    }
    assert_eq!(n_errors, bytes.len() - 1 - 3);

    // a molecule type that the data model does not describe
    let mut bytes = 1u32.to_le_bytes().to_vec();
    bytes.extend([4, b'n', b'o', b'p', b'e', 0]);
    bytes.extend(3u32.to_le_bytes());
    bytes.extend([0u8; 12]);
    let unknown = InputFileData::new(bytes)
        .unwrap()
        .with_path("Scene.cellbin.0.dat");
    let input = McellData::new(data_model(), vec![unknown]);
    assert!(is_input_error(convert(input.clone())));
    // ... unless the display data gives its radius
    let mut display_data = IndexMap::new();
    display_data.insert(
        "nope".to_string(),
        DisplayData::new("Nope", DisplayType::Sphere).with_radius(2.0),
    );
    let data = convert(input.with_display_data(display_data)).unwrap();
    assert_eq!(data.agent_data.types[0], vec!["Nope".to_string()]);

    assert!(is_input_error(convert(
        example().with_nth_timestep_to_read(0)
    )));
}

// Python: test_callback_fn
#[test]
fn reports_progress() {
    let mut calls = Vec::new();
    {
        let mut progress = ProgressReporter::new(|fraction| calls.push(fraction), 0.0);
        McellConverter::read(example(), &mut progress).unwrap();
    }
    assert!(calls.len() > 1);
    let mut last = 0.0;
    for call in calls {
        assert!(call >= last && call <= 1.0);
        last = call;
    }
    assert_eq!(last, 1.0);
}

#[test]
fn converts_through_the_engine_registry() {
    assert_eq!(Engine::from_id("mcell"), Some(Engine::Mcell));
    let info = Engine::Mcell.info();
    assert_eq!(info.name, "MCell");
    let keys: Vec<&str> = info.input_files.iter().map(|file| file.key).collect();
    assert_eq!(keys, ["data_model_json", "binary_files"]);
    let options: Vec<&str> = info.options.iter().map(|option| option.key).collect();
    assert_eq!(
        options,
        [
            "nth_timestep_to_read",
            "surface_mol_rotation_angle",
            "random_seed"
        ]
    );

    // Three ways to name the frame files: the file's own path, the bare
    // file name as key, or the key with a `binary_files/` prefix.
    let mut generic = EngineInput::with_file("data_model_json", data_model());
    generic
        .files
        .insert("anything".to_string(), frame("Scene.cellbin.0.dat"));
    generic.files.insert(
        "Scene.cellbin.1.dat".to_string(),
        InputFileData::new(read_bytes("mcell/Scene.cellbin.1.dat")).unwrap(),
    );
    generic.files.insert(
        "binary_files/Scene.cellbin.2.dat".to_string(),
        InputFileData::new(read_bytes("mcell/Scene.cellbin.2.dat")).unwrap(),
    );
    generic.meta_data = MetaData::with_box_size([50.0; 3]);
    generic.display_data = display_data();
    generic
        .options
        .insert("surface_mol_rotation_angle".to_string(), json!(0.0));
    let via_registry = Engine::Mcell
        .convert(generic.clone(), &mut ProgressReporter::none())
        .unwrap();
    assert_eq!(via_registry, convert(input_with_display_data()).unwrap());

    // options: every 2nd step, a seed instead of a fixed angle
    let mut with_options = generic.clone();
    with_options.options = serde_json::Map::new();
    with_options
        .options
        .insert("nth_timestep_to_read".to_string(), json!(2));
    with_options
        .options
        .insert("random_seed".to_string(), json!(7));
    let typed = McellConverter::input_from_generic(with_options).unwrap();
    assert_eq!(typed.nth_timestep_to_read, 2);
    assert_eq!(typed.random_seed, 7);
    assert_eq!(typed.surface_mol_rotation_angle, None);
    assert_eq!(typed.binary_files.len(), 3);
    assert_eq!(typed.binary_files[1].file_path, "Scene.cellbin.1.dat");

    // bad options and missing files
    for (key, value) in [
        ("nth_timestep_to_read", json!(0)),
        ("nth_timestep_to_read", json!(1.5)),
        ("nth_timestep_to_read", json!("many")),
        ("random_seed", json!(-1)),
        ("random_seed", json!(4294967296u64)),
        ("surface_mol_rotation_angle", json!("north")),
    ] {
        let mut bad = generic.clone();
        bad.options.insert(key.to_string(), value.clone());
        assert!(
            matches!(
                McellConverter::input_from_generic(bad),
                Err(SimulariumError::Data(_))
            ),
            "{key} = {value}"
        );
    }
    let only_data_model = EngineInput::with_file("data_model_json", data_model());
    assert!(matches!(
        McellConverter::input_from_generic(only_data_model),
        Err(SimulariumError::MissingData(_))
    ));
    let only_frames = EngineInput::with_file("binary_files", frame("Scene.cellbin.0.dat"));
    assert!(matches!(
        McellConverter::input_from_generic(only_frames),
        Err(SimulariumError::MissingData(_))
    ));
}

// `convert_and_check` relies on the structural comparison helper; make sure
// it would catch a rotation angle that is off by a millionth of a radian.
#[test]
fn close_comparison_still_sees_differences() {
    let fixed = convert(example().with_surface_mol_rotation_angle(1.0)).unwrap();
    let other = convert(example().with_surface_mol_rotation_angle(1.000001)).unwrap();
    let to_value = |data: &TrajectoryData| {
        serde_json::to_value(format_trajectory_data(data).unwrap()).unwrap()
    };
    let result = std::panic::catch_unwind(|| {
        assert_json_close(&to_value(&fixed), &to_value(&other), "mcell");
    });
    assert!(result.is_err());
}
