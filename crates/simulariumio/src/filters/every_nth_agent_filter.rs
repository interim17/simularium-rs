//! Python: `filters/every_nth_agent_filter.py`

use super::Filter;
use crate::data::{AgentData, TrajectoryData};
use crate::error::Result;
use indexmap::IndexMap;
use std::collections::HashMap;

/// Reduces the number of agents in each frame by keeping only every nth
/// agent of each type.
#[derive(Debug, Clone)]
pub struct EveryNthAgentFilter {
    /// N for agents of each type name: keep every nth agent of that type and
    /// filter out the others. An N of 0 removes the type entirely.
    pub n_per_type: IndexMap<String, usize>,
    /// N for agents of any type not in `n_per_type`. Use 1 to keep them all.
    pub default_n: usize,
}

impl EveryNthAgentFilter {
    pub fn new(n_per_type: IndexMap<String, usize>, default_n: usize) -> Self {
        Self {
            n_per_type,
            default_n,
        }
    }
}

impl Filter for EveryNthAgentFilter {
    fn apply(&self, mut data: TrajectoryData) -> Result<TrajectoryData> {
        let source = &data.agent_data;
        source.validate()?;
        let dimensions = source.get_dimensions();
        let mut result = AgentData::from_dimensions(dimensions);
        result
            .times
            .copy_from_slice(&source.times[..dimensions.total_steps]);
        result.draw_fiber_points = source.draw_fiber_points;
        result.display_data = source.display_data.clone();
        for t in 0..dimensions.total_steps {
            // how many agents of each type were seen so far in this frame
            let mut n_found: HashMap<&str, usize> = HashMap::new();
            let mut new_agent_index = 0;
            for a in 0..source.n_agents[t] {
                let type_name = source.types[t][a].as_str();
                // `entry().or_insert(0)` gives a writable reference to the
                // counter, creating it at 0 the first time.
                let seen = n_found.entry(type_name).or_insert(0);
                let index_within_type = *seen;
                *seen += 1;
                // `copied()` turns the `Option<&usize>` from the lookup into `Option<usize>`
                let inc = self
                    .n_per_type
                    .get(type_name)
                    .copied()
                    .unwrap_or(self.default_n);
                if inc < 1 || !index_within_type.is_multiple_of(inc) {
                    continue;
                }
                let b = new_agent_index;
                result.viz_types[(t, b)] = source.viz_types[(t, a)];
                result.unique_ids[(t, b)] = source.unique_ids[(t, a)];
                result.types[t].push(source.types[t][a].clone());
                result.positions[(t, b)].copy_from_slice(&source.positions[(t, a)]);
                result.radii[(t, b)] = source.radii[(t, a)];
                result.rotations[(t, b)].copy_from_slice(&source.rotations[(t, a)]);
                let subpoints = source.agent_subpoints(t, a);
                result.n_subpoints[(t, b)] = subpoints.len();
                result.subpoints[(t, b)][..subpoints.len()].copy_from_slice(subpoints);
                new_agent_index += 1;
            }
            result.n_agents[t] = new_agent_index;
        }
        data.agent_data = result;
        Ok(data)
    }
}
