//! The readers: round trips through both file flavours, files written by
//! Python, old file versions, and damaged files.

mod common;

use common::{FIXTURES, assert_matches_golden_json, load_fixture, read_bytes, read_text};
use indexmap::IndexMap;
use simulariumio::readers::{self, binary::load_binary, binary::parse_binary_header};
use simulariumio::{
    DisplayData, DisplayType, InputFileData, SimulariumError, TrajectoryConverter, TrajectoryData,
    UnitData,
};

/// What a trajectory looks like after being written and read back. Three
/// things are not stored in a file, so they come back as defaults:
/// - the scale factor (already applied to the positions): reads as 1;
/// - per-type radii in the display data (each agent carries its own radius);
/// - `draw_fiber_points` (the extra spheres are ordinary agents in the file).
///
/// And the writer adds default display data for types that had none.
fn as_read_back(mut data: TrajectoryData) -> TrajectoryData {
    data.meta_data.scale_factor = Some(1.0);
    data.agent_data.display_data = data.agent_data.display_data_with_defaults().unwrap();
    // keep only the types that occur, in order of first appearance, as the
    // file's type mapping lists them
    let mut display_data = IndexMap::new();
    for type_name in data.agent_data.types.iter().flatten() {
        let mut display = data.agent_data.display_data[type_name].clone();
        display.radius = None;
        display_data.insert(display.name.clone(), display);
    }
    data.agent_data.display_data = display_data;
    data
}

fn no_display_data() -> IndexMap<usize, DisplayData> {
    IndexMap::new()
}

#[test]
fn json_round_trip() {
    for name in FIXTURES {
        let mut original = load_fixture(name);
        original.agent_data.draw_fiber_points = false;
        let json = TrajectoryConverter::new(original.clone())
            .to_json(true)
            .unwrap();
        let input = InputFileData::new(json).unwrap();
        assert!(!input.is_binary());
        let read_back = readers::read_simularium(&input, &no_display_data()).unwrap();
        assert_eq!(read_back, as_read_back(original), "{name}");
    }
}

#[test]
fn binary_round_trip() {
    for name in FIXTURES {
        let mut original = load_fixture(name);
        original.agent_data.draw_fiber_points = false;
        let mut files = TrajectoryConverter::new(original.clone())
            .to_binary(true)
            .unwrap();
        // `remove(0)` takes the first (only) file out of the list, giving us ownership
        let input = InputFileData::new(files.remove(0)).unwrap();
        assert!(input.is_binary());
        let read_back = readers::read_simularium(&input, &no_display_data()).unwrap();
        // The binary format stores 32-bit floats; equality on the data
        // objects is tolerant enough to absorb the lost precision.
        assert_eq!(read_back, as_read_back(original), "{name}");
    }
}

/// Reading a file Python wrote and writing it again reproduces it exactly,
/// in both directions between the two flavours.
#[test]
fn python_files_survive_a_read_write_cycle() {
    for name in FIXTURES {
        let json = read_text(&format!("golden/{name}.json"));
        let converter = TrajectoryConverter::from_simularium_file(
            &InputFileData::new(json).unwrap(),
            &no_display_data(),
        )
        .unwrap();
        assert_matches_golden_json(&converter.to_json(true).unwrap(), name, true);

        // The binary file holds 32-bit floats, so compare with the JSON
        // golden loosely by reading both into data objects.
        let from_binary = TrajectoryConverter::from_simularium_file(
            &InputFileData::new(read_bytes(&format!("golden/{name}.bin"))).unwrap(),
            &no_display_data(),
        )
        .unwrap();
        assert_eq!(from_binary.data(), converter.data(), "{name}");
        // and binary -> binary is exact again. (Not for `fiber_agents`: its
        // file contains the extra spheres of `draw_fiber_points`, which the
        // frame headers do not count but which are ordinary agents once read.)
        if name != "fiber_agents" {
            assert!(
                from_binary.to_binary(true).unwrap()[0]
                    == read_bytes(&format!("golden/{name}.bin")),
                "{name}"
            );
        }
    }
}

/// Python: readers/test_binary_reader.py and test_simularium_file_data.py:
/// the binary file checked into the upstream test data holds `binary_test_data`.
#[test]
fn reads_the_upstream_binary_test_file() {
    let bytes = read_bytes("simularium/binary_test.binary");
    let header = parse_binary_header(&bytes).unwrap();
    assert_eq!(header.n_blocks, 3);
    assert_eq!(header.block_types, vec![1, 3, 2]);
    assert_eq!(header.block_offsets[0], 64);
    assert_eq!(
        header.block_offsets[2] + header.block_lengths[2],
        bytes.len(),
        "the last block ends at the end of the file"
    );

    let file = load_binary(&bytes).unwrap();
    assert_eq!(file.trajectory_info.total_steps, 3);
    assert_eq!(file.spatial_data.bundle_size, 3);
    assert_eq!(file.spatial_data.bundle_data[2].frame_number, 2);
    assert_eq!(file.spatial_data.bundle_data[1].n_agents, Some(5));
    assert_eq!(file.spatial_data.bundle_data[1].time, 1.0);
    assert_eq!(
        file.plot_data.data,
        vec![serde_json::json!("plot data goes here")]
    );

    let read = readers::read_simularium(
        &InputFileData::new(bytes.clone()).unwrap(),
        &no_display_data(),
    )
    .unwrap();
    let fixture = load_fixture("binary_test_data");
    assert_eq!(read, as_read_back(fixture.clone()));

    // and writing the fixture reproduces the upstream file byte for byte
    let written = TrajectoryConverter::new(fixture).to_binary(true).unwrap();
    assert!(
        written[0] == bytes,
        "our binary output differs from the upstream test file"
    );
}

fn cytosim_display_data() -> IndexMap<usize, DisplayData> {
    let names = [
        "microtubule",
        "actin",
        "aster",
        "vesicle",
        "kinesin",
        "dynein",
        "motor complex",
    ];
    names
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let display_type = if index < 2 {
                DisplayType::Fiber
            } else {
                DisplayType::Sphere
            };
            (index + 1, DisplayData::new(name, display_type))
        })
        .collect()
}

/// A version 1 file (no units, no geometry) is upgraded while reading, with
/// display data supplied by type ID, exactly like Python's `FileConverter`.
#[test]
fn reads_and_upgrades_a_version_1_file() {
    let input = InputFileData::new(read_text("simularium/cytosim_v1.json")).unwrap();

    let raw = readers::load_buffer_data(&input).unwrap();
    assert_eq!(raw.trajectory_info.version, 1);
    assert_eq!(raw.trajectory_info.spatial_unit_factor_meters, Some(1e-6));
    assert!(raw.trajectory_info.spatial_units.is_none());

    let mut upgraded = raw.clone();
    readers::update_trajectory_info_version(&mut upgraded).unwrap();
    assert_eq!(upgraded.trajectory_info.version, 3);
    assert_eq!(upgraded.trajectory_info.spatial_unit_factor_meters, None);
    let spatial_units = upgraded.trajectory_info.spatial_units.unwrap();
    assert_eq!(
        (spatial_units.magnitude, spatial_units.name.as_str()),
        (1.0, "µm")
    );
    let time_units = upgraded.trajectory_info.time_units.unwrap();
    assert_eq!((time_units.magnitude, time_units.name.as_str()), (1.0, "s"));

    let converter =
        TrajectoryConverter::from_simularium_file(&input, &cytosim_display_data()).unwrap();
    assert_eq!(
        converter.data().spatial_units,
        UnitData::new("um", 1.0).unwrap()
    );
    assert_eq!(converter.data().agent_data.types[0][0], "microtubule");
    assert_matches_golden_json(&converter.to_json(true).unwrap(), "cytosim_read", true);

    // Without display data the file still loads, but its types have no
    // geometry. The writer then guesses one per type from the first agent's
    // subpoints: this file's first actin fiber has 12 subpoint values, which
    // looks like a sphere group (4 values each), and a later one with 15
    // contradicts that. Same in Python; old files need display data.
    let bare = TrajectoryConverter::from_simularium_file(&input, &no_display_data()).unwrap();
    assert!(bare.data().agent_data.display_data.is_empty());
    assert!(matches!(bare.to_json(true), Err(SimulariumError::Data(_))));
}

#[test]
fn version_2_files_are_upgraded_too() {
    let mut file = readers::load_json(&read_text("golden/three_default_agents.json")).unwrap();
    file.trajectory_info.version = 2;
    readers::update_trajectory_info_version(&mut file).unwrap();
    assert_eq!(file.trajectory_info.version, 3);
    // version 2 already had units; they are left alone
    assert_eq!(file.trajectory_info.time_units.unwrap().name, "ns");
}

#[test]
fn malformed_json_files_are_input_errors() {
    for contents in [
        "not json at all",
        "{}",
        r#"{"trajectoryInfo": {"version": 3}}"#,
        r#"{"trajectoryInfo": {"version": "three"}, "spatialData": {"version": 1, "bundleData": []}}"#,
        // a frame whose subpoint count runs past its data
        r#"{"trajectoryInfo": {"version": 3, "timeUnits": {"magnitude": 1, "name": "s"},
            "spatialUnits": {"magnitude": 1, "name": "m"}, "typeMapping": {"0": {"name": "A"}}},
            "spatialData": {"version": 1, "bundleData": [{"frameNumber": 0, "time": 0,
            "data": [1001, 0, 0, 0, 0, 0, 0, 0, 0, 1, 6, 1, 2, 3]}]}}"#,
        // a type ID that is not in the type mapping
        r#"{"trajectoryInfo": {"version": 3, "timeUnits": {"magnitude": 1, "name": "s"},
            "spatialUnits": {"magnitude": 1, "name": "m"}, "typeMapping": {"0": {"name": "A"}}},
            "spatialData": {"version": 1, "bundleData": [{"frameNumber": 0, "time": 0,
            "data": [1000, 0, 7, 0, 0, 0, 0, 0, 0, 1, 0]}]}}"#,
    ] {
        let input = InputFileData::new(contents).unwrap();
        let result = readers::read_simularium(&input, &no_display_data());
        assert!(
            matches!(result, Err(SimulariumError::InputData(_))),
            "{contents} gave {result:?}"
        );
    }
    // current-version file without units: the missing field is named
    let no_units =
        r#"{"trajectoryInfo": {"version": 3}, "spatialData": {"version": 1, "bundleData": []}}"#;
    let result =
        readers::read_simularium(&InputFileData::new(no_units).unwrap(), &no_display_data());
    assert_eq!(
        result.unwrap_err(),
        SimulariumError::MissingData("timeUnits".to_string())
    );
}

/// Cutting a binary file off at any length must produce an error, never a
/// panic or a silently shortened trajectory.
#[test]
fn truncated_binary_files_are_errors() {
    let bytes = read_bytes("golden/mixed_agents.bin");
    for length in 16..bytes.len() {
        let result = load_binary(&bytes[..length]);
        assert!(
            result.is_err(),
            "a file cut at {length} of {} bytes was accepted",
            bytes.len()
        );
    }
    assert!(load_binary(&bytes).is_ok());
}

/// Overwriting any single byte must never panic or hang; the file may still
/// parse (if the byte was inside a number) or be rejected.
#[test]
fn corrupted_binary_files_do_not_panic() {
    let bytes = read_bytes("golden/binary_test_data.bin");
    for position in 0..bytes.len() {
        for replacement in [0x00, 0x7f, 0xff] {
            let mut corrupted = bytes.clone();
            corrupted[position] = replacement;
            if let Ok(input) = InputFileData::new(corrupted) {
                // `let _ =` discards the result: we only care that it returns
                let _ = readers::read_simularium(&input, &no_display_data());
            }
        }
    }
}

#[test]
fn binary_header_problems_are_reported() {
    let bytes = read_bytes("golden/binary_test_data.bin");

    let mut wrong_version = bytes.clone();
    wrong_version[20] = 1; // the version number is the second u32 after the 16-byte identifier
    let error = load_binary(&wrong_version).unwrap_err();
    assert!(matches!(error, SimulariumError::Data(_)));
    assert!(error.to_string().contains("found 1"), "{error}");

    let mut wrong_block_type = bytes.clone();
    wrong_block_type[64] = 2; // first block says "plot data" but the header says "trajectory info"
    let error = load_binary(&wrong_block_type).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Block type is not consistent for block #0"),
        "{error}"
    );

    assert!(matches!(
        load_binary(b"SIMULARIUMBINARY"),
        Err(SimulariumError::InputData(_))
    ));
    assert!(matches!(
        load_binary(b"something else entirely"),
        Err(SimulariumError::InputData(_))
    ));
}
