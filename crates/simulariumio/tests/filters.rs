//! The filters, checked against what the Python filters produce for the same
//! inputs (`tests/data/golden/filter_<filter>__<input>.json`).
//!
//! Python: the nine files under `tests/filters/`. Those tests run each filter
//! on a version 1 Cytosim file (`cytosim` below); the goldens also cover the
//! hand-built fixtures of `conftest.py`.

mod common;

use common::{assert_matches_golden_json, load_fixture, read_text};
use indexmap::IndexMap;
use simulariumio::filters::{
    AddAgentsFilter, EveryNthAgentFilter, EveryNthSubpointFilter, EveryNthTimestepFilter, Filter,
    MultiplySpaceFilter, MultiplyTimeFilter, TransformSpatialAxesFilter, TranslateFilter,
};
use simulariumio::{
    DisplayData, DisplayType, InputFileData, PlotData, ScatterPlotData, SimulariumError,
    TrajectoryConverter, TrajectoryData,
};

/// Shorthand for building a `name -> value` map from a list of pairs.
/// Generic over the value type `V`.
fn map<V: Clone>(pairs: &[(&str, V)]) -> IndexMap<String, V> {
    pairs
        .iter()
        .map(|(name, value)| (name.to_string(), value.clone()))
        .collect()
}

/// The version 1 Cytosim file of the Python filter tests, with the display
/// data those tests supply for its seven type IDs.
fn cytosim() -> TrajectoryConverter {
    let names = [
        "microtubule",
        "actin",
        "aster",
        "vesicle",
        "kinesin",
        "dynein",
        "motor complex",
    ];
    let display_data: IndexMap<usize, DisplayData> = names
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
        .collect();
    let input = InputFileData::new(read_text("simularium/cytosim_v1.json")).unwrap();
    TrajectoryConverter::from_simularium_file(&input, &display_data).unwrap()
}

/// Applies one filter and compares the JSON output with Python's.
fn check(converter: &TrajectoryConverter, filter: &dyn Filter, golden_name: &str) {
    let filtered = converter.filter_data(&[filter]).unwrap();
    let json = TrajectoryConverter::new(filtered).to_json(true).unwrap();
    // Byte-identical to Python's output, with one exception: the sphere group
    // fixture's subpoints are an INTEGER numpy array in Python, so negating a
    // zero there gives `0.0` where float arithmetic gives `-0.0`. Equal
    // numbers, different spelling; that case is compared number by number.
    let exact = golden_name != "filter_transform_axes__sphere_group_agents";
    assert_matches_golden_json(&json, golden_name, exact);
}

/// The filters the golden generator applies to the hand-built fixtures.
/// `Box<dyn Filter>` is an owned filter of any concrete type, which lets
/// different filter structs share one list.
fn fixture_filters() -> Vec<(&'static str, Box<dyn Filter>)> {
    vec![
        (
            "every_nth_agent",
            Box::new(EveryNthAgentFilter::new(map(&[("A", 1), ("C", 3)]), 2)),
        ),
        (
            "every_nth_subpoint",
            Box::new(EveryNthSubpointFilter::new(map(&[("A", 3)]), 2)),
        ),
        (
            "every_nth_timestep",
            Box::new(EveryNthTimestepFilter::new(2)),
        ),
        ("multiply_space", Box::new(MultiplySpaceFilter::new(0.5))),
        ("multiply_time", Box::new(MultiplyTimeFilter::new(3.0))),
        (
            "transform_axes",
            Box::new(TransformSpatialAxesFilter::new(&["-Z", "-Y", "+X"]).unwrap()),
        ),
        (
            "translate",
            Box::new(TranslateFilter::new(
                map(&[("A", [10.0, 0.0, 50.0])]),
                [1.0, 2.0, 3.0],
            )),
        ),
    ]
}

#[test]
fn filters_match_python_on_the_fixtures() {
    // Combinations Python cannot run (it raises on data without subpoints, or
    // on the placeholder plots of some fixtures) have no golden file. The
    // Rust filters handle them; that is checked in the tests further down.
    let python_raises = [
        ("every_nth_agent", "three_default_agents"),
        ("every_nth_timestep", "three_default_agents"),
        ("multiply_time", "fiber_agents"),
        ("multiply_time", "mixed_agents"),
        ("multiply_time", "sphere_group_agents"),
    ];
    let mut compared = 0;
    for fixture in [
        "three_default_agents",
        "fiber_agents",
        "mixed_agents",
        "sphere_group_agents",
    ] {
        let converter = TrajectoryConverter::new(load_fixture(fixture));
        for (filter_name, filter) in fixture_filters() {
            if python_raises.contains(&(filter_name, fixture)) {
                // must still work here
                converter.filter_data(&[filter.as_ref()]).unwrap();
                continue;
            }
            check(
                &converter,
                filter.as_ref(),
                &format!("filter_{filter_name}__{fixture}"),
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 23);
}

/// Python: filters/test_every_nth_agent_filter.py
#[test]
fn every_nth_agent_filter() {
    let n_per_type = map(&[
        ("microtubule", 3),
        ("actin", 1),
        ("vesicle", 2),
        ("dynein", 2),
        ("motor complex", 1),
    ]);
    check(
        &cytosim(),
        &EveryNthAgentFilter::new(n_per_type, 2),
        "filter_every_nth_agent__cytosim",
    );
}

/// Python: filters/test_every_nth_subpoint_filter.py
#[test]
fn every_nth_subpoint_filter() {
    let filter = EveryNthSubpointFilter::new(map(&[("microtubule", 3)]), 2);
    check(&cytosim(), &filter, "filter_every_nth_subpoint__cytosim");
}

/// Python: filters/test_every_nth_timestep_filter.py
#[test]
fn every_nth_timestep_filter() {
    check(
        &cytosim(),
        &EveryNthTimestepFilter::new(2),
        "filter_every_nth_timestep__cytosim",
    );
}

/// Python: filters/test_multiply_space_filter.py
#[test]
fn multiply_space_filter() {
    check(
        &cytosim(),
        &MultiplySpaceFilter::new(10.0),
        "filter_multiply_space__cytosim",
    );
}

/// Python: filters/test_multiply_time_filter.py (a scatter plot over time is
/// added first, so the filter has plot data to scale too).
#[test]
fn multiply_time_filter() {
    let mut converter = cytosim();
    let ytraces = map(&[
        (
            "agent1",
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
        ),
        (
            "agent2",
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
        ),
        (
            "agent3",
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
        ),
    ]);
    let plot = ScatterPlotData::new(
        "Test Scatterplot 1",
        "time (ns)",
        "concentration (uM)",
        (0..10).map(f64::from).collect(),
        ytraces,
    )
    .with_render_mode("lines");
    converter.add_plot(&PlotData::Scatter(plot)).unwrap();
    check(
        &converter,
        &MultiplyTimeFilter::new(100.0),
        "filter_multiply_time__cytosim",
    );

    // with apply_to_plots off, the plot keeps its x values
    let filter = MultiplyTimeFilter {
        multiplier: 100.0,
        apply_to_plots: false,
    };
    let filtered = converter.filter_data(&[&filter]).unwrap();
    assert_eq!(filtered.plots, converter.data().plots);
    assert_eq!(
        filtered.agent_data.times[1],
        100.0 * converter.data().agent_data.times[1]
    );
}

/// Python: filters/test_transform_spatial_axes_filter.py
#[test]
fn transform_spatial_axes_filter() {
    let filter = TransformSpatialAxesFilter::new(&["+X", "-Z", "+Y"]).unwrap();
    check(&cytosim(), &filter, "filter_transform_axes__cytosim");
}

/// Python: filters/test_translate_filter.py
#[test]
fn translate_filter() {
    let filter = TranslateFilter::new(map(&[("microtubule", [10.0, 0.0, 50.0])]), [0.0; 3]);
    check(&cytosim(), &filter, "filter_translate__cytosim");
}

/// Python: filters/test_add_agents_filter.py
#[test]
fn add_agents_filter() {
    let converter = TrajectoryConverter::new(load_fixture("three_default_agents"));
    let filter = AddAgentsFilter::new(load_fixture("three_default_agents").agent_data);
    check(
        &converter,
        &filter,
        "filter_add_agents__three_default_agents",
    );

    // different numbers of timesteps cannot be combined
    let mut shorter = load_fixture("three_default_agents").agent_data;
    shorter.n_timesteps = Some(2);
    let result = converter.filter_data(&[&AddAgentsFilter::new(shorter)]);
    assert!(matches!(result, Err(SimulariumError::Data(_))));
}

#[test]
fn added_agents_follow_the_existing_ones_in_uneven_frames() {
    // frame 0 has 1 agent, frame 1 has 3; Python would misplace the additions
    let mut data = load_fixture("three_default_agents");
    data.agent_data.n_agents[0] = 1;
    let addition = load_fixture("sphere_group_agents").agent_data;
    let combined = TrajectoryConverter::new(data.clone())
        .filter_data(&[&AddAgentsFilter::new(addition.clone())])
        .unwrap();
    let agents = &combined.agent_data;
    assert_eq!(agents.n_agents, vec![3, 5, 5]);
    assert_eq!(agents.types[0], vec!["C", "A", "B"]);
    assert_eq!(&agents.positions[(0, 1)], &addition.positions[(0, 0)]);
    assert_eq!(agents.agent_subpoints(0, 1), addition.agent_subpoints(0, 0));
    assert_eq!(agents.agent_subpoints(1, 4), addition.agent_subpoints(1, 1));
    // the added agents' IDs 0 and 1 were taken, so they got the next free ones
    assert_eq!(agents.unique_ids.row(1), &[0, 1, 2, 3, 4]);
    assert_eq!(&agents.unique_ids.row(0)[..3], &[0, 3, 4]);
    // and the result can be written
    assert!(TrajectoryConverter::new(combined).to_json(true).is_ok());
}

#[test]
fn filters_chain_without_touching_the_original() {
    let converter = TrajectoryConverter::new(load_fixture("mixed_agents"));
    let before: TrajectoryData = converter.data().clone();
    let filtered = converter
        .filter_data(&[
            &EveryNthTimestepFilter::new(2),
            &MultiplySpaceFilter::new(2.0),
            &TranslateFilter::new(IndexMap::new(), [1.0, 2.0, 3.0]),
        ])
        .unwrap();
    assert_eq!(converter.data(), &before);
    let json = TrajectoryConverter::new(filtered).to_json(true).unwrap();
    assert_matches_golden_json(&json, "filter_chain__mixed_agents", true);
}

#[test]
fn filter_parameter_errors() {
    let converter = TrajectoryConverter::new(load_fixture("fiber_agents"));
    // Python: "N < 2: no timesteps will be filtered"
    let error = converter
        .filter_data(&[&EveryNthTimestepFilter::new(1)])
        .unwrap_err();
    assert_eq!(
        error,
        SimulariumError::Data("N < 2: no timesteps will be filtered".to_string())
    );
    // an N of 0 would divide by zero in Python
    let filter = EveryNthSubpointFilter::new(IndexMap::new(), 0);
    assert!(matches!(
        converter.filter_data(&[&filter]),
        Err(SimulariumError::Data(_))
    ));
    // an N of 0 for agents removes them all
    let filtered = converter
        .filter_data(&[&EveryNthAgentFilter::new(IndexMap::new(), 0)])
        .unwrap();
    assert_eq!(filtered.agent_data.n_agents, vec![0, 0, 0]);
}
