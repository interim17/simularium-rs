//! Python: `trajectory_converter.py` (`TrajectoryConverter`) and
//! `file_converter.py` (`FileConverter`).

use crate::converter::{EngineInput, ProgressReporter};
use crate::data::{DisplayData, InputFileData, PlotData, ScatterPlotData, TrajectoryData};
use crate::engine::Engine;
use crate::error::Result;
use crate::filters::Filter;
use crate::readers;
use crate::writers;
use indexmap::IndexMap;

/// Holds a trajectory and offers everything one does with it: add plots,
/// apply filters, and produce `.simularium` file contents.
///
/// In Python every engine converter is a *subclass* of `TrajectoryConverter`.
/// Rust has no inheritance; here this one struct wraps a [`TrajectoryData`],
/// and there are several ways to obtain that data:
///
/// - [`TrajectoryConverter::new`]: data you built in memory;
/// - [`TrajectoryConverter::from_simularium_file`]: an existing `.simularium`
///   file (Python's `FileConverter`);
/// - [`TrajectoryConverter::from_engine`]: a simulation engine's output, via
///   the engine registry.
#[derive(Debug, Clone, PartialEq)]
pub struct TrajectoryConverter {
    data: TrajectoryData,
}

impl TrajectoryConverter {
    /// Wraps in-memory trajectory data.
    pub fn new(data: TrajectoryData) -> Self {
        Self { data }
    }

    /// Loads a `.simularium` file, JSON or binary. See
    /// [`readers::read_simularium`] for `display_data`.
    pub fn from_simularium_file(
        input_file: &InputFileData,
        display_data: &IndexMap<usize, DisplayData>,
    ) -> Result<Self> {
        Ok(Self::new(readers::read_simularium(
            input_file,
            display_data,
        )?))
    }

    /// Converts a simulation engine's output.
    pub fn from_engine(
        engine: Engine,
        input: EngineInput,
        progress: &mut ProgressReporter<'_>,
    ) -> Result<Self> {
        Ok(Self::new(engine.convert(input, progress)?))
    }

    /// The trajectory (read-only).
    pub fn data(&self) -> &TrajectoryData {
        &self.data
    }

    /// The trajectory, for modification in place.
    pub fn data_mut(&mut self) -> &mut TrajectoryData {
        &mut self.data
    }

    /// Gives the trajectory back, consuming the converter. (`self` without
    /// `&` means the method takes ownership; the converter cannot be used
    /// afterwards, and no copy of the data is made.)
    pub fn into_data(self) -> TrajectoryData {
        self.data
    }

    /// Adds a plot to be rendered next to the trajectory
    /// (Python: `add_plot(data, plot_type)`; the plot type is the enum variant).
    pub fn add_plot(&mut self, plot: &PlotData) -> Result<()> {
        self.data.plots.push(plot.to_json()?);
        Ok(())
    }

    /// Adds a scatter plot of the number of agents of each type over time.
    /// States after a `#` in a type name are ignored: `actin#bound` counts as
    /// `actin`. Python's defaults for the two titles are
    /// [`Self::DEFAULT_AGENTS_PLOT_TITLE`] and
    /// [`Self::DEFAULT_AGENTS_PLOT_YAXIS_TITLE`].
    pub fn add_number_of_agents_plot(&mut self, plot_title: &str, yaxis_title: &str) -> Result<()> {
        let agent_data = &self.data.agent_data;
        agent_data.validate()?;
        let total_steps = agent_data.total_timesteps();
        // type name -> count at each timestep, in order of first appearance
        let mut n_agents: IndexMap<String, Vec<f64>> = IndexMap::new();
        for t in 0..total_steps {
            for type_name in &agent_data.types[t][..agent_data.n_agents[t]] {
                // `split('#').next()` is the part before the first '#'
                let base_name = type_name.split('#').next().unwrap_or(type_name);
                if !n_agents.contains_key(base_name) {
                    n_agents.insert(base_name.to_string(), vec![0.0; total_steps]);
                }
                n_agents[base_name][t] += 1.0;
            }
        }
        let plot = ScatterPlotData::new(
            plot_title,
            format!("Time ({})", self.data.time_units),
            yaxis_title,
            agent_data.times[..total_steps].to_vec(),
            n_agents,
        )
        .with_render_mode("lines");
        self.add_plot(&PlotData::Scatter(plot))
    }

    /// Default title for [`Self::add_number_of_agents_plot`].
    pub const DEFAULT_AGENTS_PLOT_TITLE: &'static str = "Number of agents over time";
    /// Default y-axis title for [`Self::add_number_of_agents_plot`].
    pub const DEFAULT_AGENTS_PLOT_YAXIS_TITLE: &'static str = "Number of agents";

    /// Returns a filtered copy of the trajectory; the converter's own data is
    /// left untouched (Python: `filter_data`).
    ///
    /// `&[&dyn Filter]` is a slice of references to "anything implementing
    /// `Filter`", so different filter types can sit in one list:
    /// `converter.filter_data(&[&EveryNthTimestepFilter::new(2), &translate])`.
    pub fn filter_data(&self, filters: &[&dyn Filter]) -> Result<TrajectoryData> {
        // One deep copy up front (Python's `copy.deepcopy`); after that each
        // filter takes ownership of the data and passes it on.
        let mut filtered = self.data.clone();
        for filter in filters {
            filtered = filter.apply(filtered)?;
        }
        Ok(filtered)
    }

    /// The contents of a JSON `.simularium` file (Python: `to_JSON`, or
    /// `save(binary=False)` minus the file). With `validate_ids`, first
    /// checks that agent IDs fit in 32 bits.
    pub fn to_json(&self, validate_ids: bool) -> Result<String> {
        writers::json::to_json_string(&self.data, validate_ids)
    }

    /// The contents of the binary `.simularium` file(s) (Python:
    /// `save(binary=True)` minus the files). Almost always one element; a
    /// trajectory over 4 GB is split into several files of consecutive frames.
    pub fn to_binary(&self, validate_ids: bool) -> Result<Vec<Vec<u8>>> {
        writers::binary::to_binary(&self.data, validate_ids)
    }

    /// The contents of a standalone plot data JSON file
    /// (Python: `save_plot_data` minus the file).
    pub fn plot_data_json(&self) -> Result<String> {
        writers::json::plot_data_json(&self.data.plots)
    }
}
