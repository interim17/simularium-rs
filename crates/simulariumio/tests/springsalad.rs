//! The SpringSaLaD converter. Python: converters/test_springsalad_converter.py.
//!
//! Every configuration of the Python test is converted here and compared
//! with the file Python wrote for it (`tests/data/golden/springsalad_*.json`
//! and `.bin`); the literal expectations of the Python test are asserted as
//! well. Not ported: `test_scaling`, which patches a constant at run time.

mod common;

use common::{assert_matches_golden_json, read_bytes, read_text};
use indexmap::IndexMap;
use serde_json::json;
use simulariumio::file_format::SimulariumFile;
use simulariumio::springsalad::{SpringsaladConverter, SpringsaladData};
use simulariumio::writers::{self, json::format_trajectory_data};
use simulariumio::{
    Converter, DisplayData, DisplayType, Engine, EngineInput, InputFileData, MetaData,
    ProgressReporter, SimulariumError, TrajectoryConverter, TrajectoryData, UnitData,
};

fn file(name: &str) -> InputFileData {
    InputFileData::new(read_text(&format!("springsalad/{name}")))
        .unwrap()
        .with_path(name)
}

fn read(input: SpringsaladData) -> Result<TrajectoryData, SimulariumError> {
    SpringsaladConverter::read(input, &mut ProgressReporter::none())
}

/// Converts, checks JSON and binary against Python's files, and returns the
/// JSON structure for further assertions.
fn convert_and_check(input: SpringsaladData, golden_name: &str) -> SimulariumFile {
    let converter = TrajectoryConverter::new(read(input).unwrap());
    assert_matches_golden_json(&converter.to_json(true).unwrap(), golden_name, true);
    let binary = converter.to_binary(true).unwrap();
    assert!(
        binary[0] == read_bytes(&format!("golden/{golden_name}.bin")),
        "{golden_name}: binary differs from Python's"
    );
    format_trajectory_data(converter.data()).unwrap()
}

fn display_data() -> IndexMap<String, DisplayData> {
    let mut display_data = IndexMap::new();
    display_data.insert(
        "GREEN".to_string(),
        DisplayData::new("A", DisplayType::Obj)
            .with_radius(10.0)
            .with_url("a.obj")
            .with_color("#dfdacd")
            .unwrap(),
    );
    display_data.insert(
        "RED".to_string(),
        DisplayData::new("B", DisplayType::Sphere)
            .with_color("#0080ff")
            .unwrap(),
    );
    display_data
}

fn meta_data(scale_factor: Option<f64>) -> MetaData {
    MetaData {
        scale_factor,
        ..MetaData::with_box_size([100.0, 100.0, 10.0])
    }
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

/// The first four agents of the first frame of test.txt, as the viewer's
/// flat list of numbers, before scaling: viz type, id, type index, x, y, z,
/// three rotations, radius, number of subpoints.
fn first_frame(green_radius: f64, scale: f64) -> Vec<f64> {
    let agents = [
        (
            100000000.0,
            0.0,
            [-23.515194, 41.677663, -2.872943],
            green_radius,
        ),
        (
            100010000.0,
            0.0,
            [-11.726563, 37.363461, -4.71813],
            green_radius,
        ),
        (100200001.0, 1.0, [-3.749313, 6.674895, -5.0], 2.0),
        (100200000.0, 2.0, [-3.749313, 6.674895, 0.0], 2.0),
    ];
    let mut data = Vec::new();
    for (id, type_index, position, radius) in agents {
        data.extend([1000.0, id, type_index]);
        data.extend(position.map(|value| value * scale));
        data.extend([0.0, 0.0, 0.0, radius * scale, 0.0]);
    }
    data
}

// Python: test_box_size_default, test_camera_setting_default,
// test_typeMapping_default
#[test]
fn defaults() {
    let result = convert_and_check(
        SpringsaladData::new(file("test.txt")).with_draw_bonds(false),
        "springsalad_default",
    );
    // the scale that brings the example's extent to the viewer's maximum size
    let auto_scale_factor = 64.0 / 70.985562;
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    // the box in the file is 100 x 100 x 100
    let size = 100.0 * auto_scale_factor;
    assert_eq!(info["size"], json!({"x": size, "y": size, "z": size}));
    assert_eq!(
        info["cameraDefault"],
        json!({
            "position": {"x": 0.0, "y": 0.0, "z": 120.0},
            "lookAtPosition": {"x": 0.0, "y": 0.0, "z": 0.0},
            "upVector": {"x": 0.0, "y": 1.0, "z": 0.0},
            "fovDegrees": 75.0,
        })
    );
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {"name": "GREEN", "geometry": {"displayType": "SPHERE"}},
            "1": {"name": "RED", "geometry": {"displayType": "SPHERE"}},
            "2": {"name": "GRAY", "geometry": {"displayType": "SPHERE"}},
        })
    );
    assert_eq!(info["timeUnits"], json!({"magnitude": 1.0, "name": "s"}));
    let expected_units = UnitData::new("nm", 1.0 / auto_scale_factor).unwrap();
    assert_eq!(
        info["spatialUnits"],
        json!({"magnitude": expected_units.magnitude(), "name": expected_units.name()})
    );
    assert_eq!(result.trajectory_info.total_steps, 2);
    // Python: test_scaling (there with a patched maximum of 50 instead of 64)
    assert_all_close(
        &result.spatial_data.bundle_data[0].data,
        &first_frame(2.0, auto_scale_factor),
    );
}

// Python: test_box_size_provided
#[test]
fn meta_data_provided() {
    let result = convert_and_check(
        SpringsaladData::new(file("test.txt")).with_meta_data(meta_data(Some(0.1))),
        "springsalad_meta_data",
    );
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(
        info["size"],
        json!({"x": 100.0 * 0.1, "y": 100.0 * 0.1, "z": 10.0 * 0.1})
    );
}

// Python: test_typeMapping_provided, test_bundleData, test_agent_ids
#[test]
fn display_data_provided() {
    let result = convert_and_check(
        SpringsaladData::new(file("test.txt"))
            .with_meta_data(meta_data(Some(0.1)))
            .with_display_data(display_data())
            .with_draw_bonds(false),
        "springsalad_display_data",
    );
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {"name": "A", "geometry": {"displayType": "OBJ", "url": "a.obj", "color": "#dfdacd"}},
            "1": {"name": "B", "geometry": {"displayType": "SPHERE", "color": "#0080ff"}},
            "2": {"name": "GRAY", "geometry": {"displayType": "SPHERE"}},
        })
    );
    assert_all_close(
        &result.spatial_data.bundle_data[0].data,
        &first_frame(10.0, 0.1),
    );
    writers::check_agent_ids_are_unique_per_frame(&result).unwrap();
}

// Python: test_typeMapping_bonds, test_bundleData_bonds, test_agent_ids_bonds
#[test]
fn bonds_are_drawn_as_fibers() {
    let result = convert_and_check(
        SpringsaladData::new(file("test.txt"))
            .with_meta_data(meta_data(None))
            .with_display_data(display_data()),
        "springsalad_draw_bonds",
    );
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {"name": "A", "geometry": {"displayType": "OBJ", "url": "a.obj", "color": "#dfdacd"}},
            "1": {"name": "B", "geometry": {"displayType": "SPHERE", "color": "#0080ff"}},
            "2": {"name": "GRAY", "geometry": {"displayType": "SPHERE"}},
            "3": {"name": "Link", "geometry": {"displayType": "FIBER"}},
        })
    );
    // the GREEN radius of 10 widens the extent by 8
    let scale = 64.0 / 78.985562;
    let mut expected = first_frame(10.0, scale);
    // the fifth agent: the bond between the third and the fourth, as a
    // fiber positioned halfway with its two points relative to that
    expected.extend([1001.0, 0.0, 3.0]);
    expected.extend([-3.749313, 6.674895, -2.5].map(|value| value * scale));
    expected.extend([0.0, 0.0, 0.0, scale, 6.0]);
    expected.extend([0.0, 0.0, 2.5, 0.0, 0.0, -2.5].map(|value| value * scale));
    assert_all_close(&result.spatial_data.bundle_data[0].data, &expected);
    writers::check_agent_ids_are_unique_per_frame(&result).unwrap();
}

// Not in the Python tests: the second example file (two bonds per frame,
// particles that come and go), all defaults.
#[test]
fn second_example_file() {
    let result = convert_and_check(
        SpringsaladData::new(file("Simulation0_SIM_VIEW_Run0.txt")),
        "springsalad_sim_view",
    );
    assert_eq!(result.spatial_data.bundle_data.len(), 2);
}

// Python: test_input_file_error
#[test]
fn bad_input_is_an_error() {
    // a link to a particle that does not exist
    let broken = SpringsaladData::new(file("springsalad_broken_link.txt"));
    let error = read(broken.clone()).unwrap_err();
    assert!(matches!(error, SimulariumError::InputData(_)), "{error:?}");
    assert!(
        error
            .to_string()
            .contains("try converting without drawing bonds")
    );
    // ... which is fine as long as bonds are not drawn
    assert!(read(broken.with_draw_bonds(false)).is_ok());

    // a file of the wrong type entirely (Python uses an HDF5 file; any
    // non-text bytes do)
    let binary = InputFileData::new(vec![
        0x89, b'H', b'D', b'F', 0x0d, 0x0a, 0x1a, 0x0a, 0xff, 0xfe,
    ])
    .unwrap();
    assert!(matches!(
        read(SpringsaladData::new(binary)),
        Err(SimulariumError::InputData(_))
    ));

    // further cases Python answers with an uncaught ValueError or
    // IndexError, or by silently filing the particle under the last frame
    for text in [
        "ID 1 2.0 A 0 0 0\nSceneNumber 0 CurrentTime 0.0\n", // particle before any scene
        "SceneNumber 0 CurrentTime\n",                       // no time
        "SceneNumber 0 CurrentTime soon\n",                  // time is not a number
        "SceneNumber 0 CurrentTime 0.0\nID 1 2.0 A 0 0\n",   // a coordinate is missing
        "SceneNumber 0 CurrentTime 0.0\nID 1 2.0 A 0 0 z\n", // coordinate is not a number
        "SceneNumber 0 CurrentTime 0.0\nID 1.5 2.0 A 0 0 0\n", // ID is not an integer
        "SceneNumber 0 CurrentTime 0.0\nID 1 2.0 A 0 0 0\nLink 1 :\n", // half a link
        "xsize wide\n",
        "just some text that is not SpringSaLaD output at all\n",
        "\n\n",
    ] {
        let result = read(SpringsaladData::new(InputFileData::new(text).unwrap()));
        assert!(
            matches!(result, Err(SimulariumError::InputData(_))),
            "{text:?} gave {result:?}"
        );
    }
}

#[test]
fn windows_line_endings_are_accepted() {
    let windows = read_text("springsalad/test.txt").replace('\n', "\r\n");
    let expected = read(SpringsaladData::new(file("test.txt"))).unwrap();
    let actual = read(SpringsaladData::new(InputFileData::new(windows).unwrap())).unwrap();
    assert_eq!(actual, expected);
}

/// Without size lines in the file and without a box size from the user,
/// Python's box is all zeros; so is ours.
#[test]
fn file_without_box_size() {
    let text = "SceneNumber 0 CurrentTime 0.5\nID 7 2.0 A 1.0 2.0 3.0\n";
    let trajectory = read(SpringsaladData::new(InputFileData::new(text).unwrap())).unwrap();
    assert_eq!(trajectory.meta_data.box_size, Some([0.0; 3]));
    assert_eq!(trajectory.agent_data.times, vec![0.5]);
    assert_eq!(trajectory.agent_data.unique_ids[(0, 0)], 7);
}

// Python: test_callback_fn (there: called more than once, values strictly
// increasing and never above 1.0)
#[test]
fn progress_is_reported() {
    let mut calls: Vec<f64> = Vec::new();
    {
        let mut progress = ProgressReporter::new(|fraction| calls.push(fraction), 0.000000001);
        SpringsaladConverter::read(SpringsaladData::new(file("test.txt")), &mut progress).unwrap();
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
    let engine = Engine::from_id("springsalad").unwrap();
    assert_eq!(engine, Engine::Springsalad);
    let info = engine.info();
    assert_eq!(info.name, "SpringSaLaD");
    assert_eq!(info.input_files.len(), 1);
    assert!(info.input_files[0].required);
    let key = info.input_files[0].key;
    assert_eq!(key, "sim_view_txt_file");
    let option_keys: Vec<&str> = info.options.iter().map(|option| option.key).collect();
    assert_eq!(option_keys, ["draw_bonds"]);

    // defaults: bonds are drawn
    let mut input = EngineInput::with_file(key, file("test.txt"));
    input.meta_data = meta_data(None);
    input.display_data = display_data();
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    assert_matches_golden_json(
        &converter.to_json(true).unwrap(),
        "springsalad_draw_bonds",
        true,
    );

    // every setting given; units are fixed by the engine and ignored
    let mut input = EngineInput::with_file(key, file("test.txt"));
    input.meta_data = meta_data(Some(0.1));
    input.display_data = display_data();
    input.time_units = Some(UnitData::new("ns", 1.0).unwrap());
    input.spatial_units = Some(UnitData::new("m", 1.0).unwrap());
    input.plots = vec![json!({"layout": {"title": "a plot"}})];
    input.options.insert("draw_bonds".to_string(), json!(false));
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    let typed = SpringsaladData::new(file("test.txt"))
        .with_meta_data(meta_data(Some(0.1)))
        .with_display_data(display_data())
        .with_draw_bonds(false);
    let mut expected = read(typed).unwrap();
    expected.plots = vec![json!({"layout": {"title": "a plot"}})];
    assert_eq!(converter.data(), &expected);

    // the required file is missing
    let result = engine.convert(EngineInput::default(), &mut ProgressReporter::none());
    assert_eq!(
        result.unwrap_err(),
        SimulariumError::MissingData(key.to_string())
    );
    // an option of the wrong type
    let mut input = EngineInput::with_file(key, file("test.txt"));
    input.options.insert("draw_bonds".to_string(), json!("yes"));
    assert!(matches!(
        engine.convert(input, &mut ProgressReporter::none()),
        Err(SimulariumError::Data(_))
    ));
}
