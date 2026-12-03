//! The MEDYAN converter. Python: converters/test_medyan_converter.py.
//!
//! Every configuration of the Python test is converted here and compared
//! with the file Python wrote for it (`tests/data/golden/medyan_*.json` and
//! `.bin`); the literal expectations of the Python test are asserted as well.

mod common;

use common::{assert_matches_golden_json, read_bytes, read_text};
use indexmap::IndexMap;
use serde_json::json;
use simulariumio::file_format::SimulariumFile;
use simulariumio::medyan::{MedyanConverter, MedyanData};
use simulariumio::writers::{self, json::format_trajectory_data};
use simulariumio::{
    Converter, DisplayData, DisplayType, Engine, EngineInput, InputFileData, MetaData,
    ProgressReporter, SimulariumError, TrajectoryConverter, TrajectoryData,
};

fn file(name: &str) -> InputFileData {
    InputFileData::new(read_text(&format!("medyan/{name}")))
        .unwrap()
        .with_path(name)
}

fn read(input: MedyanData) -> Result<TrajectoryData, SimulariumError> {
    MedyanConverter::read(input, &mut ProgressReporter::none())
}

fn read_str(text: &str) -> Result<TrajectoryData, SimulariumError> {
    read(MedyanData::new(InputFileData::new(text).unwrap()))
}

/// Converts, checks JSON and binary against Python's files, and returns the
/// JSON structure for further assertions.
fn convert_and_check(input: MedyanData, golden_name: &str) -> SimulariumFile {
    let converter = TrajectoryConverter::new(read(input).unwrap());
    assert_matches_golden_json(&converter.to_json(true).unwrap(), golden_name, true);
    let binary = converter.to_binary(true).unwrap();
    assert!(
        binary[0] == read_bytes(&format!("golden/{golden_name}.bin")),
        "{golden_name}: binary differs from Python's"
    );
    format_trajectory_data(converter.data()).unwrap()
}

const ACTIN_RADIUS: f64 = 2.0;
const LINKER_RADIUS: f64 = 0.5;
/// The largest extent of test.traj (in y), without display data.
const MAX_RANGE: f64 = 868.5975965;

fn actin() -> IndexMap<i64, DisplayData> {
    let mut display_data = IndexMap::new();
    display_data.insert(
        0,
        DisplayData::new("Actin", DisplayType::Fiber)
            .with_radius(ACTIN_RADIUS)
            .with_color("#d71f5f")
            .unwrap(),
    );
    display_data
}

fn xlink() -> IndexMap<i64, DisplayData> {
    let mut display_data = IndexMap::new();
    display_data.insert(
        1,
        DisplayData::new("Xlink", DisplayType::Fiber)
            .with_radius(LINKER_RADIUS)
            .with_color("#0080ff")
            .unwrap(),
    );
    display_data
}

fn meta_data(scale_factor: Option<f64>) -> MetaData {
    MetaData {
        scale_factor,
        ..MetaData::with_box_size([1000.0, 1000.0, 500.0])
    }
}

/// test.traj with a box and display data for actin and one linker type.
fn input_with_display_data() -> MedyanData {
    MedyanData::new(file("test.traj"))
        .with_meta_data(meta_data(None))
        .with_filament_display_data(actin())
        .with_linker_display_data(xlink())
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

/// One fiber as the viewer's flat list of numbers: viz type, id, type index,
/// position, three rotations, radius, number of subpoint values, subpoints.
/// `points` are absolute coordinates; the fiber's position is their mean and
/// the subpoints are relative to it. Everything is moved by `translation`
/// and then scaled.
fn fiber(
    id: f64,
    type_index: f64,
    radius: f64,
    points: &[[f64; 3]],
    translation: [f64; 3],
    scale: f64,
) -> Vec<f64> {
    let mut center = [0.0; 3];
    for point in points {
        for axis in 0..3 {
            center[axis] += point[axis] / points.len() as f64;
        }
    }
    let mut data = vec![1001.0, id, type_index];
    data.extend([0, 1, 2].map(|axis| (center[axis] + translation[axis]) * scale));
    data.extend([0.0, 0.0, 0.0, radius * scale, (points.len() * 3) as f64]);
    for point in points {
        data.extend([0, 1, 2].map(|axis| (point[axis] - center[axis]) * scale));
    }
    data
}

/// The two filaments of the first frame of test.traj.
const FILAMENT_0: [[f64; 3]; 2] = [
    [454.3434234, 363.439226, 265.4405349],
    [519.7377041, 351.5737487, 180.312405],
];
const FILAMENT_1: [[f64; 3]; 2] = [
    [547.5943503, 280.3075619, 307.4127023],
    [535.194707, 173.0325428, 308.9355694],
];

fn first_frame(radius: f64, translation: [f64; 3], scale: f64) -> Vec<f64> {
    let mut data = fiber(0.0, 0.0, radius, &FILAMENT_0, translation, scale);
    data.extend(fiber(1.0, 0.0, radius, &FILAMENT_1, translation, scale));
    data
}

// Python: test_box_size_default, test_typeMapping_default,
// test_camera_setting_default
#[test]
fn defaults() {
    let result = convert_and_check(
        MedyanData::new(file("test.traj")).with_center(false),
        "medyan_default",
    );
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(info["size"], json!({"x": 100.0, "y": 100.0, "z": 100.0}));
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {"name": "filament0", "geometry": {"displayType": "FIBER"}},
            "1": {"name": "linker0", "geometry": {"displayType": "FIBER"}},
            "2": {"name": "linker1", "geometry": {"displayType": "FIBER"}},
            "3": {"name": "motor1", "geometry": {"displayType": "FIBER"}},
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
    assert_eq!(info["spatialUnits"]["name"], json!("nm"));
    assert_eq!(result.trajectory_info.total_steps, 2);
    assert_all_close(
        &result.spatial_data.bundle_data[0].data,
        &first_frame(1.0, [0.0; 3], 64.0 / MAX_RANGE),
    );
}

// Python: test_box_size_provided
#[test]
fn meta_data_provided() {
    let result = convert_and_check(
        MedyanData::new(file("test.traj"))
            .with_meta_data(meta_data(None))
            .with_center(false),
        "medyan_meta_data",
    );
    let scale = 64.0 / MAX_RANGE;
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(
        info["size"],
        json!({"x": 1000.0 * scale, "y": 1000.0 * scale, "z": 500.0 * scale})
    );
}

// Python: test_typeMapping_with_display_data, test_bundleData, test_agent_ids
#[test]
fn display_data_provided() {
    let result = convert_and_check(
        input_with_display_data().with_center(false),
        "medyan_display_data",
    );
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {"name": "Actin", "geometry": {"displayType": "FIBER", "color": "#d71f5f"}},
            "1": {"name": "linker0", "geometry": {"displayType": "FIBER"}},
            "2": {"name": "Xlink", "geometry": {"displayType": "FIBER", "color": "#0080ff"}},
            "3": {"name": "motor1", "geometry": {"displayType": "FIBER"}},
        })
    );
    let scale = 64.0 / (MAX_RANGE + 2.0 * LINKER_RADIUS);
    assert_all_close(
        &result.spatial_data.bundle_data[0].data,
        &first_frame(ACTIN_RADIUS, [0.0; 3], scale),
    );
    writers::check_agent_ids_are_unique_per_frame(&result).unwrap();
}

// Python: test_centered_data
#[test]
fn centered() {
    let result = convert_and_check(input_with_display_data(), "medyan_centered");
    let scale = 64.0 / (MAX_RANGE + 2.0 * LINKER_RADIUS);
    let translation = [-338.15649125, -432.79879825, -189.62899875];
    assert_all_close(
        &result.spatial_data.bundle_data[0].data,
        &first_frame(ACTIN_RADIUS, translation, scale),
    );
}

// Python: test_typeMapping_with_drawing_endpoints,
// test_bundleData_drawing_endpoints, test_agent_ids_drawing_endpoints
#[test]
fn endpoints_are_drawn_as_spheres() {
    let scale = 0.1;
    let result = convert_and_check(
        input_with_display_data()
            .with_meta_data(meta_data(Some(scale)))
            .with_agents_with_endpoints(vec!["Xlink".to_string()])
            .with_center(false),
        "medyan_endpoints",
    );
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {"name": "Actin", "geometry": {"displayType": "FIBER", "color": "#d71f5f"}},
            "1": {"name": "linker0", "geometry": {"displayType": "FIBER"}},
            "2": {"name": "Xlink", "geometry": {"displayType": "FIBER", "color": "#0080ff"}},
            "3": {"name": "Xlink End", "geometry": {"displayType": "SPHERE"}},
            "4": {"name": "motor1", "geometry": {"displayType": "FIBER"}},
        })
    );
    // The second frame: two filaments, linker0, then the Xlink with a
    // sphere at each end, then the motor.
    let data = &result.spatial_data.bundle_data[1].data;
    let ends = [
        [657.3317212, 421.4935263, 212.7250047],
        [662.1669685, 436.2944039, 182.6128889],
    ];
    let xlink_fiber = fiber(3.0, 2.0, LINKER_RADIUS, &ends, [0.0; 3], scale);
    let mut expected = xlink_fiber.clone();
    for (index, end) in ends.iter().enumerate() {
        expected.extend([1000.0, 4.0 + index as f64, 3.0]);
        expected.extend(end.map(|value| value * scale));
        expected.extend([0.0, 0.0, 0.0, 2.0 * LINKER_RADIUS * scale, 0.0]);
    }
    // where the Xlink starts: after a 6-point and a 5-point filament and a
    // 2-point linker, each with 11 values plus 3 per point
    let start = (11 + 18) + (11 + 15) + (11 + 6);
    assert_all_close(&data[start..start + expected.len()], &expected);
    // the motor comes after the end points and has the next free ID
    let motor = &data[start + expected.len()..];
    assert_eq!(&motor[..3], &[1001.0, 6.0, 4.0]);
    assert_eq!(motor.len(), 11 + 6);
    writers::check_agent_ids_are_unique_per_frame(&result).unwrap();
}

// Not in the Python tests: the larger example file with end points on a
// default-named motor and a user-named linker, a display type that is
// changed to FIBER, a hidden type, and `draw_fiber_points`.
#[test]
fn snapshot_example_file() {
    let mut linkers = IndexMap::new();
    linkers.insert(
        0,
        DisplayData::new("Xlink", DisplayType::Sphere).with_radius(3.0),
    );
    linkers.insert(2, DisplayData::new("Hidden", DisplayType::None));
    let input = MedyanData::new(file("snapshot.traj"))
        .with_linker_display_data(linkers)
        .with_agents_with_endpoints(vec!["motor1".to_string(), "Xlink".to_string()])
        .with_draw_fiber_points(true);
    let trajectory = read(input.clone()).unwrap();
    // like in Python, `draw_fiber_points` is not passed on
    assert!(!trajectory.agent_data.draw_fiber_points);
    assert_eq!(
        trajectory.agent_data.display_data["Xlink"].display_type,
        DisplayType::Fiber
    );
    assert_eq!(
        trajectory.agent_data.display_data["Hidden"].display_type,
        DisplayType::None
    );
    // frame 0: 2 filaments; frame 1: 2 filaments, 3 linkers (one with end
    // points), 1 motor with end points; frame 2: 1 filament, 4 linkers (two
    // with end points), 2 motors with end points
    assert_eq!(trajectory.agent_data.n_agents, vec![2, 10, 15]);
    let result = convert_and_check(input, "medyan_snapshot");
    writers::check_agent_ids_are_unique_per_frame(&result).unwrap();
}

// Python: test_input_file_error
#[test]
fn bad_input_is_an_error() {
    // the first lines of the frames lack the numbers of objects
    let result = read(MedyanData::new(file("malformed_medyan.traj")));
    assert!(matches!(result, Err(SimulariumError::InputData(_))));

    // a file of another format (Python uses an .xyz file)
    let result = read_str("3\ncomment line\nC 0.0 0.0 0.0\nH 1.0 0.0 0.0\nH 0.0 1.0 0.0\n");
    assert!(matches!(result, Err(SimulariumError::InputData(_))));
    // not text at all
    let binary = InputFileData::new(vec![0x89, b'H', b'D', b'F', 0xff, 0xfe]).unwrap();
    assert!(matches!(
        read(MedyanData::new(binary)),
        Err(SimulariumError::InputData(_))
    ));

    // further cases Python answers with an uncaught ValueError or IndexError
    for text in [
        "0 soon 1 0 0\nFILAMENT 0 0 2\n0 0 0 1 1 1\n", // time is not a number
        "0 0 1 0 0\nFILAMENT 0 0 2\n0 0 0 1 1 x\n",    // coordinate is not a number
        "0 0 1 0 0\nFILAMENT a 0 2\n0 0 0 1 1 1\n",    // ID is not a number
        "0 0 1 0 0\nFILAMENT 0 0\n0 0 0 1 1 1\n",      // number of points is missing
        "0 0 1 0 0\nFILAMENT 0 0 1\n0 0 0 1 1 1\n",    // more points than announced
        "0 0 1 0 0\nFILAMENT 0 0 2\n0 0 0 1 1 1\nLINKER 0 0\n0 0 0 1 1 1\n", // more objects
        "0 0 2 0 0\nFILAMENT 0 0 2\n0 0 0 1 1 1\n",    // fewer objects than announced
        "0 0 -1 0 0\n",                                // a negative count
        "\n\n",
    ] {
        let result = read_str(text);
        assert!(
            matches!(result, Err(SimulariumError::InputData(_))),
            "{text:?} gave {result:?}"
        );
    }
}

/// Python trusts the first line of each frame for the number of agents. If
/// another frame makes the tables wide enough, surplus objects are read and
/// then left out.
#[test]
fn objects_beyond_the_announced_number_are_dropped() {
    let text = "0 0 1 0 0\nFILAMENT 0 0 2\n0 0 0 1 1 1\nFILAMENT 1 0 2\n0 0 0 2 2 2\n\n\
                1 1 2 0 0\nFILAMENT 0 0 2\n0 0 0 1 1 1\nFILAMENT 1 0 2\n0 0 0 2 2 2\n";
    let trajectory = read_str(text).unwrap();
    assert_eq!(trajectory.agent_data.n_agents, vec![1, 2]);
    assert_eq!(trajectory.agent_data.types[0], vec!["filament0"]);
}

/// Objects the converter does not know (branchers) are skipped, line and
/// coordinates.
#[test]
fn other_objects_are_skipped() {
    let with = "0 0 1 0 0 1\nFILAMENT 0 0 2\n0 0 0 10 10 10\nBRANCHER 0 0\n500 500 500\n";
    let without = "0 0 1 0 0 1\nFILAMENT 0 0 2\n0 0 0 10 10 10\n";
    assert_eq!(read_str(with).unwrap(), read_str(without).unwrap());
}

#[test]
fn windows_line_endings_are_accepted() {
    let windows = read_text("medyan/test.traj").replace('\n', "\r\n");
    let expected = read(MedyanData::new(file("test.traj"))).unwrap();
    let actual = read_str(&windows).unwrap();
    assert_eq!(actual, expected);
}

// Python: test_callback_fn (there: called more than once, values strictly
// increasing and never above 1.0)
#[test]
fn progress_is_reported() {
    let mut calls: Vec<f64> = Vec::new();
    {
        let mut progress = ProgressReporter::new(|fraction| calls.push(fraction), 0.000000001);
        MedyanConverter::read(MedyanData::new(file("test.traj")), &mut progress).unwrap();
    }
    assert!(calls.len() > 1);
    let mut last = 0.0;
    for value in &calls {
        assert!(*value > last && *value <= 1.0, "{calls:?}");
        last = *value;
    }
    assert_eq!(last, 1.0);
}

/// The route a CLI or GUI takes: look the engine up by name, hand it generic
/// input, get the same result as the typed API.
#[test]
fn conversion_through_the_engine_registry() {
    let engine = Engine::from_id("medyan").unwrap();
    assert_eq!(engine, Engine::Medyan);
    let info = engine.info();
    assert_eq!(info.name, "MEDYAN");
    assert_eq!(info.input_files.len(), 1);
    assert!(info.input_files[0].required);
    let key = info.input_files[0].key;
    assert_eq!(key, "snapshot_file");
    let option_keys: Vec<&str> = info.options.iter().map(|option| option.key).collect();
    assert_eq!(
        option_keys,
        ["center", "agents_with_endpoints", "draw_fiber_points"]
    );
    // every documented default is valid JSON
    for option in info.options {
        serde_json::from_str::<serde_json::Value>(option.default).unwrap();
    }

    // The flat display data names the object kind and MEDYAN type ID.
    let generic_input = || {
        let mut input = EngineInput::with_file(key, file("test.traj"));
        input.meta_data = meta_data(None);
        input
            .display_data
            .insert("filament0".to_string(), actin()[&0].clone());
        input
            .display_data
            .insert("Linker1".to_string(), xlink()[&1].clone());
        input
    };

    // defaults: centered
    let converter =
        TrajectoryConverter::from_engine(engine, generic_input(), &mut ProgressReporter::none())
            .unwrap();
    assert_matches_golden_json(&converter.to_json(true).unwrap(), "medyan_centered", true);

    // every option given
    let mut input = generic_input();
    input.meta_data = meta_data(Some(0.1));
    input.options.insert("center".to_string(), json!(false));
    input
        .options
        .insert("agents_with_endpoints".to_string(), json!(["Xlink"]));
    input
        .options
        .insert("draw_fiber_points".to_string(), json!(true));
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    assert_matches_golden_json(&converter.to_json(true).unwrap(), "medyan_endpoints", true);

    // the required file is missing
    let result = engine.convert(EngineInput::default(), &mut ProgressReporter::none());
    assert_eq!(
        result.unwrap_err(),
        SimulariumError::MissingData(key.to_string())
    );
    // options of the wrong type, display data for an unknown kind of object
    for (option, value) in [
        ("center", json!("yes")),
        ("draw_fiber_points", json!(1)),
        ("agents_with_endpoints", json!("Xlink")),
        ("agents_with_endpoints", json!([1, 2])),
    ] {
        let mut input = generic_input();
        input.options.insert(option.to_string(), value);
        assert!(matches!(
            engine.convert(input, &mut ProgressReporter::none()),
            Err(SimulariumError::Data(_))
        ));
    }
    let mut input = generic_input();
    input.display_data.insert(
        "actin".to_string(),
        DisplayData::new("Actin", DisplayType::Fiber),
    );
    assert!(matches!(
        engine.convert(input, &mut ProgressReporter::none()),
        Err(SimulariumError::Data(_))
    ));
}
