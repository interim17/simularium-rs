//! Plot inputs and their conversion to the JSON the viewer draws.
//!
//! Python: `data_objects/scatter_plot_data.py`, `histogram_plot_data.py` and
//! the `plot_readers/` package. In Python the "readers" are classes chosen by
//! a string (`plot_type="scatter"`); here each plot type simply has a
//! `to_json` method, and [`PlotData`] is the enum that holds either.

use crate::constants::DEFAULT_PLOT_MODE;
use crate::error::{Result, SimulariumError};
use indexmap::IndexMap;
use serde_json::{Value, json};

/// Data for a scatter plot: one x-trace shared by any number of y-traces.
#[derive(Debug, Clone, PartialEq)]
pub struct ScatterPlotData {
    /// Display title for the plot.
    pub title: String,
    /// Label (with units) for the x-axis.
    pub xaxis_title: String,
    /// Label (with units) for the y-axis.
    pub yaxis_title: String,
    /// Values for x, the independent variable.
    pub xtrace: Vec<f64>,
    /// y-trace display names, each mapped to its values. Every trace must be
    /// as long as `xtrace`. An `IndexMap` keeps the traces in the order they
    /// were added, which is the order the viewer lists them in.
    pub ytraces: IndexMap<String, Vec<f64>>,
    /// How to draw the data points: `"markers"` (points, the default) or
    /// `"lines"` (connect the points).
    pub render_mode: String,
}

impl ScatterPlotData {
    /// A scatter plot drawn with markers.
    pub fn new(
        title: impl Into<String>,
        xaxis_title: impl Into<String>,
        yaxis_title: impl Into<String>,
        xtrace: Vec<f64>,
        ytraces: IndexMap<String, Vec<f64>>,
    ) -> Self {
        Self {
            title: title.into(),
            xaxis_title: xaxis_title.into(),
            yaxis_title: yaxis_title.into(),
            xtrace,
            ytraces,
            render_mode: DEFAULT_PLOT_MODE.to_string(),
        }
    }

    /// Sets the render mode (`"markers"` or `"lines"`).
    pub fn with_render_mode(mut self, render_mode: impl Into<String>) -> Self {
        self.render_mode = render_mode.into();
        self
    }

    /// The plot shaped for the `.simularium` format
    /// (Python: `ScatterPlotReader.read`).
    pub fn to_json(&self) -> Result<Value> {
        let mut traces = Vec::new();
        for (name, ytrace) in &self.ytraces {
            if ytrace.len() != self.xtrace.len() {
                return Err(SimulariumError::data(format!(
                    "y-trace {name} has a different length than x-trace"
                )));
            }
            // The `json!` macro builds a `serde_json::Value` from JSON-looking
            // syntax; Rust values inside it are converted automatically.
            traces.push(json!({
                "name": name,
                "type": "scatter",
                "x": self.xtrace,
                "y": ytrace,
                "mode": self.render_mode,
            }));
        }
        Ok(json!({
            "layout": {
                "title": self.title,
                "xaxis": {"title": self.xaxis_title},
                "yaxis": {"title": self.yaxis_title},
            },
            "data": traces,
        }))
    }
}

/// Data for a histogram: the viewer bins each trace's values itself.
#[derive(Debug, Clone, PartialEq)]
pub struct HistogramPlotData {
    /// Display title for the plot.
    pub title: String,
    /// Label (with units) for the x-axis.
    pub xaxis_title: String,
    /// Trace display names, each mapped to its values.
    pub traces: IndexMap<String, Vec<f64>>,
}

impl HistogramPlotData {
    /// The plot shaped for the `.simularium` format
    /// (Python: `HistogramPlotReader.read`).
    pub fn to_json(&self) -> Value {
        // `.iter().map(...).collect()` is `Object.entries(traces).map(...)`.
        // `collect` builds whatever collection the type annotation asks for.
        let traces: Vec<Value> = self
            .traces
            .iter()
            .map(|(name, values)| json!({"name": name, "type": "histogram", "x": values}))
            .collect();
        json!({
            "layout": {
                "title": self.title,
                "xaxis": {"title": self.xaxis_title},
                "yaxis": {"title": "frequency"},
            },
            "data": traces,
        })
    }
}

/// Any plot this crate can produce. Python selects the plot kind with a string
/// (`"scatter"` / `"histogram"`) next to the data; an enum carries both the
/// kind and the data, and the compiler checks every kind is handled.
#[derive(Debug, Clone, PartialEq)]
pub enum PlotData {
    Scatter(ScatterPlotData),
    Histogram(HistogramPlotData),
}

impl PlotData {
    /// The plot shaped for the `.simularium` format.
    pub fn to_json(&self) -> Result<Value> {
        match self {
            PlotData::Scatter(scatter) => scatter.to_json(),
            PlotData::Histogram(histogram) => Ok(histogram.to_json()),
        }
    }

    /// The Python `plot_type` string for this plot.
    pub fn plot_type(&self) -> &'static str {
        match self {
            PlotData::Scatter(_) => "scatter",
            PlotData::Histogram(_) => "histogram",
        }
    }
}

/// Checks a plot type name coming from a UI or config file. Unknown names give
/// [`SimulariumError::UnsupportedPlotType`] (Python: `_determine_plot_reader`).
pub fn check_plot_type(plot_type: &str) -> Result<()> {
    match plot_type {
        "scatter" | "histogram" => Ok(()),
        other => Err(SimulariumError::UnsupportedPlotType(other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scatter_plot_json() {
        let mut ytraces = IndexMap::new();
        ytraces.insert("b".to_string(), vec![3.0, 4.0]);
        ytraces.insert("a".to_string(), vec![5.0, 6.0]);
        let plot = ScatterPlotData::new("T", "time (ns)", "conc", vec![0.0, 1.0], ytraces)
            .with_render_mode("lines");
        let expected = json!({
            "layout": {"title": "T", "xaxis": {"title": "time (ns)"}, "yaxis": {"title": "conc"}},
            "data": [
                {"name": "b", "type": "scatter", "x": [0.0, 1.0], "y": [3.0, 4.0], "mode": "lines"},
                {"name": "a", "type": "scatter", "x": [0.0, 1.0], "y": [5.0, 6.0], "mode": "lines"},
            ],
        });
        assert_eq!(plot.to_json().unwrap(), expected);
    }

    #[test]
    fn scatter_trace_lengths_must_match() {
        let mut ytraces = IndexMap::new();
        ytraces.insert("short".to_string(), vec![1.0]);
        let plot = ScatterPlotData::new("T", "x", "y", vec![0.0, 1.0], ytraces);
        assert!(matches!(plot.to_json(), Err(SimulariumError::Data(_))));
    }

    #[test]
    fn histogram_plot_json() {
        let mut traces = IndexMap::new();
        traces.insert("crosslinked".to_string(), vec![1.0, 2.0, 2.0]);
        let plot = HistogramPlotData {
            title: "H".into(),
            xaxis_title: "len".into(),
            traces,
        };
        let expected = json!({
            "layout": {"title": "H", "xaxis": {"title": "len"}, "yaxis": {"title": "frequency"}},
            "data": [{"name": "crosslinked", "type": "histogram", "x": [1.0, 2.0, 2.0]}],
        });
        assert_eq!(PlotData::Histogram(plot).to_json().unwrap(), expected);
    }

    #[test]
    fn unknown_plot_type() {
        assert!(check_plot_type("scatter").is_ok());
        let error = check_plot_type("pie").unwrap_err();
        assert_eq!(
            error.to_string(),
            "simulariumio does not support this plot type: 'pie'."
        );
    }
}
