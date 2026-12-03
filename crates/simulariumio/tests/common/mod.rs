//! Helpers shared by the integration tests.
//!
//! Each file directly under `tests/` is compiled as its own little program
//! that uses the crate from the outside, like a user would. A subfolder with
//! a `mod.rs` (this file) is how those programs share code: each one says
//! `mod common;`.
//!
//! Test data lives in `tests/data/`:
//! - `inputs/`: the hand-built trajectories of the upstream Python test
//!   suite (`conftest.py`), dumped as plain JSON;
//! - `golden/`: what the real Python package (upstream commit 2ba5cbc) wrote
//!   for those trajectories and for the Smoldyn examples, as `.json` and
//!   `.bin` (binary) `.simularium` files. `tests/generate_golden.py`
//!   regenerates both folders;
//! - `smoldyn/`, `simularium/`: input files copied from the upstream tests.

// Not every test program uses every helper; silence "unused" warnings.
#![allow(dead_code)]

use indexmap::IndexMap;
use serde_json::Value;
use simulariumio::{
    AgentData, CameraData, DisplayData, DisplayType, MetaData, ModelMetaData, TrajectoryData,
    UnitData,
};
use std::path::PathBuf;

/// The absolute path of a file under `tests/data/`. `CARGO_MANIFEST_DIR` is
/// the crate's folder, baked in at compile time by `env!`.
pub fn data_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(relative)
}

/// Reads a text file under `tests/data/`. Tests may panic: `expect` turns an
/// error into a test failure with the given message.
pub fn read_text(relative: &str) -> String {
    std::fs::read_to_string(data_path(relative))
        .unwrap_or_else(|e| panic!("reading {relative}: {e}"))
}

/// Reads a binary file under `tests/data/`.
pub fn read_bytes(relative: &str) -> Vec<u8> {
    std::fs::read(data_path(relative)).unwrap_or_else(|e| panic!("reading {relative}: {e}"))
}

fn floats(value: &Value) -> Vec<f64> {
    value
        .as_array()
        .expect("array")
        .iter()
        .map(|v| v.as_f64().expect("number"))
        .collect()
}

fn point(value: &Value) -> [f64; 3] {
    let v = floats(value);
    [v[0], v[1], v[2]]
}

fn rows<T>(value: &Value, convert: impl Fn(&Value) -> T) -> Vec<Vec<T>> {
    value
        .as_array()
        .expect("array of rows")
        .iter()
        .map(|row| row.as_array().expect("row").iter().map(&convert).collect())
        .collect()
}

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_string()
}

/// Builds one of the upstream test suite's hand-built trajectories from its
/// dump in `tests/data/inputs/<name>.json`, through the public constructors.
pub fn load_fixture(name: &str) -> TrajectoryData {
    let raw: Value =
        serde_json::from_str(&read_text(&format!("inputs/{name}.json"))).expect("valid JSON");

    let mut display_data = IndexMap::new();
    for (key, info) in raw["display_data"].as_object().expect("display_data") {
        let display_type = match info["display_type"].as_str() {
            Some(type_name) => DisplayType::from_name(type_name, key).expect("display type"),
            None => DisplayType::None,
        };
        let mut display = DisplayData::new(text(&info["name"]), display_type)
            .with_url(text(&info["url"]))
            .with_color(text(&info["color"]))
            .expect("color");
        display.radius = info["radius"].as_f64();
        display_data.insert(key.clone(), display);
    }

    let agent_data = AgentData::new(
        floats(&raw["times"]),
        floats(&raw["n_agents"])
            .into_iter()
            .map(|n| n as usize)
            .collect(),
        &rows(&raw["viz_types"], |v| v.as_f64().expect("number")),
        &rows(&raw["unique_ids"], |v| v.as_i64().expect("integer")),
        rows(&raw["types"], text),
        &rows(&raw["positions"], point),
        &rows(&raw["radii"], |v| v.as_f64().expect("number")),
    )
    .with_rotations(&rows(&raw["rotations"], point))
    .with_subpoints(
        &rows(&raw["n_subpoints"], |v| {
            v.as_u64().expect("integer") as usize
        }),
        &rows(&raw["subpoints"], floats),
    )
    .with_display_data(display_data)
    .with_draw_fiber_points(raw["draw_fiber_points"].as_bool().expect("bool"));

    let model = &raw["model"];
    let meta_data = MetaData {
        box_size: (!raw["box_size"].is_null()).then(|| point(&raw["box_size"])),
        camera_defaults: CameraData {
            position: point(&raw["camera"]["position"]),
            look_at_position: point(&raw["camera"]["look_at_position"]),
            up_vector: point(&raw["camera"]["up_vector"]),
            fov_degrees: raw["camera"]["fov_degrees"].as_f64().expect("number"),
        },
        scale_factor: raw["scale_factor"].as_f64(),
        trajectory_title: text(&raw["trajectory_title"]),
        model_meta_data: ModelMetaData {
            title: text(&model["title"]),
            version: text(&model["version"]),
            authors: text(&model["authors"]),
            description: text(&model["description"]),
            doi: text(&model["doi"]),
            source_code_url: text(&model["source_code_url"]),
            source_code_license_url: text(&model["source_code_license_url"]),
            input_data_url: text(&model["input_data_url"]),
            raw_output_data_url: text(&model["raw_output_data_url"]),
        },
    };
    let units = |value: &Value| {
        UnitData::new(
            value["name"].as_str().expect("unit name"),
            value["magnitude"].as_f64().expect("magnitude"),
        )
        .expect("known unit")
    };
    TrajectoryData::new(meta_data, agent_data)
        .with_time_units(units(&raw["time_units"]))
        .with_spatial_units(units(&raw["spatial_units"]))
        .with_plots(raw["plots"].as_array().expect("plots").clone())
}

/// The names of the fixtures in `tests/data/inputs/`.
pub const FIXTURES: [&str; 5] = [
    "three_default_agents",
    "fiber_agents",
    "mixed_agents",
    "sphere_group_agents",
    "binary_test_data",
];

/// Compares two JSON documents structurally: same keys in the same order,
/// same array lengths, same strings, and numbers equal within a relative
/// tolerance of 1e-9 (results of float arithmetic may differ in the last
/// digit between numpy and Rust). Panics with the path of the first difference.
pub fn assert_json_close(actual: &Value, expected: &Value, path: &str) {
    match (actual, expected) {
        (Value::Number(a), Value::Number(e)) => {
            let (a, e) = (a.as_f64().expect("number"), e.as_f64().expect("number"));
            let tolerance = 1e-9 * e.abs().max(1.0);
            assert!((a - e).abs() <= tolerance, "{path}: {a} != {e}");
        }
        (Value::Array(a), Value::Array(e)) => {
            assert_eq!(a.len(), e.len(), "{path}: array lengths differ");
            for (index, (a, e)) in a.iter().zip(e).enumerate() {
                assert_json_close(a, e, &format!("{path}[{index}]"));
            }
        }
        (Value::Object(a), Value::Object(e)) => {
            let (a_keys, e_keys): (Vec<_>, Vec<_>) = (a.keys().collect(), e.keys().collect());
            assert_eq!(a_keys, e_keys, "{path}: keys differ");
            for (key, a_value) in a {
                assert_json_close(a_value, &e[key], &format!("{path}.{key}"));
            }
        }
        _ => assert_eq!(actual, expected, "{path}"),
    }
}

/// Asserts that JSON text produced by this crate matches a golden file
/// written by Python. With `exact`, the text must be identical byte for
/// byte; otherwise it is compared with [`assert_json_close`].
pub fn assert_matches_golden_json(actual: &str, golden_name: &str, exact: bool) {
    let expected = read_text(&format!("golden/{golden_name}.json"));
    if actual == expected {
        return;
    }
    let actual_value: Value = serde_json::from_str(actual).expect("our output is valid JSON");
    let expected_value: Value = serde_json::from_str(&expected).expect("golden file is valid JSON");
    assert_json_close(&actual_value, &expected_value, golden_name);
    assert!(
        !exact,
        "{golden_name}: same content as the Python output, but not byte-identical"
    );
}
