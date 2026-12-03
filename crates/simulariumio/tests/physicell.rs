//! The PhysiCell converter. Python: converters/test_physicell_converter.py.
//!
//! Every configuration of the Python test is converted here and compared
//! with the file Python wrote for it (`tests/data/golden/physicell_*.json`
//! and `.bin`); the literal expectations of the Python test are asserted as
//! well.
//!
//! The inputs under `tests/data/physicell/` are the first three outputs of
//! the two upstream examples, without the files the converter does not use.

mod common;

use common::{assert_matches_golden_json, read_bytes};
use indexmap::IndexMap;
use serde_json::json;
use simulariumio::constants::{DEFAULT_COLORS, viewer_dimension_range};
use simulariumio::file_format::SimulariumFile;
use simulariumio::physicell::{PhysicellConverter, PhysicellData};
use simulariumio::writers::{self, json::format_trajectory_data};
use simulariumio::{
    Converter, DisplayData, DisplayType, Engine, EngineInput, InputFileData, MetaData,
    ProgressReporter, SimulariumError, TrajectoryConverter, TrajectoryData, UnitData,
};

/// One file of `tests/data/physicell/<directory>/`, named like on disk.
fn file(directory: &str, name: &str) -> InputFileData {
    InputFileData::new(read_bytes(&format!("physicell/{directory}/{name}")))
        .unwrap()
        .with_path(format!("{directory}/{name}"))
}

/// The XML and cell files of the three outputs in a test directory.
fn output_files(directory: &str) -> Vec<InputFileData> {
    let mut files = Vec::new();
    for step in 0..3 {
        files.push(file(directory, &format!("output0000000{step}.xml")));
        files.push(file(
            directory,
            &format!("output0000000{step}_cells_physicell.mat"),
        ));
    }
    files
}

fn default_input() -> PhysicellData {
    PhysicellData::new(360.0, output_files("default_output"))
}

fn display_data_input() -> PhysicellData {
    let mut display_data = IndexMap::new();
    display_data.insert(
        0,
        DisplayData::new("Sample name", DisplayType::Sphere)
            .with_radius(30.0)
            .with_color("#0080ff")
            .unwrap(),
    );
    default_input()
        .with_meta_data(MetaData::with_box_size([1000.0, 1000.0, 100.0]))
        .with_display_data(display_data)
        .with_phase_name(1, 4, "interphase")
}

/// Sphere groups for owner cells and subcells. `scale_factor` 0.01 in the
/// Python test.
fn subcells_input(scale_factor: Option<f64>) -> PhysicellData {
    let mut display_data = IndexMap::new();
    display_data.insert(
        0,
        DisplayData::new("Substrate", DisplayType::Sphere)
            .with_color("#d0c5c8")
            .unwrap(),
    );
    PhysicellData::new(36.0, output_files("subcell_output"))
        .with_meta_data(MetaData {
            scale_factor,
            ..MetaData::with_box_size([960.0, 640.0, 300.0])
        })
        .with_display_data(display_data)
        .with_phase_name(0, 18, "fixed")
        .with_max_owner_cells(10000)
        .with_owner_cell_display_name("Stem cell")
        .with_time_units(UnitData::new("min", 1.0).unwrap())
}

fn convert(input: PhysicellData) -> TrajectoryData {
    PhysicellConverter::read(input, &mut ProgressReporter::none()).unwrap()
}

fn convert_error(input: PhysicellData) -> SimulariumError {
    PhysicellConverter::read(input, &mut ProgressReporter::none()).unwrap_err()
}

/// Converts, checks JSON and binary against Python's files byte for byte,
/// and returns the JSON structure for further assertions.
fn convert_and_check(input: PhysicellData, golden_name: &str) -> SimulariumFile {
    let converter = TrajectoryConverter::new(convert(input));
    assert_matches_golden_json(&converter.to_json(true).unwrap(), golden_name, true);
    let binary = converter.to_binary(true).unwrap();
    assert!(
        binary[0] == read_bytes(&format!("golden/{golden_name}.bin")),
        "{golden_name}: binary differs from Python's"
    );
    format_trajectory_data(converter.data()).unwrap()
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

/// The scale that brings the default example's extent to the viewer's
/// maximum size.
const AUTO_SCALE_FACTOR: f64 = viewer_dimension_range::MAX / 866.8254210959085;

// Python: test_box_size_default, test_typeMapping_default, test_timeUnits_default
#[test]
fn defaults() {
    let result = convert_and_check(default_input(), "physicell_default");
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(info["size"], json!({"x": 100.0, "y": 100.0, "z": 100.0}));
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {"name": "cell1#phase4", "geometry": {"displayType": "SPHERE"}},
            "1": {"name": "cell0#phase4", "geometry": {"displayType": "SPHERE"}},
        })
    );
    assert_eq!(info["timeUnits"], json!({"magnitude": 1.0, "name": "s"}));
    // the units come from the XML ("micron"), divided by the scale factor
    let expected_units = UnitData::new("micron", 1.0 / AUTO_SCALE_FACTOR).unwrap();
    assert_eq!(
        info["spatialUnits"],
        json!({"magnitude": expected_units.magnitude(), "name": expected_units.name()})
    );
    assert_eq!(result.trajectory_info.total_steps, 3);
    assert_eq!(result.trajectory_info.time_step_size, 360.0);
}

// Python: test_box_size_provided, test_timeUnits_provided
#[test]
fn provided_box_size_and_time_units() {
    let input = default_input()
        .with_meta_data(MetaData::with_box_size([1000.0, 1000.0, 100.0]))
        .with_time_units(UnitData::new("ms", 1.0).unwrap());
    let result = convert_and_check(input, "physicell_meta_data");
    let size = result.trajectory_info.size.unwrap();
    assert_eq!(
        [size.x, size.y, size.z],
        [
            1000.0 * AUTO_SCALE_FACTOR,
            1000.0 * AUTO_SCALE_FACTOR,
            100.0 * AUTO_SCALE_FACTOR
        ]
    );
    let time_units = result.trajectory_info.time_units.unwrap();
    assert_eq!(
        (time_units.magnitude, time_units.name.as_str()),
        (1.0, "ms")
    );
}

// Python: test_typeMapping_provided, test_bundleData (first case), test_agent_ids
#[test]
fn provided_display_data() {
    let result = convert_and_check(display_data_input(), "physicell_display_data");
    assert_eq!(
        serde_json::to_value(&result.trajectory_info.type_mapping).unwrap(),
        json!({
            "0": {"name": "cell1#interphase", "geometry": {"displayType": "SPHERE"}},
            "1": {
                "name": "Sample name#phase4",
                "geometry": {"displayType": "SPHERE", "color": "#0080ff"},
            },
        })
    );
    let s = viewer_dimension_range::MAX / 888.4127105479544;
    let radius = 30.0;
    #[rustfmt::skip]
    let expected = [
        1000.0, 0.0, 0.0, -427.0 * s, -251.0 * s, 0.0, 0.0, 0.0, 0.0, 8.412710547954229 * s, 0.0,
        1000.0, 1.0, 1.0, -228.0 * s, 430.0 * s, 0.0, 0.0, 0.0, 0.0, radius * s, 0.0,
        1000.0, 2.0, 1.0, 423.0 * s, 378.0 * s, 0.0, 0.0, 0.0, 0.0, radius * s, 0.0,
    ];
    assert_all_close(&result.spatial_data.bundle_data[0].data, &expected);
    writers::check_agent_ids_are_unique_per_frame(&result).unwrap();
}

// Python: test_typeMapping_subcells, test_bundleData (second case)
#[test]
fn subcells_become_sphere_groups() {
    let result = convert_and_check(subcells_input(Some(0.01)), "physicell_subcells");
    let group = |name: &str, color: &str| json!({"name": name, "geometry": {"displayType": "SPHERE_GROUP", "color": color}});
    assert_eq!(
        serde_json::to_value(&result.trajectory_info.type_mapping).unwrap(),
        json!({
            "0": {
                "name": "Substrate#fixed",
                "geometry": {"displayType": "SPHERE", "color": "#d0c5c8"},
            },
            "1": group("Stem cell#8", DEFAULT_COLORS[0]),
            "2": group("Stem cell#14", DEFAULT_COLORS[1]),
            "3": group("Stem cell#25", DEFAULT_COLORS[2]),
            "4": group("Stem cell#2", DEFAULT_COLORS[3]),
        })
    );

    let s = 0.01;
    let data = &result.spatial_data.bundle_data[0].data;
    // 16 substrate cells (11 values each), then the four sphere groups with
    // 11, 23, 1 and 1 subcells (4 values each)
    assert_eq!(data.len(), 16 * 11 + 4 * 11 + (11 + 23 + 1 + 1) * 4);
    // the first substrate cell: unique ID = its position in the file
    assert_all_close(
        &data[..11],
        &[
            1000.0,
            35.0,
            0.0,
            439.83198 * s,
            277.33248 * s,
            16.1 * s,
            0.0,
            0.0,
            0.0,
            18.837494593627718 * s,
            0.0,
        ],
    );
    // the first sphere group: ID = its cell type, position = the mean of its
    // subcells, radius 1 (not scaled), 44 subpoint values
    let group_start = 16 * 11;
    assert_all_close(
        &data[group_start..group_start + 19],
        &[
            1000.0,
            10008.0,
            1.0,
            475.6803545454546 * s,
            275.0673354545455 * s,
            51.69090909090909 * s,
            0.0,
            0.0,
            0.0,
            1.0,
            44.0,
            -51.0149945454546 * s,
            -12.90147545454552 * s,
            -9.490909090909089 * s,
            18.69798113091103 * s,
            -20.681754545454556 * s,
            -12.90147545454552 * s,
            -9.490909090909089 * s,
            18.69798113091103 * s,
        ],
    );
    // the last two groups have a single subcell each, at their own center
    let tail = &data[data.len() - 30..];
    assert_all_close(
        tail,
        &[
            1000.0,
            10025.0,
            3.0,
            424.66536 * s,
            304.41573 * s,
            68.3 * s,
            0.0,
            0.0,
            0.0,
            1.0,
            4.0,
            0.0,
            0.0,
            0.0,
            18.69798113091103 * s,
            1000.0,
            10002.0,
            4.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            4.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ],
    );
    let time_units = result.trajectory_info.time_units.unwrap();
    assert_eq!(
        (time_units.magnitude, time_units.name.as_str()),
        (1.0, "min")
    );
}

/// Python cannot do this one: it crashes when it calculates a scale factor
/// from sphere groups whose subpoint values do not come in a multiple of 3.
#[test]
fn subcells_without_a_scale_factor() {
    let scaled = convert(subcells_input(None));
    let scale_factor = scaled.meta_data.scale_factor.unwrap();
    assert!(scale_factor > 0.0 && scale_factor < 1.0, "{scale_factor}");
    // apart from the scale it is the same trajectory
    let fixed = convert(subcells_input(Some(scale_factor)));
    assert_eq!(scaled, fixed);
}

#[test]
fn every_nth_timestep() {
    let result = convert_and_check(
        default_input().with_nth_timestep_to_read(2),
        "physicell_every_2nd",
    );
    // outputs 0 and 2, and the time between frames doubles
    assert_eq!(result.trajectory_info.total_steps, 2);
    assert_eq!(result.trajectory_info.time_step_size, 720.0);

    let error = convert_error(default_input().with_nth_timestep_to_read(0));
    assert!(matches!(error, SimulariumError::InputData(_)), "{error}");
}

/// The files may come in any order, with other files of the directory in
/// between, and the timesteps are still ordered by output number.
#[test]
fn file_order_and_extra_files_do_not_matter() {
    let expected = convert(default_input());
    let mut files = output_files("default_output");
    files.reverse();
    files.push(
        InputFileData::new("<MultiCellDS/>")
            .unwrap()
            .with_path("initial.xml"),
    );
    files.push(
        InputFileData::new("not a mat file")
            .unwrap()
            .with_path("initial_mesh0.mat"),
    );
    assert_eq!(convert(PhysicellData::new(360.0, files)), expected);
}

/// The upstream examples are MAT-file Level 4, which is what PhysiCell
/// writes. `tests/data/physicell/mat5/` holds the first cell file re-saved by
/// scipy as Level 5, plain and compressed (with a second variable in front).
#[test]
fn level_5_mat_files_give_the_same_result() {
    let files = |mat_name: &str| {
        vec![
            file("default_output", "output00000000.xml"),
            InputFileData::new(read_bytes(&format!("physicell/mat5/{mat_name}")))
                .unwrap()
                .with_path("output00000000_cells_physicell.mat"),
        ]
    };
    let expected = convert(PhysicellData::new(
        360.0,
        vec![
            file("default_output", "output00000000.xml"),
            file("default_output", "output00000000_cells_physicell.mat"),
        ],
    ));
    assert_eq!(expected.agent_data.n_agents, [3]);
    for mat_name in ["cells_v5.mat", "cells_v5_compressed.mat"] {
        let actual = convert(PhysicellData::new(360.0, files(mat_name)));
        assert_eq!(actual, expected, "{mat_name}");
    }
}

// Python: test_bad_path_to_output_dir, test_input_file_error
#[test]
fn missing_or_wrong_files_are_input_errors() {
    let is_input_error = |files: Vec<InputFileData>| {
        let error = convert_error(PhysicellData::new(360.0, files));
        assert!(matches!(error, SimulariumError::InputData(_)), "{error}");
        error.to_string()
    };
    // no files at all, or a directory without output files
    is_input_error(Vec::new());
    is_input_error(vec![file(
        "default_output",
        "output00000000_cells_physicell.mat",
    )]);
    // the XML without the .mat file it refers to
    let message = is_input_error(vec![file("default_output", "output00000000.xml")]);
    assert!(
        message.contains("output00000000_cells_physicell.mat"),
        "{message}"
    );
    // an XML file that is something else
    let other_xml = |text: &str| {
        InputFileData::new(text)
            .unwrap()
            .with_path("output00000000.xml")
    };
    is_input_error(vec![other_xml("<html><body>hello</body></html>")]);
    is_input_error(vec![other_xml("this is not XML")]);
    is_input_error(vec![
        InputFileData::new(vec![0xff, 0xfe, 0x00, 0x01])
            .unwrap()
            .with_path("output00000000.xml"),
    ]);
    // an output file whose name has no number
    is_input_error(vec![
        InputFileData::new(read_bytes("physicell/default_output/output00000000.xml"))
            .unwrap()
            .with_path("output_final.xml"),
    ]);
}

/// Cutting the `.mat` file short anywhere, or filling it with garbage, gives
/// an error and never a panic.
#[test]
fn truncated_or_corrupt_mat_files_are_input_errors() {
    let convert_with_mat = |bytes: Vec<u8>| {
        let mut files = vec![file("default_output", "output00000000.xml")];
        // `InputFileData` refuses empty contents, which is an error as well
        if let Ok(mat) = InputFileData::new(bytes) {
            files.push(mat.with_path("output00000000_cells_physicell.mat"));
        }
        PhysicellConverter::read(
            PhysicellData::new(360.0, files),
            &mut ProgressReporter::none(),
        )
    };
    for name in [
        "default_output/output00000000_cells_physicell.mat",
        "mat5/cells_v5.mat",
        "mat5/cells_v5_compressed.mat",
    ] {
        let bytes = read_bytes(&format!("physicell/{name}"));
        assert!(convert_with_mat(bytes.clone()).is_ok(), "{name}");
        for length in 0..bytes.len() {
            let result = convert_with_mat(bytes[..length].to_vec());
            assert!(
                matches!(result, Err(SimulariumError::InputData(_))),
                "{name} cut to {length} bytes gave {result:?}"
            );
        }
        // Flip each byte in turn: most flips only change a value, some break
        // the structure. Either way the answer is a result or an error.
        for position in 0..bytes.len() {
            let mut corrupt = bytes.clone();
            corrupt[position] ^= 0xff;
            let _ = convert_with_mat(corrupt);
        }
    }
}

#[test]
fn display_data_for_an_unknown_cell_type_is_a_data_error() {
    let mut display_data = IndexMap::new();
    display_data.insert(7, DisplayData::new("nobody", DisplayType::Sphere));
    let error = convert_error(default_input().with_display_data(display_data));
    assert_eq!(
        error,
        SimulariumError::Data(
            "cell type ID 7 provided in display_data does not exist in PhysiCell data".to_string()
        )
    );
}

// Python: test_callback_fn (there: called more than once, values strictly
// increasing and never above 1.0)
#[test]
fn progress_is_reported() {
    let mut calls: Vec<f64> = Vec::new();
    {
        let mut progress = ProgressReporter::new(|fraction| calls.push(fraction), 0.000000001);
        PhysicellConverter::read(default_input(), &mut progress).unwrap();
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
    let engine = Engine::from_id("physicell").unwrap();
    assert_eq!(engine, Engine::PhysiCell);
    let info = engine.info();
    assert_eq!(info.input_files.len(), 1);
    let key = info.input_files[0].key;
    assert_eq!(
        info.options.iter().map(|o| o.key).collect::<Vec<_>>(),
        [
            "timestep",
            "nth_timestep_to_read",
            "phase_names",
            "max_owner_cells",
            "owner_cell_display_name"
        ]
    );

    // files keyed "<key>/<file name>", without a `file_path`
    let generic_files = |directory: &str| {
        let mut files = IndexMap::new();
        for file in output_files(directory) {
            let name = file.file_path.rsplit('/').next().unwrap().to_string();
            files.insert(format!("{key}/{name}"), file.with_path(""));
        }
        files
    };
    let mut input = EngineInput {
        files: generic_files("subcell_output"),
        meta_data: MetaData {
            scale_factor: Some(0.01),
            ..MetaData::with_box_size([960.0, 640.0, 300.0])
        },
        time_units: Some(UnitData::new("min", 1.0).unwrap()),
        ..EngineInput::default()
    };
    input.display_data.insert(
        "0".to_string(),
        DisplayData::new("Substrate", DisplayType::Sphere)
            .with_color("#d0c5c8")
            .unwrap(),
    );
    input.options.insert("timestep".to_string(), json!(36.0));
    input
        .options
        .insert("phase_names".to_string(), json!({"0": {"18": "fixed"}}));
    input
        .options
        .insert("max_owner_cells".to_string(), json!(10000));
    input
        .options
        .insert("owner_cell_display_name".to_string(), json!("Stem cell"));
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    assert_eq!(converter.data(), &convert(subcells_input(Some(0.01))));
    assert_matches_golden_json(
        &converter.to_json(true).unwrap(),
        "physicell_subcells",
        true,
    );

    // defaults for everything but the timestep
    let mut input = EngineInput {
        files: generic_files("default_output"),
        ..EngineInput::default()
    };
    input.options.insert("timestep".to_string(), json!(360));
    let trajectory = engine
        .convert(input, &mut ProgressReporter::none())
        .unwrap();
    assert_eq!(trajectory, convert(default_input()));

    // what is required
    let convert_generic = |input: EngineInput| engine.convert(input, &mut ProgressReporter::none());
    assert_eq!(
        convert_generic(EngineInput::default()).unwrap_err(),
        SimulariumError::MissingData(key.to_string())
    );
    let base = || EngineInput {
        files: generic_files("default_output"),
        ..EngineInput::default()
    };
    assert_eq!(
        convert_generic(base()).unwrap_err(),
        SimulariumError::MissingData("timestep".to_string())
    );
    // options and keys of the wrong type
    let bad_options = [
        ("nth_timestep_to_read", json!(1.5)),
        ("nth_timestep_to_read", json!("often")),
        ("max_owner_cells", json!(0.5)),
        ("owner_cell_display_name", json!(3)),
        ("phase_names", json!([1, 2])),
        ("phase_names", json!({"zero": {"18": "fixed"}})),
        ("phase_names", json!({"0": {"18": 5}})),
        ("phase_names", json!({"0": "fixed"})),
    ];
    for (option, value) in bad_options {
        let mut input = base();
        input.options.insert("timestep".to_string(), json!(360.0));
        input.options.insert(option.to_string(), value.clone());
        let result = convert_generic(input);
        assert!(
            matches!(result, Err(SimulariumError::Data(_))),
            "{option} = {value} gave {result:?}"
        );
    }
    let mut input = base();
    input.options.insert("timestep".to_string(), json!(360.0));
    input.display_data.insert(
        "tumor".to_string(),
        DisplayData::new("Tumor", DisplayType::Sphere),
    );
    assert!(matches!(
        convert_generic(input),
        Err(SimulariumError::Data(_))
    ));
    // -1 owner cells = no sphere groups; a negative Nth is refused
    let mut input = base();
    input.options.insert("timestep".to_string(), json!(360.0));
    input
        .options
        .insert("max_owner_cells".to_string(), json!(-1));
    assert_eq!(convert_generic(input).unwrap(), convert(default_input()));
    let mut input = base();
    input.options.insert("timestep".to_string(), json!(360.0));
    input
        .options
        .insert("nth_timestep_to_read".to_string(), json!(-2));
    assert!(matches!(
        convert_generic(input),
        Err(SimulariumError::InputData(_))
    ));
}

/// The upstream quirk described in the module docs: display data for a cell
/// type seen in two phases.
#[test]
fn display_data_with_two_phases_keeps_the_upstream_quirk() {
    // two cells of type 0, in phases 4 and 5, built by hand as a Level 4 file
    let rows: [[f64; 2]; 7] = [
        [0.0, 1.0],     // ID
        [1.0, 2.0],     // position x
        [0.0, 0.0],     // y
        [0.0, 0.0],     // z
        [100.0, 100.0], // total_volume
        [0.0, 0.0],     // cell_type
        [4.0, 5.0],     // current_phase
    ];
    let mut mat = Vec::new();
    for header_value in [0u32, 7, 2, 0, 5] {
        mat.extend_from_slice(&header_value.to_le_bytes());
    }
    mat.extend_from_slice(b"cells");
    for col in 0..2 {
        for row in rows {
            mat.extend_from_slice(&row[col].to_le_bytes());
        }
    }
    let xml = "<MultiCellDS><microenvironment><domain><mesh units=\"micron\"/></domain>\
        </microenvironment><cellular_information><cell_populations><cell_population><custom>\
        <simplified_data source=\"PhysiCell\"><labels>\
        <label size=\"1\">ID</label><label size=\"3\">position</label>\
        <label size=\"1\">total_volume</label><label size=\"1\">cell_type</label>\
        <label size=\"1\">current_phase</label></labels><filename>cells.mat</filename>\
        </simplified_data></custom></cell_population></cell_populations>\
        </cellular_information></MultiCellDS>";
    let files = vec![
        InputFileData::new(xml).unwrap().with_path("output0.xml"),
        InputFileData::new(mat).unwrap().with_path("cells.mat"),
    ];
    let mut display_data = IndexMap::new();
    display_data.insert(
        0,
        DisplayData::new("T", DisplayType::Sphere)
            .with_color("#ff0000")
            .unwrap(),
    );
    let trajectory = convert(PhysicellData::new(1.0, files).with_display_data(display_data));
    assert_eq!(trajectory.agent_data.types[0], ["T#phase4", "T#phase5"]);
    let display = &trajectory.agent_data.display_data;
    assert_eq!(display["T#phase4"].name, "T#phase4#phase5");
    assert_eq!(display["T#phase4"].color, "#ff0000");
    assert_eq!(display["T#phase5"].name, "T#phase5");
    assert_eq!(display["T#phase5"].color, "");
    assert_eq!(display["T#phase4#phase5"].color, "#ff0000");
}
