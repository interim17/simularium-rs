//! The NERDSS converter. Python: converters/test_nerdss_converter.py.
//!
//! Every configuration of the Python test is converted here and compared,
//! byte for byte, with the file Python (with MDAnalysis 2.9.0) wrote for it:
//! `tests/data/golden/nerdss_*.json` and `.bin`. The literal expectations of
//! the Python test are asserted as well. One more configuration
//! (`nerdss_sites_first`) uses the hand-made `tests/data/nerdss/sites_first`.

mod common;

use common::{read_bytes, read_text};
use indexmap::IndexMap;
use serde_json::{Value, json};
use simulariumio::nerdss::{NerdssConverter, NerdssData};
use simulariumio::{
    Converter, DisplayData, DisplayType, Engine, EngineInput, InputFileData, MetaData,
    ProgressReporter, SimulariumError, TrajectoryConverter, TrajectoryData, UnitData,
};

fn file(folder: &str, name: &str) -> InputFileData {
    InputFileData::new(read_text(&format!("nerdss/{folder}/{name}")))
        .unwrap()
        .with_path(name)
}

/// The upstream test data, deliberately NOT in timestep order.
fn virus_files() -> Vec<InputFileData> {
    ["8775000.pdb", "8800000.pdb", "8750000.pdb"]
        .map(|name| file("virus_pdb", name))
        .to_vec()
}

fn convert(input: NerdssData) -> Result<TrajectoryData, SimulariumError> {
    NerdssConverter::read(input, &mut ProgressReporter::none())
}

/// Converts, checks JSON and binary against Python's files, and returns the
/// JSON as a tree for further assertions.
fn convert_and_check(input: NerdssData, golden_name: &str) -> Value {
    let converter = TrajectoryConverter::new(convert(input).unwrap());
    let json = converter.to_json(true).unwrap();
    // Python writes not-a-number as `NaN`, which is not JSON; this crate
    // writes `null`. That is the only allowed difference.
    let golden = read_text(&format!("golden/{golden_name}.json")).replace("NaN", "null");
    assert!(json == golden, "{golden_name}: JSON differs from Python's");
    let binary = converter.to_binary(true).unwrap();
    assert!(
        binary[0] == read_bytes(&format!("golden/{golden_name}.bin")),
        "{golden_name}: binary differs from Python's"
    );
    serde_json::from_str(&json).unwrap()
}

fn sphere(name: &str) -> Value {
    json!({"name": name, "geometry": {"displayType": "SPHERE"}})
}

// Python: test_box_size_default, test_typeMapping_default,
// test_camera_setting_default, test_timeUnits_default, test_spatialUnits_default
#[test]
fn defaults() {
    let result = convert_and_check(NerdssData::new(virus_files()), "nerdss_default");
    let info = &result["trajectoryInfo"];
    assert_eq!(info["size"], json!({"x": 100.0, "y": 100.0, "z": 100.0}));
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": sphere("IL#COM"),
            "1": sphere("gag#COM"),
            "2": sphere("gag#mem"),
            "3": sphere("gag#hom"),
            "4": sphere("gag#hx1"),
            "5": sphere("gag#hx2"),
            "6": sphere("gag#ref"),
            "7": {"name": "bonds", "geometry": {"displayType": "FIBER"}},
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
    assert_eq!(info["spatialUnits"], json!({"magnitude": 1.0, "name": "m"}));
    // the files are ordered by the timestep in their names
    let times: Vec<f64> = result["spatialData"]["bundleData"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| frame["time"].as_f64().unwrap())
        .collect();
    assert_eq!(times, [8750000.0, 8775000.0, 8800000.0]);
}

// Python: test_box_size_provided
#[test]
fn provided_box_size_is_used() {
    let result = convert_and_check(
        NerdssData::new(virus_files()).with_meta_data(MetaData::with_box_size([2.0; 3])),
        "nerdss_meta_data",
    );
    assert_eq!(
        result["trajectoryInfo"]["size"],
        json!({"x": 2.0, "y": 2.0, "z": 2.0})
    );
}

// Python: test_timeUnits_provided, test_spatialUnits_provided
#[test]
fn provided_units() {
    let result = convert_and_check(
        NerdssData::new(virus_files())
            .with_time_units(UnitData::new("ns", 1.0).unwrap())
            .with_spatial_units(UnitData::new("nm", 1.0).unwrap()),
        "nerdss_unit_data",
    );
    let info = &result["trajectoryInfo"];
    assert_eq!(info["timeUnits"], json!({"magnitude": 1.0, "name": "ns"}));
    assert_eq!(
        info["spatialUnits"],
        json!({"magnitude": 1.0, "name": "nm"})
    );
}

// Python: test_typeMapping_with_display_data, test_agent_ids, test_bundleData
#[test]
fn provided_display_data() {
    let mut display_data = IndexMap::new();
    display_data.insert(
        "gag#COM".to_string(),
        DisplayData::new("GAG - Center of Mass", DisplayType::Sphere)
            .with_color("#dfdacd")
            .unwrap()
            .with_radius(0.01),
    );
    display_data.insert(
        "gag#mem".to_string(),
        DisplayData::new("GAG - mem", DisplayType::Sphere)
            .with_color("#0080ff")
            .unwrap(),
    );
    display_data.insert(
        "bonds".to_string(),
        DisplayData::new("Bond", DisplayType::Fiber),
    );
    let result = convert_and_check(
        NerdssData::new(virus_files())
            .with_meta_data(MetaData::with_box_size([2.0; 3]))
            .with_display_data(display_data),
        "nerdss_display_data",
    );
    let mapping = &result["trajectoryInfo"]["typeMapping"];
    assert_eq!(
        mapping["1"],
        json!({"name": "GAG - Center of Mass",
               "geometry": {"displayType": "SPHERE", "color": "#dfdacd"}})
    );
    assert_eq!(
        mapping["2"],
        json!({"name": "GAG - mem", "geometry": {"displayType": "SPHERE", "color": "#0080ff"}})
    );
    assert_eq!(
        mapping["7"],
        json!({"name": "Bond", "geometry": {"displayType": "FIBER"}})
    );

    // just the first few agents of the first frame
    let frames = result["spatialData"]["bundleData"].as_array().unwrap();
    let data: Vec<f64> = frames[0]["data"]
        .as_array()
        .unwrap()
        .iter()
        // the bonds' radius is null (see the quirk in the module docs)
        .map(|value| value.as_f64().unwrap_or(f64::NAN))
        .collect();
    #[rustfmt::skip]
    let expected = [
        // viz type, id, type, x, y, z, 3 rotations, radius, n subpoints
        1000.0, 0.0, 0.0, 134.02, 134.02, 134.02, 0.0, 0.0, 0.0, 1.0, 0.0,
        1000.0, 1.0, 1.0, 134.02, 134.02, 134.02, 0.0, 0.0, 0.0, 0.01, 0.0,
        1000.0, 2.0, 1.0, 126.49, 68.071, 40.818, 0.0, 0.0, 0.0, 0.01, 0.0,
        1000.0, 3.0, 2.0, 128.32, 68.104, 40.012, 0.0, 0.0, 0.0, 1.0, 0.0,
    ];
    for (index, (actual, expected)) in data.iter().zip(expected).enumerate() {
        assert!(
            (actual - expected).abs() <= 1e-8 + 1e-5 * expected.abs(),
            "value {index}: {actual} != {expected}"
        );
    }

    // agent IDs are unique within each frame
    for frame in frames {
        let data = frame["data"].as_array().unwrap();
        let mut ids = std::collections::HashSet::new();
        let mut index = 0;
        while index < data.len() {
            assert!(ids.insert(data[index + 1].as_f64().unwrap() as i64));
            // 11 values per agent, plus its subpoints (count in the 11th)
            index += 11 + data[index + 10].as_f64().unwrap() as usize;
        }
        assert_eq!(ids.len(), 82); // 50 atoms + 32 bonds
    }
}

// Not in the Python test: binding sites listed before the center of mass,
// file names whose text order is not their number order, molecules that
// differ between timesteps, and a time step other than 1.
#[test]
fn sites_before_the_center_of_mass() {
    let mut display_data = IndexMap::new();
    display_data.insert(
        "bonds".to_string(),
        DisplayData::new("Bond", DisplayType::Fiber)
            .with_radius(0.2)
            .with_color("#aabbcc")
            .unwrap(),
    );
    let files = ["1000.pdb", "900.pdb"]
        .map(|name| file("sites_first", name))
        .to_vec();
    let input = NerdssData::new(files)
        .with_time_units(UnitData::new("us", 0.5).unwrap())
        .with_display_data(display_data);
    let trajectory = convert(input.clone()).unwrap();
    // 900 before 1000; a timestep is 0.5 µs, which UnitData holds as 500 ns
    assert_eq!(trajectory.agent_data.times, [450_000.0, 500_000.0]);
    // 7 atoms + 4 bonds (3 gag sites, 1 IL site), then 6 atoms + 3 bonds
    assert_eq!(trajectory.agent_data.n_agents, [11, 9]);
    // bond IDs continue from the largest atom serial, across timesteps
    assert_eq!(
        &trajectory.agent_data.unique_ids.row(0)[..11],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
    );
    assert_eq!(
        &trajectory.agent_data.unique_ids.row(1)[..9],
        &[0, 1, 2, 3, 4, 5, 11, 12, 13]
    );
    let result = convert_and_check(input, "nerdss_sites_first");
    assert_eq!(
        result["trajectoryInfo"]["timeUnits"],
        json!({"magnitude": 1.0, "name": "ns"})
    );
}

#[test]
fn file_names_must_be_timesteps() {
    for name in ["frame1.pdb", "1e3.pdb", ".pdb", "", "-5.pdb"] {
        let mut files = virus_files();
        files[1].file_path = name.to_string();
        let error = convert(NerdssData::new(files)).unwrap_err();
        assert!(matches!(error, SimulariumError::InputData(_)), "{name}");
        assert!(
            error
                .to_string()
                .contains("File name is expected to be the timestep"),
            "{error}"
        );
    }
    // folders in the path and other extensions are fine
    let mut files = virus_files();
    files[0].file_path = "run/PDB/8775000.pdb".to_string();
    files[1].file_path = "C:\\run\\8800000.ent".to_string();
    assert_eq!(
        convert(NerdssData::new(files)).unwrap(),
        convert(NerdssData::new(virus_files())).unwrap()
    );
}

#[test]
fn malformed_input_is_an_input_error() {
    // no files at all
    assert!(matches!(
        convert(NerdssData::new(Vec::new())),
        Err(SimulariumError::InputData(_))
    ));
    // a file that is not text, and one with a broken coordinate
    let broken: [&[u8]; 2] = [
        &[0xff, 0xfe, 0x00, 0x01],
        b"ATOM      0  COM gag    0      126.490   oops   40.818     0     0CL\n",
    ];
    for contents in broken {
        let mut files = virus_files();
        files.push(
            InputFileData::new(contents)
                .unwrap()
                .with_path("9000000.pdb"),
        );
        let error = convert(NerdssData::new(files)).unwrap_err();
        assert!(matches!(error, SimulariumError::InputData(_)));
        // the error says which file
        assert!(error.to_string().contains("9000000.pdb"), "{error}");
    }
    // a file without atoms is an empty timestep, not an error
    let mut files = virus_files();
    files.push(
        InputFileData::new("TITLE  nothing\n")
            .unwrap()
            .with_path("9000000.pdb"),
    );
    let trajectory = convert(NerdssData::new(files)).unwrap();
    assert_eq!(trajectory.agent_data.n_agents, [82, 82, 82, 0]);
}

#[test]
fn progress_is_reported() {
    let mut calls = Vec::new();
    {
        let mut progress = ProgressReporter::new(|fraction| calls.push(fraction), 1e-9);
        NerdssConverter::read(NerdssData::new(virus_files()), &mut progress).unwrap();
    }
    assert_eq!(calls.len(), 6); // per file: once parsed, once converted
    assert!(calls.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(calls.last(), Some(&1.0));
}

/// The route a CLI or GUI takes: look the engine up by name, hand it generic
/// input, get the same result as the typed API.
#[test]
fn conversion_through_the_engine_registry() {
    let engine = Engine::from_id("nerdss").unwrap();
    let info = engine.info();
    assert_eq!(info.input_files.len(), 1);
    assert!(info.input_files[0].required);
    assert!(info.options.is_empty());

    // every file in the map is a PDB file; here the keys are the file names
    // and the files themselves carry no path
    let mut input = EngineInput::default();
    for name in ["8800000.pdb", "8750000.pdb", "8775000.pdb"] {
        let unnamed = InputFileData::new(read_text(&format!("nerdss/virus_pdb/{name}"))).unwrap();
        input.files.insert(name.to_string(), unnamed);
    }
    input.meta_data = MetaData::with_box_size([2.0; 3]);
    input.time_units = Some(UnitData::new("ns", 1.0).unwrap());
    input.spatial_units = Some(UnitData::new("nm", 1.0).unwrap());
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    let typed = NerdssData::new(virus_files())
        .with_meta_data(MetaData::with_box_size([2.0; 3]))
        .with_time_units(UnitData::new("ns", 1.0).unwrap())
        .with_spatial_units(UnitData::new("nm", 1.0).unwrap());
    assert_eq!(converter.data(), &convert(typed).unwrap());

    // a path on the file wins over the key
    let mut input = EngineInput::default();
    for name in ["8800000.pdb", "8750000.pdb", "8775000.pdb"] {
        input
            .files
            .insert(format!("file {name}"), file("virus_pdb", name));
    }
    let converter =
        TrajectoryConverter::from_engine(engine, input, &mut ProgressReporter::none()).unwrap();
    assert_eq!(
        converter.data(),
        &convert(NerdssData::new(virus_files())).unwrap()
    );

    // no files
    let result = engine.convert(EngineInput::default(), &mut ProgressReporter::none());
    assert_eq!(
        result.unwrap_err(),
        SimulariumError::MissingData(info.input_files[0].key.to_string())
    );
}
