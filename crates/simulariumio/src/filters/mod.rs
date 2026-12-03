//! Filters: transformations applied to a whole trajectory
//! (Python: the `simulariumio.filters` package).
//!
//! Each filter is a small struct holding its parameters and implementing the
//! [`Filter`] trait. Apply them with
//! [`TrajectoryConverter::filter_data`](crate::TrajectoryConverter::filter_data).

mod add_agents_filter;
mod every_nth_agent_filter;
mod every_nth_subpoint_filter;
mod every_nth_timestep_filter;
mod multiply_space_filter;
mod multiply_time_filter;
mod transform_spatial_axes_filter;
mod translate_filter;

pub use add_agents_filter::AddAgentsFilter;
pub use every_nth_agent_filter::EveryNthAgentFilter;
pub use every_nth_subpoint_filter::EveryNthSubpointFilter;
pub use every_nth_timestep_filter::EveryNthTimestepFilter;
pub use multiply_space_filter::MultiplySpaceFilter;
pub use multiply_time_filter::MultiplyTimeFilter;
pub use transform_spatial_axes_filter::TransformSpatialAxesFilter;
pub use translate_filter::TranslateFilter;

use crate::data::{AgentData, TrajectoryData};
use crate::error::{Result, SimulariumError};

/// Something that transforms a trajectory (Python: the abstract class `Filter`).
///
/// A *trait* is Rust's interface: any type with an `impl Filter for ...`
/// block can be used wherever a filter is expected. `&dyn Filter` is a
/// reference to "some filter, whichever concrete type it is", which is how a
/// list of different filters is passed around.
pub trait Filter {
    /// Applies the filter and returns the filtered trajectory.
    ///
    /// `data` is taken *by value*: the caller hands over ownership, the filter
    /// may reuse or modify it freely (no defensive copy needed), and hands
    /// the result back. Chaining filters therefore never copies the
    /// trajectory.
    fn apply(&self, data: TrajectoryData) -> Result<TrajectoryData>;
}

/// For an agent with subpoints: how many values make up one item (3 for a
/// fiber point, 4 for a sphere of a sphere group), after checking that its
/// subpoints divide evenly into items. `None` if the agent has no subpoints.
/// Split `agent_data.agent_subpoints(t, a)` with `.chunks_exact(n)` to walk
/// the items (Python: `Filter.get_items_from_subpoints`).
///
/// `&mut` because looking up the display type records a default for agent
/// types that have none (see [`AgentData::display_type_for_agent`]).
pub fn subpoint_values_per_item(
    agent_data: &mut AgentData,
    time_index: usize,
    agent_index: usize,
) -> Result<Option<usize>> {
    let n_subpoints = agent_data.n_subpoints[(time_index, agent_index)];
    if n_subpoints < 1 {
        return Ok(None);
    }
    let display_type = agent_data.display_type_for_agent(time_index, agent_index);
    let values_per_item = display_type.subpoint_values_per_item();
    if !n_subpoints.is_multiple_of(values_per_item) {
        return Err(SimulariumError::data(format!(
            "agent {agent_index} at timestep {time_index} has {n_subpoints} subpoint values, \
             which is not a multiple of the {values_per_item} values per item of display type {display_type}"
        )));
    }
    Ok(Some(values_per_item))
}
