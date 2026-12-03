//! The writers, checked against files written by the Python package for the
//! same trajectories (see `tests/common/mod.rs` for where those come from).

mod common;

use common::{FIXTURES, assert_matches_golden_json, load_fixture, read_bytes};
use indexmap::IndexMap;
use serde_json::json;
use simulariumio::writers::{self, binary, json as json_writer};
use simulariumio::{
    HistogramPlotData, PlotData, ScatterPlotData, SimulariumError, TrajectoryConverter,
};

/// Python: converters/test_trajectory_converter.py (bundle data, type
/// mapping, versions, units, camera, model info of every conftest fixture).
/// Stronger than the Python assertions: the whole file must be byte-identical.
#[test]
fn json_output_is_identical_to_python() {
    for name in FIXTURES {
        let converter = TrajectoryConverter::new(load_fixture(name));
        assert_matches_golden_json(&converter.to_json(true).unwrap(), name, true);
    }
}

/// Python: writers/test_binary_writer.py, first case (everything in one file).
#[test]
fn binary_output_is_identical_to_python() {
    for name in FIXTURES {
        let converter = TrajectoryConverter::new(load_fixture(name));
        let files = converter.to_binary(true).unwrap();
        assert_eq!(files.len(), 1, "{name}");
        assert!(
            files[0] == read_bytes(&format!("golden/{name}.bin")),
            "{name}: binary differs from Python's"
        );
    }
}

/// Python: writers/test_binary_writer.py, the two `max_bytes` cases: the
/// trajectory is 2196 bytes as one file, so 2196 fits and 2195 forces a split.
#[test]
fn binary_output_is_chunked_like_python() {
    let data = load_fixture("binary_test_data");
    let one = binary::format_trajectory_data(&data, 2196).unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].len(), 2196);
    assert!(one[0] == read_bytes("golden/binary_test_data_max2196.bin"));

    let two = binary::format_trajectory_data(&data, 2195).unwrap();
    assert_eq!(two.len(), 2);
    assert!(
        two[0] == read_bytes("golden/binary_test_data_max2195_0.bin"),
        "first chunk differs"
    );
    assert!(
        two[1] == read_bytes("golden/binary_test_data_max2195_1.bin"),
        "second chunk differs"
    );

    // far too small for even one frame
    assert!(matches!(
        binary::format_trajectory_data(&data, 500),
        Err(SimulariumError::Data(_))
    ));
}

/// Python: plot_readers/test_scatter_plot_reader.py, test_histogram_plot_reader.py
/// and `add_number_of_agents_plot`.
#[test]
fn plots_are_identical_to_python() {
    let mut converter = TrajectoryConverter::new(load_fixture("three_default_agents"));
    let mut ytraces = IndexMap::new();
    ytraces.insert(
        "agent1".to_string(),
        vec![
            74.0190301,
            40.35983437,
            21.29691538,
            93.67690109,
            24.54807229,
            58.38854845,
            11.19286985,
            27.28811308,
            18.89378287,
            34.53219224,
        ],
    );
    ytraces.insert(
        "agent2".to_string(),
        vec![
            89.85589674,
            9.10122431,
            40.23560224,
            67.5501959,
            30.36962677,
            13.04011962,
            26.98629198,
            66.03464652,
            66.05164469,
            7.00278548,
        ],
    );
    ytraces.insert(
        "agent3".to_string(),
        vec![
            24.60902276,
            12.88084466,
            52.99450258,
            85.68006617,
            26.16588002,
            36.35818642,
            77.19386492,
            9.83423903,
            23.2876747,
            58.56315023,
        ],
    );
    let scatter = ScatterPlotData::new(
        "Test Scatterplot 1",
        "time (ns)",
        "concentration (uM)",
        (0..10).map(f64::from).collect(),
        ytraces,
    )
    .with_render_mode("lines");
    converter.add_plot(&PlotData::Scatter(scatter)).unwrap();

    let mut traces = IndexMap::new();
    traces.insert("crosslinked".to_string(), vec![1.0, 2.5, 2.5, 90.0]);
    traces.insert("bent".to_string(), vec![10.0, 20.0]);
    converter
        .add_plot(&PlotData::Histogram(HistogramPlotData {
            title: "Test Histogram".into(),
            xaxis_title: "angle (degrees)".into(),
            traces,
        }))
        .unwrap();

    converter
        .add_number_of_agents_plot(
            TrajectoryConverter::DEFAULT_AGENTS_PLOT_TITLE,
            TrajectoryConverter::DEFAULT_AGENTS_PLOT_YAXIS_TITLE,
        )
        .unwrap();

    assert_matches_golden_json(&converter.to_json(true).unwrap(), "plots", true);
    assert!(converter.to_binary(true).unwrap()[0] == read_bytes("golden/plots.bin"));

    // the standalone plot file is the plotData block on its own
    let plot_json: serde_json::Value =
        serde_json::from_str(&converter.plot_data_json().unwrap()).unwrap();
    assert_eq!(plot_json["version"], json!(1));
    assert_eq!(plot_json["data"].as_array().unwrap().len(), 3);
    assert_eq!(
        plot_json["data"][2]["layout"]["xaxis"]["title"],
        json!("Time (ns)")
    );
}

/// Python: test_trajectory_converter.py::test_unique_ids_per_frame
#[test]
fn agent_ids_are_unique_per_frame() {
    for name in FIXTURES {
        let file = json_writer::format_trajectory_data(&load_fixture(name)).unwrap();
        writers::check_agent_ids_are_unique_per_frame(&file).unwrap();
    }
    // ...and a duplicate is found
    let mut data = load_fixture("three_default_agents");
    data.agent_data.unique_ids[(1, 2)] = 0;
    let file = json_writer::format_trajectory_data(&data).unwrap();
    let error = writers::check_agent_ids_are_unique_per_frame(&file).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("found duplicate ID 0 in frame 1"),
        "{error}"
    );
}

/// Python: test_trajectory_converter.py::test_invalid_agent_id
#[test]
fn agent_ids_must_fit_32_bits() {
    let mut data = load_fixture("three_default_agents");
    data.agent_data.unique_ids[(0, 0)] = 3_000_000_000;
    let converter = TrajectoryConverter::new(data);
    assert!(matches!(
        converter.to_json(true),
        Err(SimulariumError::Data(_))
    ));
    assert!(matches!(
        converter.to_binary(true),
        Err(SimulariumError::Data(_))
    ));
    // validation can be switched off, as in Python
    assert!(converter.to_json(false).is_ok());
}

#[test]
fn subpoints_and_types_are_checked_for_consistency() {
    assert_eq!(
        writers::check_types_match_subpoints(&load_fixture("mixed_agents")).unwrap(),
        ""
    );
    let mut data = load_fixture("mixed_agents");
    data.agent_data.viz_types[(0, 1)] = 1000.0; // a fiber agent with a non-fiber viz type
    let message = writers::check_types_match_subpoints(&data).unwrap();
    assert_eq!(
        message,
        "Agent at index Time = 0, Agent = 1: Type A has subpoints and viz type is 1000.0"
    );
}

#[test]
fn malformed_trajectories_are_errors_not_panics() {
    // more agents claimed than the tables hold
    let mut data = load_fixture("three_default_agents");
    data.agent_data.n_agents[0] = 10;
    assert!(matches!(
        TrajectoryConverter::new(data).to_json(true),
        Err(SimulariumError::Data(_))
    ));

    // a fiber whose subpoints are not a multiple of 3
    let mut data = load_fixture("fiber_agents");
    data.agent_data.n_subpoints[(0, 0)] = 8;
    assert!(matches!(
        TrajectoryConverter::new(data).to_binary(true),
        Err(SimulariumError::Data(_))
    ));
}

#[test]
fn n_timesteps_limits_the_output() {
    let mut data = load_fixture("three_default_agents");
    data.agent_data.n_timesteps = Some(2);
    let file = json_writer::format_trajectory_data(&data).unwrap();
    assert_eq!(file.trajectory_info.total_steps, 2);
    assert_eq!(file.spatial_data.bundle_size, 2);
    assert_eq!(file.spatial_data.bundle_data.len(), 2);
}
