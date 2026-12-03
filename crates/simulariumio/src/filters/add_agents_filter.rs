//! Python: `filters/add_agents_filter.py`

use super::Filter;
use crate::data::{AgentData, TrajectoryData};
use crate::error::Result;

/// Adds the given agents to each frame of the simulation.
#[derive(Debug, Clone)]
pub struct AddAgentsFilter {
    /// Agent data to append to the trajectory. It must have the same number
    /// of timesteps as the trajectory.
    pub new_agent_data: AgentData,
}

impl AddAgentsFilter {
    pub fn new(new_agent_data: AgentData) -> Self {
        Self { new_agent_data }
    }
}

impl Filter for AddAgentsFilter {
    // `mut data` makes the parameter (which this function owns) modifiable.
    fn apply(&self, mut data: TrajectoryData) -> Result<TrajectoryData> {
        data.append_agents(&self.new_agent_data)?;
        Ok(data)
    }
}
