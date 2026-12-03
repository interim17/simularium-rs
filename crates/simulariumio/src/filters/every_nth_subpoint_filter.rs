//! Python: `filters/every_nth_subpoint_filter.py`

use super::{Filter, subpoint_values_per_item};
use crate::data::TrajectoryData;
use crate::error::{Result, SimulariumError};
use indexmap::IndexMap;

/// Reduces the number of subpoints of each agent by keeping only every nth
/// item (fiber point, or sphere of a sphere group).
#[derive(Debug, Clone)]
pub struct EveryNthSubpointFilter {
    /// N for agents of each type name: keep every nth subpoint item.
    pub n_per_type: IndexMap<String, usize>,
    /// N for agents of any type not in `n_per_type`. Use 1 to keep them all.
    pub default_n: usize,
}

impl EveryNthSubpointFilter {
    pub fn new(n_per_type: IndexMap<String, usize>, default_n: usize) -> Self {
        Self {
            n_per_type,
            default_n,
        }
    }
}

impl Filter for EveryNthSubpointFilter {
    fn apply(&self, mut data: TrajectoryData) -> Result<TrajectoryData> {
        let agent_data = &mut data.agent_data;
        agent_data.validate()?;
        for t in 0..agent_data.total_timesteps() {
            for a in 0..agent_data.n_agents[t] {
                let Some(values_per_item) = subpoint_values_per_item(agent_data, t, a)? else {
                    continue;
                };
                let type_name = &agent_data.types[t][a];
                let inc = self
                    .n_per_type
                    .get(type_name)
                    .copied()
                    .unwrap_or(self.default_n);
                if inc < 1 {
                    return Err(SimulariumError::data(format!(
                        "EveryNthSubpointFilter: N for type {type_name} must be at least 1"
                    )));
                }
                // Keep every `inc`-th item. The kept values are gathered in a
                // new Vec first, because we cannot read from and write to the
                // same row at once; `flatten` turns the kept items (slices)
                // back into one run of numbers.
                let kept: Vec<f64> = agent_data
                    .agent_subpoints(t, a)
                    .chunks_exact(values_per_item)
                    .step_by(inc)
                    .flatten()
                    .copied()
                    .collect();
                let row = &mut agent_data.subpoints[(t, a)];
                row.fill(0.0);
                row[..kept.len()].copy_from_slice(&kept);
                agent_data.n_subpoints[(t, a)] = kept.len();
            }
        }
        Ok(data)
    }
}
