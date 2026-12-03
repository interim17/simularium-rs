//! The Cytosim converter. Python: converters/test_cytosim_converter.py.
//!
//! Every configuration of the Python test is converted here and compared
//! with the file Python wrote for it (`tests/data/golden/cytosim_*.json` and
//! `.bin`); the literal expectations of the Python test are asserted as well.

mod common;

use common::{assert_matches_golden_json, read_bytes, read_text};
use indexmap::IndexMap;
use serde_json::json;
use simulariumio::cytosim::{CytosimConverter, CytosimData, CytosimObjectInfo};
use simulariumio::file_format::SimulariumFile;
use simulariumio::writers::{self, json::format_trajectory_data};
use simulariumio::{
    Converter, DisplayData, DisplayType, Engine, EngineInput, InputFileData, MetaData,
    ProgressReporter, SimulariumError, TrajectoryConverter, TrajectoryData, UnitData,
};

/// The folder of the four-file example.
const ASTER: &str = "aster_pull3D_couples_actin_solid_3_frames";

fn file(name: &str) -> InputFileData {
    InputFileData::new(read_text(&format!("cytosim/{name}")))
        .unwrap()
        .with_path(name)
}

fn info(name: &str) -> CytosimObjectInfo {
    CytosimObjectInfo::new(file(name))
}

fn read(input: CytosimData) -> Result<TrajectoryData, SimulariumError> {
    CytosimConverter::read(input, &mut ProgressReporter::none())
}

/// Input with a single fiber report given as text.
fn fibers_from_text(text: &str) -> CytosimData {
    CytosimData::new().with_object(
        "fibers",
        CytosimObjectInfo::new(InputFileData::new(text).unwrap()),
    )
}

/// Converts, checks JSON and binary against Python's files, and returns the
/// JSON structure for further assertions.
fn convert_and_check(input: CytosimData, golden_name: &str) -> SimulariumFile {
    let converter = TrajectoryConverter::new(read(input).unwrap());
    assert_matches_golden_json(&converter.to_json(true).unwrap(), golden_name, true);
    let binary = converter.to_binary(true).unwrap();
    assert!(
        binary[0] == read_bytes(&format!("golden/{golden_name}.bin")),
        "{golden_name}: binary differs from Python's"
    );
    format_trajectory_data(converter.data()).unwrap()
}

/// The small fiber example of the Python tests.
fn three_fibers() -> CytosimData {
    CytosimData::new().with_object("fibers", info("3_fibers_3_frames.txt"))
}

/// The example with all four kinds of object.
fn aster() -> CytosimData {
    CytosimData::new()
        .with_object("fibers", info(&format!("{ASTER}/fiber_points.txt")))
        .with_object("solids", info(&format!("{ASTER}/solids.txt")))
        .with_object("singles", info(&format!("{ASTER}/singles.txt")))
        .with_object("couples", info(&format!("{ASTER}/couples.txt")))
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
/// the subpoints are relative to it.
fn fiber(id: f64, type_index: f64, radius: f64, points: &[[f64; 3]], scale: f64) -> Vec<f64> {
    let mut center = [0.0; 3];
    for point in points {
        for axis in 0..3 {
            center[axis] += point[axis] / points.len() as f64;
        }
    }
    let mut data = vec![1001.0, id, type_index];
    data.extend(center.map(|value| value * scale));
    data.extend([0.0, 0.0, 0.0, radius * scale, (points.len() * 3) as f64]);
    for point in points {
        data.extend([0, 1, 2].map(|axis| (point[axis] - center[axis]) * scale));
    }
    data
}

// Python: test_box_size_default, test_typeMapping_default
#[test]
fn defaults() {
    let result = convert_and_check(three_fibers(), "cytosim_default");
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(info["size"], json!({"x": 100.0, "y": 100.0, "z": 100.0}));
    assert_eq!(
        info["typeMapping"],
        json!({"0": {"name": "fiber0", "geometry": {"displayType": "FIBER"}}})
    );
    assert_eq!(info["timeUnits"], json!({"magnitude": 1.0, "name": "s"}));
    assert_eq!(result.trajectory_info.total_steps, 2);
    let times: Vec<f64> = result
        .spatial_data
        .bundle_data
        .iter()
        .map(|frame| frame.time)
        .collect();
    assert_eq!(times, vec![0.1, 0.2]);
}

// Python: test_box_size_provided
#[test]
fn meta_data_provided() {
    let scale = 1000.0;
    let result = convert_and_check(
        three_fibers().with_meta_data(MetaData {
            scale_factor: Some(scale),
            ..MetaData::with_box_size([0.5, 0.3, 0.4])
        }),
        "cytosim_meta_data",
    );
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(
        info["size"],
        json!({"x": 0.5 * scale, "y": 0.3 * scale, "z": 0.4 * scale})
    );
    let expected_units = UnitData::new("µm", 1.0 / scale).unwrap();
    assert_eq!(
        info["spatialUnits"],
        json!({"magnitude": expected_units.magnitude(), "name": expected_units.name()})
    );
}

// Python: test_typeMapping_provided, test_bundleData, test_agent_ids
#[test]
fn display_data_provided() {
    let radius = 0.001;
    let mut display_data = IndexMap::new();
    display_data.insert(
        0,
        DisplayData::new("fiber", DisplayType::Fiber)
            .with_radius(radius)
            .with_color("#d71f5f")
            .unwrap(),
    );
    let input = CytosimData::new()
        .with_meta_data(MetaData::with_box_size([0.5, 0.3, 0.4]))
        .with_object(
            "fibers",
            info("3_fibers_3_frames.txt").with_display_data(display_data),
        );
    let result = convert_and_check(input, "cytosim_display_data");
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(
        info["typeMapping"],
        json!({"0": {"name": "fiber", "geometry": {"displayType": "FIBER", "color": "#d71f5f"}}})
    );
    // the scale that brings the example's extent to the viewer's minimum size
    let scale = 4.0 / (0.00808633 - -0.39575567);
    let frames = [
        [
            vec![
                [-0.00370929, 0.110164, -0.400052],
                [-0.00970537, 0.110184, -0.391947],
                [-0.0157378, 0.110304, -0.38387],
            ],
            vec![
                [0.03944, -0.0604351, -0.344994],
                [0.0378824, -0.05056, -0.347361],
                [0.0363195, -0.0406802, -0.349704],
                [0.0347773, -0.030804, -0.352077],
                [0.033265, -0.0209349, -0.354497],
                [0.0318441, -0.0110556, -0.356932],
            ],
        ],
        [
            vec![
                [-0.00569782, 0.129971, -0.393008],
                [-0.0152907, 0.127437, -0.394796],
                [-0.0248686, 0.124766, -0.396463],
            ],
            vec![
                [0.0190975, -0.0446282, -0.345032],
                [0.0287449, -0.0412174, -0.345948],
                [0.0384093, -0.0378622, -0.346891],
                [0.0480874, -0.0345692, -0.347909],
                [0.0577825, -0.0313358, -0.348956],
                [0.0674886, -0.0281453, -0.350033],
            ],
        ],
    ];
    for (frame, fibers) in frames.iter().enumerate() {
        let mut expected = fiber(1.0, 0.0, radius, &fibers[0], scale);
        expected.extend(fiber(2.0, 0.0, radius, &fibers[1], scale));
        assert_all_close(&result.spatial_data.bundle_data[frame].data, &expected);
    }
    writers::check_agent_ids_are_unique_per_frame(&result).unwrap();
}

// Python: test_parse_dimensions, test_aster_data
#[test]
fn four_kinds_of_objects() {
    let scale = 10.0;
    let input = aster().with_meta_data(MetaData {
        scale_factor: Some(scale),
        ..MetaData::default()
    });
    let trajectory = read(input.clone()).unwrap();
    // Python's test_parse_dimensions: 3 steps, room for 19 agents (more
    // than the 17 there are, see `parse_object_dimensions`), 18 subpoints
    let dimensions = trajectory.agent_data.get_dimensions();
    assert_eq!(
        (
            dimensions.total_steps,
            dimensions.max_agents,
            dimensions.max_subpoints
        ),
        (3, 19, 18)
    );
    // 5 fibers, 3 solids, 6 singles, 3 couples
    assert_eq!(trajectory.agent_data.n_agents, vec![17, 17, 17]);
    assert_eq!(trajectory.agent_data.times, vec![0.0, 0.05, 0.1]);
    // Solid 1 keeps its ID only if no fiber has it: fibers took 1, 2, 3, 13
    // and 14, so the solids 1, 2, 3 become 4, 5, 6, and so on.
    assert_eq!(
        trajectory.agent_data.unique_ids.row(0)[..17],
        [1, 2, 3, 13, 14, 4, 5, 6, 7, 8, 9, 101, 102, 103, 10, 11, 12]
    );
    assert_eq!(
        trajectory.agent_data.types[0],
        [
            "fiber1", "fiber1", "fiber1", "fiber2", "fiber2", "solid1", "solid2", "solid2",
            "single2", "single2", "single2", "single1", "single1", "single1", "couple1", "couple1",
            "couple1"
        ]
    );

    let result = convert_and_check(input, "cytosim_aster");
    // the first two fibers of the first frame
    let mut expected = fiber(
        1.0,
        0.0,
        1.0,
        &[
            [0.3693, 0.3680, 0.1678],
            [0.3055, 0.4387, 0.1984],
            [0.2417, 0.5093, 0.2290],
            [0.1778, 0.5800, 0.2595],
            [0.1140, 0.6507, 0.2901],
        ],
        scale,
    );
    expected.extend(fiber(
        2.0,
        0.0,
        1.0,
        &[
            [0.3693, 0.3680, 0.1678],
            [0.3720, 0.2711, 0.1922],
            [0.3746, 0.1741, 0.2166],
            [0.3773, 0.0772, 0.2410],
        ],
        scale,
    ));
    assert_all_close(
        &result.spatial_data.bundle_data[0].data[..49],
        &expected[..49],
    );
    writers::check_agent_ids_are_unique_per_frame(&result).unwrap();
}

/// Display data for the "aster_options" golden file.
fn aster_fiber_display_data() -> IndexMap<i64, DisplayData> {
    let mut fibers = IndexMap::new();
    // a sphere is not a way to draw a fiber: it is changed to FIBER
    fibers.insert(1, DisplayData::new("microtubule", DisplayType::Sphere));
    fibers.insert(
        2,
        DisplayData::new("actin", DisplayType::Fiber)
            .with_radius(0.01)
            .with_color("#d71f5f")
            .unwrap(),
    );
    fibers
}

fn dynein() -> DisplayData {
    DisplayData::new("dynein", DisplayType::Sphere)
        .with_radius(0.02)
        .with_color("#0080ff")
        .unwrap()
}

// Not in the Python tests: every option at a non-default value.
#[test]
fn all_options() {
    let mut singles = IndexMap::new();
    singles.insert(1, dynein());
    let input = CytosimData::new()
        .with_draw_fiber_points(true)
        .with_object(
            "fibers",
            info(&format!("{ASTER}/fiber_points.txt"))
                .with_display_data(aster_fiber_display_data()),
        )
        .with_object(
            "solids",
            // the solid's second point instead of its center
            info(&format!("{ASTER}/solids.txt")).with_position_indices([5, 6, 7]),
        )
        .with_object(
            "singles",
            info(&format!("{ASTER}/singles.txt")).with_display_data(singles),
        )
        .with_object("couples", info(&format!("{ASTER}/couples.txt")));
    let trajectory = read(input.clone()).unwrap();
    assert!(trajectory.agent_data.draw_fiber_points);
    assert_eq!(
        trajectory.agent_data.display_data["microtubule"].display_type,
        DisplayType::Fiber
    );
    let result = convert_and_check(input, "cytosim_aster_options");
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(
        info["typeMapping"]["0"],
        json!({"name": "microtubule", "geometry": {"displayType": "FIBER"}})
    );
}

// Not in the Python tests: fibers of up to 183 points. numpy adds up long
// arrays pairwise rather than front to back, which changes the last digits
// of a fiber's center; the output must match all the same.
#[test]
fn long_fibers() {
    let input = CytosimData::new().with_object("fibers", info("long_fibers.txt"));
    let result = convert_and_check(input, "cytosim_long_fibers");
    assert_eq!(result.trajectory_info.total_steps, 2);
    // 11 values, then 3 per point
    assert_eq!(
        result.spatial_data.bundle_data[0].data[10],
        (183 * 3) as f64
    );
}

// Python: test_input_file_error
#[test]
fn bad_input_is_an_error() {
    // fibers before the first frame, and too many of them
    let malformed = CytosimData::new().with_object("fibers", info("malformed_cytosim.txt"));
    assert!(matches!(
        read(malformed),
        Err(SimulariumError::InputData(_))
    ));

    // a file of the wrong type entirely (Python uses a MATLAB file; any
    // non-text bytes do)
    let binary = InputFileData::new(vec![b'M', b'A', b'T', 0x00, 0xff, 0xfe, 0x0a]).unwrap();
    let wrong_file = CytosimData::new().with_object("fibers", CytosimObjectInfo::new(binary));
    assert!(matches!(
        read(wrong_file),
        Err(SimulariumError::InputData(_))
    ));

    // no objects at all
    assert!(matches!(
        read(CytosimData::new()),
        Err(SimulariumError::InputData(_))
    ));

    for text in [
        "% fiber f0:1\n 1 0 0 0\n",                    // no frame
        "% frame 0\n 1 0 0 0\n",                       // point before any fiber
        "% frame 0\n% time soon\n",                    // time is not a number
        "% frame 0\n% time\n",                         // no time
        "% frame 0\n% fiber\n",                        // no fiber name
        "% frame 0\n% fiber f0\n 1 0 0 0\n",           // no fiber ID
        "% frame 0\n% fiber fx:1\n 1 0 0 0\n",         // type is not a number
        "% frame 0\n% fiber f0:1\n 1 0 0\n",           // a coordinate is missing
        "% frame 0\n% fiber f0:1\n 1 0 0 z\n",         // coordinate is not a number
        "% frame 0\n%\n",                              // a bare percent sign
        "just some text that is not cytosim output\n", // no frame at all
        "% only a comment\n",
    ] {
        let result = read(fibers_from_text(text));
        assert!(
            matches!(result, Err(SimulariumError::InputData(_))),
            "{text:?} gave {result:?}"
        );
    }
    // objects that are not fibers
    for text in [
        " 1 1 0 0 0\n",            // no frame
        "% frame 0\n 1 1 0 0\n",   // a coordinate is missing
        "% frame 0\n a 1 0 0 0\n", // class is not a number
        "% frame 0\n 1 b 0 0 0\n", // identity is not a number
    ] {
        let solids = CytosimObjectInfo::new(InputFileData::new(text).unwrap());
        let result = read(CytosimData::new().with_object("solids", solids));
        assert!(
            matches!(result, Err(SimulariumError::InputData(_))),
            "{text:?} gave {result:?}"
        );
    }
}

/// All files must have the same number of frames (Python: `DataError` from
/// `DimensionData.add`).
#[test]
fn files_must_have_the_same_number_of_frames() {
    let solids = "% frame 0\n% time 0.1\n 1 1 0 0 0\n";
    let input = three_fibers().with_object(
        "solids",
        CytosimObjectInfo::new(InputFileData::new(solids).unwrap()),
    );
    assert!(matches!(read(input), Err(SimulariumError::Data(_))));
}

/// Warnings, report lines, signs and commas are tolerated; Windows line
/// endings too.
#[test]
fn noise_in_the_file_is_ignored() {
    let plain = "% frame 0\n% time 0.5\n% fiber f1:7\n 7 1.5 -2 3\n 7 2.5 -2 3\n% end\n";
    let noisy = "warning: something\r\n% frame 0\r\n% time 0.5\r\n% report fiber:point\r\n\
                 % identity posX posY posZ\r\n% fiber f1:0007 0.1\r\n\r\n 7, +1.5, -2, +3,\r\n \
                 7 +2.5 -2 +3 0.0\r\n% end\r\n";
    let expected = read(fibers_from_text(plain)).unwrap();
    assert_eq!(read(fibers_from_text(noisy)).unwrap(), expected);
    assert_eq!(expected.agent_data.unique_ids[(0, 0)], 7);
    assert_eq!(expected.agent_data.types[0], vec!["fiber1"]);
    assert_eq!(expected.agent_data.n_subpoints[(0, 0)], 6);
}

// Python: test_callback_fn (there: called more than once, values strictly
// increasing and never above 1.0)
#[test]
fn progress_is_reported() {
    let mut calls: Vec<f64> = Vec::new();
    {
        let mut progress = ProgressReporter::new(|fraction| calls.push(fraction), 0.000000001);
        CytosimConverter::read(aster(), &mut progress).unwrap();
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
    let engine = Engine::from_id("cytosim").unwrap();
    assert_eq!(engine, Engine::Cytosim);
    let engine_info = engine.info();
    assert_eq!(engine_info.name, "Cytosim");
    let file_keys: Vec<&str> = engine_info.input_files.iter().map(|f| f.key).collect();
    assert_eq!(file_keys, ["fibers", "solids", "singles", "couples"]);
    // any one of the files will do, so none is required by itself
    assert!(engine_info.input_files.iter().all(|f| !f.required));
    let option_keys: Vec<&str> = engine_info.options.iter().map(|o| o.key).collect();
    assert_eq!(
        option_keys,
        [
            "draw_fiber_points",
            "solids_position_indices",
            "singles_position_indices",
            "couples_position_indices"
        ]
    );
    // every documented default is valid JSON
    for option in engine_info.options {
        serde_json::from_str::<serde_json::Value>(option.default).unwrap();
    }

    // The files are read in the registry's order whatever order they are
    // given in.
    let aster_input = || {
        let mut input = EngineInput::default();
        for (key, name) in [
            ("couples", "couples.txt"),
            ("singles", "singles.txt"),
            ("solids", "solids.txt"),
            ("fibers", "fiber_points.txt"),
        ] {
            input
                .files
                .insert(key.to_string(), file(&format!("{ASTER}/{name}")));
        }
        input
    };

    // defaults
    let mut input = aster_input();
    input.meta_data.scale_factor = Some(10.0);
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    assert_matches_golden_json(&converter.to_json(true).unwrap(), "cytosim_aster", true);

    // every option given; the flat display data names the object kind and
    // Cytosim type ID
    let mut input = aster_input();
    for (key, display) in aster_fiber_display_data() {
        input.display_data.insert(format!("fiber{key}"), display);
    }
    input.display_data.insert("Single1".to_string(), dynein());
    input
        .options
        .insert("draw_fiber_points".to_string(), json!(true));
    input
        .options
        .insert("solids_position_indices".to_string(), json!([5, 6, 7]));
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    assert_matches_golden_json(
        &converter.to_json(true).unwrap(),
        "cytosim_aster_options",
        true,
    );

    // a single file is enough
    let input = EngineInput::with_file("fibers", file("3_fibers_3_frames.txt"));
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    assert_matches_golden_json(&converter.to_json(true).unwrap(), "cytosim_default", true);

    // no file at all
    let result = engine.convert(EngineInput::default(), &mut ProgressReporter::none());
    assert!(matches!(result, Err(SimulariumError::MissingData(_))));
    // options of the wrong type
    for (option, value) in [
        ("draw_fiber_points", json!("yes")),
        ("solids_position_indices", json!([2, 3])),
        ("solids_position_indices", json!([2, 3, -4])),
        ("solids_position_indices", json!([2, 3, 4.5])),
        ("solids_position_indices", json!("2, 3, 4")),
    ] {
        let mut input = aster_input();
        input.options.insert(option.to_string(), value);
        assert!(matches!(
            engine.convert(input, &mut ProgressReporter::none()),
            Err(SimulariumError::Data(_))
        ));
    }
    // display data for an unknown kind of object, or one without a file
    for key in ["microtubule", "solid1"] {
        let mut input = EngineInput::with_file("fibers", file("3_fibers_3_frames.txt"));
        input
            .display_data
            .insert(key.to_string(), DisplayData::new("X", DisplayType::Sphere));
        assert!(matches!(
            engine.convert(input, &mut ProgressReporter::none()),
            Err(SimulariumError::Data(_))
        ));
    }
}
