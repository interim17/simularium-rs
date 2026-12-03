//! Python: `data_objects/dimension_data.py`

use crate::error::{Result, SimulariumError};
use std::fmt;

/// Which dimension of the agent tables an operation applies to. Python passes
/// a bare `axis: int` (0, 1 or 2); an enum makes a wrong value impossible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Axis 0: timesteps.
    Time,
    /// Axis 1: agents per timestep.
    Agents,
    /// Axis 2: subpoint values per agent.
    Subpoints,
}

/// The shape of the tables inside an `AgentData`.
///
/// `Copy` because it is three plain integers: assigning it duplicates it (like
/// a JS number) instead of moving ownership. `Eq` (on top of `PartialEq`) says
/// equality is total, which integers have and floats (NaN!) do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DimensionData {
    /// The total number of timesteps in a trajectory.
    pub total_steps: usize,
    /// The number of agents at the timestep with the most agents.
    pub max_agents: usize,
    /// The number of subpoint values on the agent with the most subpoints.
    pub max_subpoints: usize,
}

impl DimensionData {
    /// Dimensions without subpoints.
    pub fn new(total_steps: usize, max_agents: usize) -> Self {
        Self {
            total_steps,
            max_agents,
            max_subpoints: 0,
        }
    }

    /// Adds the given dimensions to these and returns the sum.
    ///
    /// When adding along the agent axis both sides must describe the same
    /// number of timesteps (you can only put more agents into existing
    /// frames); along any other axis the timesteps add up too.
    pub fn add(&self, added: &DimensionData, axis: Axis) -> Result<DimensionData> {
        let total_steps = if axis == Axis::Agents {
            if self.total_steps > 0 && added.total_steps != self.total_steps {
                return Err(SimulariumError::data(format!(
                    "Total steps must be equal when adding dimensions on agent axis: {} != {}",
                    added.total_steps, self.total_steps
                )));
            }
            added.total_steps
        } else {
            self.total_steps + added.total_steps
        };
        Ok(DimensionData {
            total_steps,
            max_agents: self.max_agents + added.max_agents,
            max_subpoints: self.max_subpoints + added.max_subpoints,
        })
    }
}

impl fmt::Display for DimensionData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} timesteps X {} agents X {} subpoints",
            self.total_steps, self.max_agents, self.max_subpoints
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_on_agent_axis() {
        let a = DimensionData {
            total_steps: 3,
            max_agents: 4,
            max_subpoints: 6,
        };
        let b = DimensionData {
            total_steps: 3,
            max_agents: 2,
            max_subpoints: 0,
        };
        let sum = a.add(&b, Axis::Agents).unwrap();
        assert_eq!(
            sum,
            DimensionData {
                total_steps: 3,
                max_agents: 6,
                max_subpoints: 6
            }
        );
        assert_eq!(sum.to_string(), "3 timesteps X 6 agents X 6 subpoints");
    }

    #[test]
    fn agent_axis_requires_equal_steps() {
        let a = DimensionData::new(3, 4);
        let b = DimensionData::new(2, 4);
        assert!(matches!(
            a.add(&b, Axis::Agents),
            Err(SimulariumError::Data(_))
        ));
        // ...but the time axis just adds them up
        assert_eq!(a.add(&b, Axis::Time).unwrap().total_steps, 5);
    }
}
