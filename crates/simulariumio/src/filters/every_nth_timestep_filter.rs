//! Python: `filters/every_nth_timestep_filter.py`

use super::Filter;
use crate::data::{AgentData, DimensionData, TrajectoryData};
use crate::error::{Result, SimulariumError};
use std::collections::HashSet;

/// Reduces the number of timesteps by keeping only every nth one.
#[derive(Debug, Clone, Copy)]
pub struct EveryNthTimestepFilter {
    /// Keep every nth timestep, filter out all the others. Must be at least 2.
    pub n: usize,
}

impl EveryNthTimestepFilter {
    pub fn new(n: usize) -> Self {
        Self { n }
    }
}

impl Filter for EveryNthTimestepFilter {
    fn apply(&self, mut data: TrajectoryData) -> Result<TrajectoryData> {
        if self.n < 2 {
            return Err(SimulariumError::data(
                "N < 2: no timesteps will be filtered",
            ));
        }
        let source = &data.agent_data;
        source.validate()?;
        let total_steps = source.total_timesteps();
        let mut result = AgentData::from_dimensions(DimensionData {
            total_steps: total_steps.div_ceil(self.n),
            max_agents: source.max_n_agents(),
            max_subpoints: source.max_n_subpoints(),
        });
        // `step_by(n)` visits timesteps 0, n, 2n, ...; `enumerate` numbers
        // the kept ones 0, 1, 2, ... for the new tables.
        for (new_t, t) in (0..total_steps).step_by(self.n).enumerate() {
            result.times[new_t] = source.times[t];
            let n_agents = source.n_agents[t];
            result.n_agents[new_t] = n_agents;
            for a in 0..n_agents {
                result.viz_types[(new_t, a)] = source.viz_types[(t, a)];
                result.unique_ids[(new_t, a)] = source.unique_ids[(t, a)];
                result.types[new_t].push(source.types[t][a].clone());
                result.positions[(new_t, a)].copy_from_slice(&source.positions[(t, a)]);
                result.radii[(new_t, a)] = source.radii[(t, a)];
                result.rotations[(new_t, a)].copy_from_slice(&source.rotations[(t, a)]);
                let subpoints = source.agent_subpoints(t, a);
                result.n_subpoints[(new_t, a)] = subpoints.len();
                result.subpoints[(new_t, a)][..subpoints.len()].copy_from_slice(subpoints);
            }
        }
        // Keep display data only for the types that still occur.
        let remaining_types: HashSet<&String> = result.types.iter().flatten().collect();
        let display_data = source
            .display_data
            .iter()
            .filter(|(type_name, _)| remaining_types.contains(type_name))
            .map(|(type_name, display)| (type_name.clone(), display.clone()))
            .collect();
        result.display_data = display_data;
        // Upstream quirk kept on purpose: Python builds the result from fresh
        // tables and does not carry `draw_fiber_points` over, so it is false
        // after this filter.
        data.agent_data = result;
        Ok(data)
    }
}
