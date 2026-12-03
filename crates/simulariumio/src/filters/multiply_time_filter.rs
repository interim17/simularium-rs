//! Python: `filters/multiply_time_filter.py`

use super::Filter;
use crate::data::TrajectoryData;
use crate::error::Result;
use serde_json::Value;

/// Scales the time stamp of each simulation frame by a multiplier.
#[derive(Debug, Clone, Copy)]
pub struct MultiplyTimeFilter {
    /// The number to multiply time values by.
    pub multiplier: f64,
    /// Also multiply the x values of plots whose x-axis title mentions "time"?
    pub apply_to_plots: bool,
}

impl MultiplyTimeFilter {
    /// A filter that also applies to plots (the Python default).
    pub fn new(multiplier: f64) -> Self {
        Self {
            multiplier,
            apply_to_plots: true,
        }
    }
}

impl Filter for MultiplyTimeFilter {
    fn apply(&self, mut data: TrajectoryData) -> Result<TrajectoryData> {
        if self.apply_to_plots {
            for plot in &mut data.plots {
                // `pointer` follows a path into nested JSON, returning None
                // if any step is missing (Python would raise KeyError; plots
                // of an unexpected shape are simply left alone here).
                let is_time_plot = plot
                    .pointer("/layout/xaxis/title")
                    .and_then(Value::as_str)
                    .is_some_and(|title| title.to_lowercase().contains("time"));
                if !is_time_plot {
                    continue;
                }
                let Some(traces) = plot.get_mut("data").and_then(Value::as_array_mut) else {
                    continue;
                };
                for trace in traces {
                    let Some(xs) = trace.get_mut("x").and_then(Value::as_array_mut) else {
                        continue;
                    };
                    for x in xs {
                        if let Some(number) = x.as_f64() {
                            *x = Value::from(self.multiplier * number);
                        }
                    }
                }
            }
        }
        for time in &mut data.agent_data.times {
            *time *= self.multiplier;
        }
        Ok(data)
    }
}
