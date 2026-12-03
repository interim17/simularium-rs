//! The Smoldyn converter. Python: converters/test_smoldyn_converter.py and
//! test_from_dict.py::test_smoldyn_from_dict.
//!
//! Every configuration of the Python test is converted here and compared
//! with the file Python wrote for it (`tests/data/golden/smoldyn_*.json` and
//! `.bin`); the literal expectations of the Python test are asserted as well.

mod common;

use common::{assert_matches_golden_json, read_bytes, read_text};
use indexmap::IndexMap;
use serde_json::json;
use simulariumio::file_format::SimulariumFile;
use simulariumio::smoldyn::{SmoldynConverter, SmoldynData};
use simulariumio::writers::{self, json::format_trajectory_data};
use simulariumio::{
    Converter, DisplayData, DisplayType, Engine, EngineInput, InputFileData, MetaData,
    ProgressReporter, SimulariumError, TrajectoryConverter, TrajectoryData, UnitData,
};

fn file(name: &str) -> InputFileData {
    InputFileData::new(read_text(&format!("smoldyn/{name}")))
        .unwrap()
        .with_path(name)
}

fn convert(input: SmoldynData) -> TrajectoryData {
    SmoldynConverter::read(input, &mut ProgressReporter::none()).unwrap()
}

/// Converts, checks JSON and binary against Python's files, and returns the
/// JSON structure for further assertions.
fn convert_and_check(input: SmoldynData, golden_name: &str) -> SimulariumFile {
    let converter = TrajectoryConverter::new(convert(input));
    assert_matches_golden_json(&converter.to_json(true).unwrap(), golden_name, true);
    let binary = converter.to_binary(true).unwrap();
    assert!(
        binary[0] == read_bytes(&format!("golden/{golden_name}.bin")),
        "{golden_name}: binary differs from Python's"
    );
    format_trajectory_data(converter.data()).unwrap()
}

fn display_data_2d() -> IndexMap<String, DisplayData> {
    let mut display_data = IndexMap::new();
    display_data.insert(
        "S(solution)".to_string(),
        DisplayData::new("S", DisplayType::Obj)
            .with_radius(0.01)
            .with_url("s.obj")
            .with_color("#dfdacd")
            .unwrap(),
    );
    display_data.insert(
        "E(front)".to_string(),
        DisplayData::new("E", DisplayType::Sphere)
            .with_radius(0.1)
            .with_color("#0080ff")
            .unwrap(),
    );
    display_data.insert(
        "ES(front)".to_string(),
        DisplayData::new("ES", DisplayType::Sphere),
    );
    display_data
}

fn display_data_3d() -> IndexMap<String, DisplayData> {
    let mut display_data = IndexMap::new();
    display_data.insert(
        "green(solution)".to_string(),
        DisplayData::new("Green", DisplayType::Sphere)
            .with_radius(2.0)
            .with_color("#dfdacd")
            .unwrap(),
    );
    display_data
}

fn input_3d(center: bool) -> SmoldynData {
    SmoldynData::new(file("example_3D.txt"))
        .with_meta_data(MetaData {
            scale_factor: Some(1.5),
            ..MetaData::with_box_size([100.0; 3])
        })
        .with_display_data(display_data_3d())
        .with_spatial_units(UnitData::meters())
        .with_center(center)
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

/// The scale that brings the example's extent (coordinates plus radius 1.0)
/// to the viewer's minimum size.
const AUTO_SCALE_FACTOR: f64 = 4.0 / (0.844989 + 1.0 - (-0.8748 - 1.0));

// Python: test_box_size_default, test_typeMapping_default,
// test_camera_setting_default, test_timeUnits_default, test_spatialUnits_default
#[test]
fn defaults() {
    let result = convert_and_check(
        SmoldynData::new(file("example_data.txt")).with_center(false),
        "smoldyn_default",
    );
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(info["size"], json!({"x": 100.0, "y": 100.0, "z": 100.0}));
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {"name": "S(solution)", "geometry": {"displayType": "SPHERE"}},
            "1": {"name": "E(front)", "geometry": {"displayType": "SPHERE"}},
            "2": {"name": "ES(front)", "geometry": {"displayType": "SPHERE"}},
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
    assert_eq!(info["timeUnits"], json!({"magnitude": 1.0, "name": "s"}));
    let expected_units = UnitData::new("m", 1.0 / AUTO_SCALE_FACTOR).unwrap();
    assert_eq!(
        info["spatialUnits"],
        json!({"magnitude": expected_units.magnitude(), "name": expected_units.name()})
    );
    // the example file holds a single time step
    assert_eq!(result.trajectory_info.total_steps, 1);
    assert_eq!(result.trajectory_info.time_step_size, 0.0);

    // centering is the default
    convert_and_check(
        SmoldynData::new(file("example_data.txt")),
        "smoldyn_default_centered",
    );
    convert_and_check(SmoldynData::new(file("example_2D.txt")), "smoldyn_2d_file");
}

// Python: test_box_size_provided
#[test]
fn provided_box_size_is_scaled() {
    let input = SmoldynData::new(file("example_data.txt"))
        .with_meta_data(MetaData::with_box_size([2.0, 2.0, 0.1]));
    let result = convert_and_check(input, "smoldyn_meta_data");
    let size = result.trajectory_info.size.unwrap();
    assert_eq!(
        [size.x, size.y, size.z],
        [
            2.0 * AUTO_SCALE_FACTOR,
            2.0 * AUTO_SCALE_FACTOR,
            0.1 * AUTO_SCALE_FACTOR
        ]
    );
}

// Python: test_timeUnits_provided, test_spatialUnits_provided
#[test]
fn provided_units() {
    let input = SmoldynData::new(file("example_data.txt"))
        .with_time_units(UnitData::new("ns", 1.0).unwrap())
        .with_spatial_units(UnitData::new("nm", 1.0).unwrap());
    let result = convert_and_check(input, "smoldyn_unit_data");
    let time_units = result.trajectory_info.time_units.unwrap();
    assert_eq!(
        (time_units.magnitude, time_units.name.as_str()),
        (1.0, "ns")
    );
    let expected = UnitData::new("nm", 1.0 / AUTO_SCALE_FACTOR).unwrap();
    let spatial_units = result.trajectory_info.spatial_units.unwrap();
    assert_eq!(
        (spatial_units.magnitude, spatial_units.name.as_str()),
        (expected.magnitude(), expected.name())
    );
}

// Python: test_typeMapping_with_display_data, test_bundleData, test_agent_ids
#[test]
fn provided_display_data() {
    let input = SmoldynData::new(file("example_data.txt"))
        .with_meta_data(MetaData::with_box_size([2.0, 2.0, 0.1]))
        .with_display_data(display_data_2d())
        .with_center(false);
    let result = convert_and_check(input, "smoldyn_display_data");
    assert_eq!(
        serde_json::to_value(&result.trajectory_info.type_mapping).unwrap(),
        json!({
            "0": {"name": "S", "geometry": {"displayType": "OBJ", "url": "s.obj", "color": "#dfdacd"}},
            "1": {"name": "E", "geometry": {"displayType": "SPHERE", "color": "#0080ff"}},
            "2": {"name": "ES", "geometry": {"displayType": "SPHERE"}},
        })
    );
    // scale the largest extent (coordinates plus radii) to the viewer's minimum size
    let (s_radius, e_radius) = (0.01, 0.1);
    let scale = 4.0 / (0.666775 + 1.0 + 0.8748 + s_radius);
    let expected = [
        1000.0,
        500.0,
        0.0,
        -0.8748 * scale,
        -0.451012 * scale,
        0.0,
        0.0,
        0.0,
        0.0,
        s_radius * scale,
        0.0,
        1000.0,
        600.0,
        1.0,
        0.844989 * scale,
        -0.534784 * scale,
        0.0,
        0.0,
        0.0,
        0.0,
        e_radius * scale,
        0.0,
        // default radius = 1.0 * scale factor
        1000.0,
        606.0,
        2.0,
        0.666775 * scale,
        0.745259 * scale,
        0.0,
        0.0,
        0.0,
        0.0,
        scale,
        0.0,
    ];
    assert_all_close(&result.spatial_data.bundle_data[0].data, &expected);
    let size = result.trajectory_info.size.unwrap();
    assert_all_close(
        &[size.x, size.y, size.z],
        &[2.0 * scale, 2.0 * scale, 0.1 * scale],
    );
    writers::check_agent_ids_are_unique_per_frame(&result).unwrap();
}

// Python: test_typeMapping_with_3D_data, test_box_size_provided_scaled, test_bundleData_3D
#[test]
fn three_dimensional_data() {
    let result = convert_and_check(input_3d(false), "smoldyn_3d");
    assert_eq!(
        serde_json::to_value(&result.trajectory_info.type_mapping).unwrap(),
        json!({
            "0": {"name": "Green", "geometry": {"displayType": "SPHERE", "color": "#dfdacd"}},
            "1": {"name": "red(solution)", "geometry": {"displayType": "SPHERE"}},
        })
    );
    let size = result.trajectory_info.size.unwrap();
    assert_eq!([size.x, size.y, size.z], [150.0, 150.0, 150.0]);
    let s = 1.5;
    let expected = [
        1000.0,
        130.0,
        0.0,
        23.4545 * s,
        49.2404 * s,
        12.29 * s,
        0.0,
        0.0,
        0.0,
        2.0 * s,
        0.0,
        1000.0,
        129.0,
        0.0,
        83.9871 * s,
        56.5501 * s,
        33.9238 * s,
        0.0,
        0.0,
        0.0,
        2.0 * s,
        0.0,
        1000.0,
        100.0,
        1.0,
        20.0 * s,
        30.0 * s,
        20.0 * s,
        0.0,
        0.0,
        0.0,
        1.0 * s,
        0.0,
        1000.0,
        99.0,
        1.0,
        20.0 * s,
        30.0 * s,
        20.0 * s,
        0.0,
        0.0,
        0.0,
        1.0 * s,
        0.0,
    ];
    assert_all_close(&result.spatial_data.bundle_data[0].data, &expected);
}

// Python: test_centered_data
#[test]
fn centered_data() {
    let result = convert_and_check(input_3d(true), "smoldyn_3d_centered");
    let s = 1.5;
    let t = [-52.49355, -43.73305, -23.1069];
    let expected = [
        1000.0,
        130.0,
        0.0,
        (23.4545 + t[0]) * s,
        (49.2404 + t[1]) * s,
        (12.29 + t[2]) * s,
        0.0,
        0.0,
        0.0,
        2.0 * s,
        0.0,
        1000.0,
        129.0,
        0.0,
        (83.9871 + t[0]) * s,
        (56.5501 + t[1]) * s,
        (33.9238 + t[2]) * s,
        0.0,
        0.0,
        0.0,
        2.0 * s,
        0.0,
        1000.0,
        100.0,
        1.0,
        (20.0 + t[0]) * s,
        (30.0 + t[1]) * s,
        (20.0 + t[2]) * s,
        0.0,
        0.0,
        0.0,
        1.0 * s,
        0.0,
        1000.0,
        99.0,
        1.0,
        (20.0 + t[0]) * s,
        (30.0 + t[1]) * s,
        (20.0 + t[2]) * s,
        0.0,
        0.0,
        0.0,
        1.0 * s,
        0.0,
    ];
    assert_all_close(&result.spatial_data.bundle_data[0].data, &expected);
}

// Python: test_input_file_error
#[test]
fn malformed_input_is_an_input_error() {
    let read = |input: InputFileData| {
        SmoldynConverter::read(SmoldynData::new(input), &mut ProgressReporter::none())
    };

    // malformed_smoldyn.txt is missing a column for some agents
    let error = read(file("malformed_smoldyn.txt")).unwrap_err();
    assert!(matches!(error, SimulariumError::InputData(_)));
    assert!(error.to_string().contains("listmols"), "{error}");

    // a file of the wrong type entirely (Python uses an HDF5 file; any
    // non-text bytes do)
    let binary = InputFileData::new(vec![
        0x89, b'H', b'D', b'F', 0x0d, 0x0a, 0x1a, 0x0a, 0xff, 0xfe,
    ])
    .unwrap();
    assert!(matches!(read(binary), Err(SimulariumError::InputData(_))));

    // further cases Python answers with an uncaught ValueError or IndexError
    for text in [
        "S(solution) 1 2 500\n",      // molecules before any time line
        "x y\nS(solution) 1 2 500\n", // time is not a number
        "0 0\nS(solution) a 2 500\n", // coordinate is not a number
        "0 0\nS(solution) 1 2 5.5\n", // ID is not an integer
        "just some text that is not smoldyn output at all\n",
        "\n\n",
    ] {
        let result = read(InputFileData::new(text).unwrap());
        assert!(
            matches!(result, Err(SimulariumError::InputData(_))),
            "{text:?} gave {result:?}"
        );
    }
}

#[test]
fn blank_lines_and_windows_line_endings_are_accepted() {
    let text = read_text("smoldyn/example_data.txt");
    let windows = text.replace('\n', "\r\n") + "\r\n\r\n";
    let expected = convert(SmoldynData::new(file("example_data.txt")));
    let actual = convert(SmoldynData::new(InputFileData::new(windows).unwrap()));
    assert_eq!(actual, expected);
}

// Python: test_callback_fn (there: called more than once, values strictly
// increasing and never above 1.0)
#[test]
fn progress_is_reported() {
    let mut calls: Vec<f64> = Vec::new();
    {
        let mut progress = ProgressReporter::new(|fraction| calls.push(fraction), 0.000000001);
        SmoldynConverter::read(SmoldynData::new(file("example_2D.txt")), &mut progress).unwrap();
    }
    assert!(calls.len() > 1);
    let mut last = 0.0;
    for value in &calls {
        assert!(*value > last && *value <= 1.0, "{calls:?}");
        last = *value;
    }
    assert_eq!(last, 1.0);

    // a coarser interval reports less often
    let mut coarse = 0;
    {
        let mut progress = ProgressReporter::new(|_| coarse += 1, 0.5);
        SmoldynConverter::read(SmoldynData::new(file("example_2D.txt")), &mut progress).unwrap();
    }
    assert!(
        coarse >= 1 && coarse < calls.len(),
        "{coarse} of {}",
        calls.len()
    );
}

/// The route a CLI or GUI takes: look the engine up by name, hand it generic
/// input, get the same result as the typed API.
#[test]
fn conversion_through_the_engine_registry() {
    let engine = Engine::from_id("smoldyn").unwrap();
    let info = engine.info();
    assert_eq!(info.input_files.len(), 1);
    let key = info.input_files[0].key;

    let mut input = EngineInput::with_file(key, file("example_3D.txt"));
    input.meta_data = MetaData {
        scale_factor: Some(1.5),
        ..MetaData::with_box_size([100.0; 3])
    };
    input.display_data = display_data_3d();
    input.options.insert("center".to_string(), json!(false));
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    assert_eq!(converter.data(), &convert(input_3d(false)));
    assert_matches_golden_json(&converter.to_json(true).unwrap(), "smoldyn_3d", true);

    // the required file is missing
    let result = engine.convert(EngineInput::default(), &mut ProgressReporter::none());
    assert_eq!(
        result.unwrap_err(),
        SimulariumError::MissingData(key.to_string())
    );
    // an option of the wrong type
    let mut input = EngineInput::with_file(key, file("example_3D.txt"));
    input.options.insert("center".to_string(), json!("yes"));
    assert!(matches!(
        engine.convert(input, &mut ProgressReporter::none()),
        Err(SimulariumError::Data(_))
    ));
}

// Python: test_from_dict.py::test_smoldyn_from_dict
#[test]
fn smoldyn_data_from_dict() {
    let contents = "0 0\nS(solution) -0.8748 -0.451012 500\nS(solution) 0.63683 0.445285 499\n\
                    E(front) 0.844989 -0.534784 600\n0.01 0\nS(solution) -0.813601 -0.465024 500\n";
    let full = json!({
        "trajectoryTitle": "title",
        "fileContents": {"fileContents": contents},
        "metaData": {
            "size": {"x": 10.0, "y": 11.0, "z": 12.0},
            "trajectoryTitle": "title",
            "scaleFactor": 2.0,
            "cameraPosition": {"x": "1.0", "y": "25.0"},
            "lookAtPosition": {"y": "111.9"},
            "upVector": {"y": "9.0"},
            "fovDegrees": "25.0",
        },
        "displayData": {
            "0": {"key0": {"name": "name0", "radius": "1.2", "url": "test.obj"}},
            "1": {"key1": {"name": "name1"}},
        },
        "timeUnits": {"magnitude": 2.0, "name": "microsecond"},
        "spatialUnits": {"magnitude": 0.1, "name": "millimeter"},
    });
    let result = SmoldynData::from_dict(&full).unwrap();

    let mut display_data = IndexMap::new();
    display_data.insert(
        "key0".to_string(),
        DisplayData::new("name0", DisplayType::Sphere)
            .with_radius(1.2)
            .with_url("test.obj"),
    );
    display_data.insert(
        "key1".to_string(),
        DisplayData::new("name1", DisplayType::Sphere).with_radius(1.0),
    );
    let mut meta_data = MetaData::with_box_size([10.0, 11.0, 12.0]);
    meta_data.scale_factor = Some(2.0);
    meta_data.trajectory_title = "title".to_string();
    meta_data.camera_defaults.position = [1.0, 25.0, 120.0];
    meta_data.camera_defaults.look_at_position = [0.0, 111.9, 0.0];
    meta_data.camera_defaults.up_vector = [0.0, 9.0, 0.0];
    meta_data.camera_defaults.fov_degrees = 25.0;
    let expected = SmoldynData::new(InputFileData::new(contents).unwrap())
        .with_meta_data(meta_data)
        .with_display_data(display_data)
        .with_time_units(UnitData::new("microsecond", 2.0).unwrap())
        .with_spatial_units(UnitData::new("millimeter", 0.1).unwrap());
    assert_eq!(result, expected);

    // at the minimum, file contents must be provided
    let minimal =
        SmoldynData::from_dict(&json!({"fileContents": {"fileContents": contents}})).unwrap();
    assert_eq!(
        minimal,
        SmoldynData::new(InputFileData::new(contents).unwrap())
    );
    assert!(matches!(
        SmoldynData::from_dict(&json!({})),
        Err(SimulariumError::Data(_))
    ));
    assert!(matches!(
        SmoldynData::from_dict(&json!({"fileContents": {"filePath": "a.txt"}})),
        Err(SimulariumError::Data(_))
    ));
}
