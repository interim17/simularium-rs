//! The MD converter. Python: converters/test_md_converter.py.
//!
//! Every configuration of the Python test is converted here and compared,
//! byte for byte, with the file Python (with MDAnalysis 2.9.0) wrote for it:
//! `tests/data/golden/md_*.json` and `.bin`. The literal expectations of the
//! Python test are asserted as well. Four more configurations
//! (`md_pdb*`) cover PDB input, which the Python test does not, using the
//! hand-made `tests/data/md/waters.pdb` and `waters.xyz`.

mod common;

use common::{assert_matches_golden_json, read_bytes, read_text};
use indexmap::IndexMap;
use serde_json::{Value, json};
use simulariumio::md::{BondGuessing, MdConverter, MdData, MdFormat};
use simulariumio::{
    Converter, DisplayData, DisplayType, Engine, EngineInput, InputFileData, MetaData,
    ProgressReporter, SimulariumError, TrajectoryConverter, TrajectoryData, UnitData,
};

fn file(name: &str) -> InputFileData {
    InputFileData::new(read_text(&format!("md/{name}")))
        .unwrap()
        .with_path(name)
}

fn example() -> MdData {
    MdData::new(file("example.xyz"))
}

fn convert(input: MdData) -> Result<TrajectoryData, SimulariumError> {
    MdConverter::read(input, &mut ProgressReporter::none())
}

/// Converts, checks JSON and binary against Python's files, and returns the
/// JSON as a tree for further assertions.
fn convert_and_check(input: MdData, golden_name: &str) -> Value {
    let converter = TrajectoryConverter::new(convert(input).unwrap());
    let json = converter.to_json(true).unwrap();
    assert_matches_golden_json(&json, golden_name, true);
    let binary = converter.to_binary(true).unwrap();
    assert!(
        binary[0] == read_bytes(&format!("golden/{golden_name}.bin")),
        "{golden_name}: binary differs from Python's"
    );
    serde_json::from_str(&json).unwrap()
}

/// The numbers of one frame.
fn frame_data(result: &Value, frame: usize) -> Vec<f64> {
    result["spatialData"]["bundleData"][frame]["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_f64().unwrap())
        .collect()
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

fn display_data() -> IndexMap<String, DisplayData> {
    let mut display_data = IndexMap::new();
    display_data.insert(
        "type_27".to_string(),
        DisplayData::new("A", DisplayType::Sphere)
            .with_radius(2.0)
            .with_color("#dfdacd")
            .unwrap(),
    );
    display_data.insert(
        "H".to_string(),
        DisplayData::new("Hydrogen", DisplayType::Sphere),
    );
    display_data
}

fn water_display_data() -> IndexMap<String, DisplayData> {
    let mut display_data = IndexMap::new();
    display_data.insert(
        "O".to_string(),
        DisplayData::new("Oxygen", DisplayType::Sphere)
            .with_color("#ff0000")
            .unwrap(),
    );
    display_data.insert(
        "HW1".to_string(),
        DisplayData::new("First hydrogen", DisplayType::Sphere).with_radius(0.5),
    );
    display_data.insert(
        "bond".to_string(),
        DisplayData::new("Bond", DisplayType::Fiber).with_radius(0.1),
    );
    display_data
}

/// Automatically scaled based on the data's max range plus radii.
const AUTO_SCALE_FACTOR: f64 = 64.0 / (77.630733 - -76.247199 + 2.0);

// Python: test_box_size_default, test_camera_setting_default,
// test_timeUnits_default, test_spatialUnits_default, test_typeMapping_default
#[test]
fn defaults() {
    let result = convert_and_check(example(), "md_default");
    let info = &result["trajectoryInfo"];
    assert_eq!(info["size"], json!({"x": 100.0, "y": 100.0, "z": 100.0}));
    assert_eq!(
        info["cameraDefault"],
        json!({
            "position": {"x": 0.0, "y": 0.0, "z": 120.0},
            "lookAtPosition": {"x": 0.0, "y": 0.0, "z": 0.0},
            "upVector": {"x": 0.0, "y": 1.0, "z": 0.0},
            "fovDegrees": 75.0,
        })
    );
    assert_eq!(info["timeUnits"], json!({"magnitude": 1.0, "name": "s"}));
    let expected_units = UnitData::new("m", 1.0 / AUTO_SCALE_FACTOR).unwrap();
    assert_eq!(
        info["spatialUnits"],
        json!({"magnitude": expected_units.magnitude(), "name": "m"})
    );
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {"name": "T#type_27", "geometry": {"displayType": "SPHERE"}},
            "1": {"name": "H#H", "geometry": {"displayType": "SPHERE", "color": "#FFFFFF"}},
        })
    );
    assert_eq!(info["totalSteps"], 3);
}

// Python: test_timeUnits_provided, test_spatialUnits_provided
#[test]
fn provided_units() {
    let result = convert_and_check(
        example()
            .with_time_units(UnitData::new("ms", 2.0).unwrap())
            .with_spatial_units(UnitData::new("nm", 1.0).unwrap()),
        "md_unit_data",
    );
    let info = &result["trajectoryInfo"];
    assert_eq!(info["timeUnits"], json!({"magnitude": 2.0, "name": "ms"}));
    let expected_units = UnitData::new("nm", 1.0 / AUTO_SCALE_FACTOR).unwrap();
    assert_eq!(
        info["spatialUnits"],
        json!({"magnitude": expected_units.magnitude(), "name": "nm"})
    );
}

// Python: test_box_size_provided
#[test]
fn provided_box_size_is_scaled() {
    let result = convert_and_check(
        example().with_meta_data(MetaData {
            scale_factor: Some(0.1),
            ..MetaData::with_box_size([200.0, 200.0, 100.0])
        }),
        "md_meta_data",
    );
    let size = &result["trajectoryInfo"]["size"];
    assert_all_close(
        &["x", "y", "z"].map(|axis| size[axis].as_f64().unwrap()),
        &[20.0, 20.0, 10.0],
    );
}

/// Python: `first_frame_data` and `third_frame_data`.
fn expected_frames() -> [Vec<f64>; 2] {
    let s = AUTO_SCALE_FACTOR;
    let frame = |first: [f64; 3], third: [f64; 3]| {
        // viz type, id, type, x, y, z, 3 rotations, radius, n subpoints
        let mut data = vec![1000.0, 0.0, 0.0];
        data.extend(first.map(|value| value * s));
        data.extend([0.0, 0.0, 0.0, 2.0 * s, 0.0]);
        data.extend([1000.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0 * s, 0.0]);
        data.extend([1000.0, 2.0, 1.0]);
        data.extend(third.map(|value| value * s));
        data.extend([0.0, 0.0, 0.0, 1.1 * s, 0.0]);
        data
    };
    [
        frame(
            [42.5153656, -22.60795784, 61.2903785],
            [-50.82551575, 77.530733, 15.79362011],
        ),
        frame(
            [46.47307968, -19.95725441, 62.3116684],
            [-21.31980515, -76.14720154, -13.58427906],
        ),
    ]
}

// Python: test_typeMapping_provided, test_bundleData, test_agent_ids
#[test]
fn provided_display_data() {
    let result = convert_and_check(
        example().with_display_data(display_data()),
        "md_display_data",
    );
    assert_eq!(
        result["trajectoryInfo"]["typeMapping"],
        json!({
            "0": {"name": "A", "geometry": {"displayType": "SPHERE", "color": "#dfdacd"}},
            "1": {"name": "Hydrogen", "geometry": {"displayType": "SPHERE", "color": "#FFFFFF"}},
        })
    );
    let [first, third] = expected_frames();
    assert_all_close(&frame_data(&result, 0), &first);
    assert_all_close(&frame_data(&result, 2), &third);
}

// Python: test_bundleData (every nth timestep, n = 2)
#[test]
fn every_second_timestep() {
    let result = convert_and_check(
        example()
            .with_display_data(display_data())
            .with_nth_timestep_to_read(2),
        "md_nth_timestep",
    );
    let [first, third] = expected_frames();
    assert_eq!(result["trajectoryInfo"]["totalSteps"], 2);
    assert_all_close(&frame_data(&result, 0), &first);
    assert_all_close(&frame_data(&result, 1), &third);
    // the time of a frame is its number in the file
    assert_eq!(result["spatialData"]["bundleData"][1]["time"], 2.0);

    // more than the number of frames: only the first is read
    let single = convert(example().with_nth_timestep_to_read(10)).unwrap();
    assert_eq!(single.agent_data.times, [0.0]);
    assert!(matches!(
        convert(example().with_nth_timestep_to_read(0)),
        Err(SimulariumError::Data(_))
    ));
}

fn guessing_with_radius_for_t() -> BondGuessing {
    let mut settings = BondGuessing::default();
    settings.vdwradii.insert("T".to_string(), 90.0);
    settings
}

// Python: test_draw_bonds
#[test]
fn guessed_bonds_are_drawn_as_fibers() {
    let result = convert_and_check(
        example()
            .with_guess_bonds(guessing_with_radius_for_t())
            .with_draw_bonds(true),
        "md_bonds",
    );
    #[rustfmt::skip]
    let expected = [
        1000.0, 0.0, 0.0, // first atom
        17.455860176109592, -9.282322881315764, 25.164461444822095,
        0.0, 0.0, 0.0, 0.410577680081599, 0.0,
        1000.0, 1.0, 0.0, // second atom
        0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.410577680081599, 0.0,
        1000.0, 2.0, 1.0, // third atom
        -20.86782234438291, 31.832387751607193, 6.484507904672457,
        0.0, 0.0, 0.0, 0.4516354480897589, 0.0,
        1001.0, 3.0, 2.0, // bond agent, at the midpoint of the atoms
        8.727930088054796, -4.641161440657882, 12.582230722411047,
        0.0, 0.0, 0.0, 0.7883091457566701, 6.0,
        8.727930088054796, -4.641161440657882, 12.582230722411047, // start (first atom)
        -8.727930088054796, 4.641161440657882, -12.582230722411047, // end (second atom)
    ];
    assert_all_close(&frame_data(&result, 0), &expected);
    assert_eq!(
        result["trajectoryInfo"]["typeMapping"]["2"],
        json!({"name": "bond", "geometry": {"displayType": "FIBER"}})
    );

    // Guessing needs a radius for every atom type; "T" is not an element.
    let error = convert(
        example()
            .with_guess_bonds(BondGuessing::default())
            .with_draw_bonds(true),
    )
    .unwrap_err();
    assert!(matches!(error, SimulariumError::Data(_)));
    assert!(error.to_string().contains("vdwradii"), "{error}");

    // Bonds that are guessed but not drawn change nothing.
    let not_drawn = convert(example().with_guess_bonds(guessing_with_radius_for_t())).unwrap();
    assert_eq!(not_drawn, convert(example()).unwrap());
    // Drawing bonds when there are none adds no agents (Python crashes).
    let none = convert(example().with_draw_bonds(true)).unwrap();
    assert_eq!(none.agent_data.n_agents, [3, 3, 3]);
}

// Not in the Python test: a PDB file, one frame per MODEL.
#[test]
fn pdb_models_are_timesteps() {
    let result = convert_and_check(MdData::new(file("waters.pdb")), "md_pdb");
    let info = &result["trajectoryInfo"];
    assert_eq!(info["totalSteps"], 3);
    // elements are guessed from the atom NAMES, not read from the file's
    // element column
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {"name": "O#OW", "geometry": {"displayType": "SPHERE", "color": "#FF0D0D"}},
            "1": {"name": "H#HW1", "geometry": {"displayType": "SPHERE", "color": "#FFFFFF"}},
            "2": {"name": "H#HW2", "geometry": {"displayType": "SPHERE", "color": "#FFFFFF"}},
            "3": {"name": "NA#NA", "geometry": {"displayType": "SPHERE", "color": "#AB5CF2"}},
        })
    );
}

// Not in the Python test: bonds from CONECT records, display data by
// element, by atom name and for bonds.
#[test]
fn pdb_conect_records_are_bonds() {
    let result = convert_and_check(
        MdData::new(file("waters.pdb"))
            .with_draw_bonds(true)
            .with_display_data(water_display_data()),
        "md_pdb_bonds",
    );
    // Two upstream quirks show here (and match Python's file): display data
    // given for an ELEMENT renames its atoms but its colour is not used
    // (oxygen is Jmol's red, not #ff0000); and display data for "bond" sets
    // the bonds' radius but not their name.
    assert_eq!(
        result["trajectoryInfo"]["typeMapping"],
        json!({
            "0": {"name": "Oxygen#OW", "geometry": {"displayType": "SPHERE", "color": "#FF0D0D"}},
            "1": {"name": "First hydrogen", "geometry": {"displayType": "SPHERE", "color": "#FFFFFF"}},
            "2": {"name": "H#HW2", "geometry": {"displayType": "SPHERE", "color": "#FFFFFF"}},
            "3": {"name": "NA#NA", "geometry": {"displayType": "SPHERE", "color": "#AB5CF2"}},
            "4": {"name": "bond", "geometry": {"displayType": "FIBER"}},
        })
    );
    // 7 atoms and the 2 listed bonds of the first water
    let trajectory = convert(MdData::new(file("waters.pdb")).with_draw_bonds(true)).unwrap();
    assert_eq!(trajectory.agent_data.n_agents, [9, 9, 9]);
}

// Not in the Python test: guessed bonds are added to the listed ones.
#[test]
fn pdb_guessed_bonds_join_the_listed_ones() {
    let input = || {
        MdData::new(file("waters.pdb"))
            .with_guess_bonds(BondGuessing::default())
            .with_draw_bonds(true)
    };
    convert_and_check(input().with_nth_timestep_to_read(2), "md_pdb_guess_bonds");
    // 7 atoms, 2 listed bonds, 2 guessed for the second water
    assert_eq!(convert(input()).unwrap().agent_data.n_agents, [11, 11, 11]);
}

// Not in the Python test: atoms from one file, positions from another
// (Python: `Universe("waters.pdb", "waters.xyz")`).
#[test]
fn positions_from_a_second_file() {
    let input = || {
        MdData::new(file("waters.pdb"))
            .with_trajectory_file(file("waters.xyz"))
            .with_draw_bonds(true)
            .with_display_data(water_display_data())
    };
    let result = convert_and_check(input(), "md_pdb_with_xyz");
    assert_eq!(result["trajectoryInfo"]["totalSteps"], 4);

    // the two files must agree on the number of atoms
    let mismatch = MdData::new(file("waters.pdb")).with_trajectory_file(file("example.xyz"));
    assert!(matches!(
        convert(mismatch),
        Err(SimulariumError::InputData(_))
    ));
}

#[test]
fn formats_are_detected_or_given() {
    let expected = convert(example()).unwrap();
    // no file name: detected from the contents
    let unnamed = || InputFileData::new(read_text("md/example.xyz")).unwrap();
    assert_eq!(convert(MdData::new(unnamed())).unwrap(), expected);
    // a misleading name, overridden
    let misnamed = unnamed().with_path("example.pdb");
    assert_eq!(
        convert(MdData::new(misnamed).with_file_format(MdFormat::Xyz)).unwrap(),
        expected
    );
    // binary MD formats are rejected by name
    for name in ["traj.dcd", "traj.xtc", "traj.trr"] {
        let error = convert(MdData::new(unnamed().with_path(name))).unwrap_err();
        assert!(matches!(error, SimulariumError::InputData(_)));
        let format = name.rsplit_once('.').unwrap().1.to_uppercase();
        assert!(error.to_string().contains(&format), "{error}");
    }
}

#[test]
fn malformed_input_is_an_input_error() {
    let inputs: [(&str, &[u8]); 5] = [
        ("cut_short.xyz", b"3\n frame 0\nH 1 2 3\n"),
        ("not_a_number.xyz", b"1\n frame 0\nH 1 two 3\n"),
        ("no_count.xyz", b"frame 0\nH 1 2 3\n"),
        ("binary.xyz", &[0xff, 0xfe, 0x00, 0x01]),
        (
            "short_line.pdb",
            b"ATOM      1  N   ALA A   1      11.104\n",
        ),
    ];
    for (name, contents) in inputs {
        let input = MdData::new(InputFileData::new(contents).unwrap().with_path(name));
        assert!(
            matches!(convert(input), Err(SimulariumError::InputData(_))),
            "{name}"
        );
    }
}

// Python: test_callback_fn
#[test]
fn progress_is_reported() {
    let mut calls = Vec::new();
    {
        let mut progress = ProgressReporter::new(|fraction| calls.push(fraction), 1e-9);
        MdConverter::read(example(), &mut progress).unwrap();
    }
    assert!(calls.len() > 1);
    // strictly increasing, never above 1.0 (100%)
    assert!(calls.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(
        calls
            .iter()
            .all(|fraction| *fraction > 0.0 && *fraction <= 1.0)
    );
}

/// The route a CLI or GUI takes: look the engine up by name, hand it generic
/// input, get the same result as the typed API.
#[test]
fn conversion_through_the_engine_registry() {
    let engine = Engine::from_id("md").unwrap();
    let info = engine.info();
    let file_keys: Vec<&str> = info.input_files.iter().map(|spec| spec.key).collect();
    assert_eq!(file_keys, ["md_file", "trajectory_file"]);
    assert!(info.input_files[0].required && !info.input_files[1].required);
    // every option's default is valid JSON
    for option in info.options {
        assert!(
            serde_json::from_str::<Value>(option.default).is_ok(),
            "{}",
            option.key
        );
    }

    // every option at once
    let mut input = EngineInput::with_file("md_file", file("waters.pdb"));
    input
        .files
        .insert("trajectory_file".to_string(), file("waters.xyz"));
    input.display_data = water_display_data();
    input.time_units = Some(UnitData::new("ps", 1.0).unwrap());
    input.spatial_units = Some(UnitData::new("angstrom", 1.0).unwrap());
    for (key, value) in [
        ("nth_timestep_to_read", json!(2)),
        ("draw_bonds", json!(true)),
        ("guess_bonds", json!(true)),
        ("vdwradii", json!({"O": 1.6})),
        ("fudge_factor", json!(0.6)),
        ("lower_bound", json!(0.2)),
        ("file_format", json!("PDB")),
        ("trajectory_format", json!("auto")),
    ] {
        input.options.insert(key.to_string(), value);
    }
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    let mut vdwradii = IndexMap::new();
    vdwradii.insert("O".to_string(), 1.6);
    let typed = MdData::new(file("waters.pdb"))
        .with_trajectory_file(file("waters.xyz"))
        .with_file_format(MdFormat::Pdb)
        .with_display_data(water_display_data())
        .with_time_units(UnitData::new("ps", 1.0).unwrap())
        .with_spatial_units(UnitData::new("angstrom", 1.0).unwrap())
        .with_nth_timestep_to_read(2)
        .with_draw_bonds(true)
        .with_guess_bonds(BondGuessing {
            vdwradii,
            fudge_factor: 0.6,
            lower_bound: 0.2,
        });
    assert_eq!(converter.data(), &convert(typed).unwrap());

    // defaults: the same as the typed defaults, and as Python's output
    let input = EngineInput::with_file("md_file", file("example.xyz"));
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    assert_matches_golden_json(&converter.to_json(true).unwrap(), "md_default", true);

    // the required file is missing
    let result = engine.convert(EngineInput::default(), &mut ProgressReporter::none());
    assert_eq!(
        result.unwrap_err(),
        SimulariumError::MissingData("md_file".to_string())
    );
    // options of the wrong type or out of range
    for (key, value) in [
        ("nth_timestep_to_read", json!(0)),
        ("nth_timestep_to_read", json!(1.5)),
        ("draw_bonds", json!("yes")),
        ("file_format", json!(3)),
        ("vdwradii", json!([1.0])),
        ("vdwradii", json!({"T": "big"})),
    ] {
        let mut input = EngineInput::with_file("md_file", file("example.xyz"));
        input.options.insert("guess_bonds".to_string(), json!(true));
        input.options.insert(key.to_string(), value);
        assert!(
            matches!(
                engine.convert(input, &mut ProgressReporter::none()),
                Err(SimulariumError::Data(_))
            ),
            "{key}"
        );
    }
    // an unsupported format, by option
    let mut input = EngineInput::with_file("md_file", file("example.xyz"));
    input
        .options
        .insert("file_format".to_string(), json!("dcd"));
    let error = engine
        .convert(input, &mut ProgressReporter::none())
        .unwrap_err();
    assert!(error.to_string().contains("DCD"), "{error}");
}
