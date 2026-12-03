//! Moving and scaling agent data: the geometry helpers every engine
//! converter needs.
//!
//! Python keeps these as static methods on `TrajectoryConverter` plus
//! `utils.translate_agent_positions`. Rust has free functions, so they are
//! simply functions in a module.

use crate::constants::{VALUES_PER_3D_POINT, viewer_dimension_range};
use crate::data::AgentData;
use crate::util::is_close;
use indexmap::IndexMap;

/// Adds an XYZ translation to the position of every agent
/// (Python: `utils.translate_agent_positions`). Agents whose type name is a
/// key of `translation_per_type` get that translation, all others
/// `default_translation`. Subpoints are not moved.
///
/// `&mut AgentData` is an exclusive, writable borrow: the function changes
/// the caller's data in place and nothing is copied or returned.
pub fn translate_agent_positions(
    agent_data: &mut AgentData,
    default_translation: [f64; 3],
    translation_per_type: &IndexMap<String, [f64; 3]>,
) {
    let total_steps = agent_data.total_timesteps().min(agent_data.n_agents.len());
    for t in 0..total_steps {
        for a in 0..agent_data.n_agents[t].min(agent_data.positions.cols()) {
            let translation = agent_data
                .types
                .get(t)
                .and_then(|frame_types| frame_types.get(a))
                .and_then(|type_name| translation_per_type.get(type_name))
                .unwrap_or(&default_translation);
            // `iter_mut().zip(...)`: walk the position (writable) and the
            // translation side by side.
            for (value, offset) in agent_data.positions[(t, a)].iter_mut().zip(translation) {
                *value += offset;
            }
        }
    }
}

/// The smallest and largest X, Y and Z reached by any agent, counting each
/// agent's radius and its subpoints (Python: `get_min_max_positions`).
/// Returns `(min, max)`; both are zero if there are no agents.
pub fn get_min_max_positions(agent_data: &AgentData) -> ([f64; 3], [f64; 3]) {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let rows = agent_data
        .n_agents
        .len()
        .min(agent_data.positions.rows())
        .min(agent_data.radii.rows());
    for t in 0..rows {
        let n_agents = agent_data.n_agents[t]
            .min(agent_data.positions.cols())
            .min(agent_data.radii.cols());
        for a in 0..n_agents {
            let radius = agent_data.radii[(t, a)];
            for (axis, value) in agent_data.positions[(t, a)].iter().enumerate() {
                min[axis] = min[axis].min(value - radius);
                max[axis] = max[axis].max(value + radius);
            }
        }
    }
    // Subpoints: like Python, every real subpoint value is strung together
    // and read as xyz triples.
    let rows = agent_data
        .n_subpoints
        .rows()
        .min(agent_data.subpoints.rows());
    let cols = agent_data
        .n_subpoints
        .cols()
        .min(agent_data.subpoints.cols());
    let mut axis = 0;
    for t in 0..rows {
        for a in 0..cols {
            let n_subpoints = agent_data.n_subpoints[(t, a)].min(agent_data.subpoints.depth());
            for value in &agent_data.subpoints[(t, a)][..n_subpoints] {
                min[axis] = min[axis].min(*value);
                max[axis] = max[axis].max(*value);
                axis = (axis + 1) % VALUES_PER_3D_POINT;
            }
        }
    }
    if min[0] > max[0] {
        // nothing was visited: no agents at all
        return ([0.0; 3], [0.0; 3]);
    }
    (min, max)
}

/// The scale factor that brings the given extent into the range the viewer
/// displays well (Python: `_get_scale_factor_with_min_max`).
fn scale_factor_for_extent(min: [f64; 3], max: [f64; 3]) -> f64 {
    // the largest of the three side lengths
    let range = (0..VALUES_PER_3D_POINT)
        .map(|axis| max[axis] - min[axis])
        .fold(f64::NEG_INFINITY, f64::max);
    if is_close(range, 0.0) {
        1.0
    } else if range > viewer_dimension_range::MAX {
        viewer_dimension_range::MAX / range
    } else if range < viewer_dimension_range::MIN {
        viewer_dimension_range::MIN / range
    } else {
        1.0
    }
}

/// A scale factor that makes the agents' positions, radii and subpoints span
/// a size within [`viewer_dimension_range`].
pub fn calculate_scale_factor(agent_data: &AgentData) -> f64 {
    let (min, max) = get_min_max_positions(agent_data);
    scale_factor_for_extent(min, max)
}

/// Scales radii, positions and subpoints, by `input_scale_factor` if given,
/// otherwise by [`calculate_scale_factor`]. Returns the factor that was used.
pub fn scale_agent_data(agent_data: &mut AgentData, input_scale_factor: Option<f64>) -> f64 {
    // `unwrap_or_else` only runs the (expensive) calculation when no factor was given
    let scale_factor = input_scale_factor.unwrap_or_else(|| calculate_scale_factor(agent_data));
    for table in [
        agent_data.radii.as_mut_slice(),
        agent_data.positions.as_mut_slice(),
        agent_data.subpoints.as_mut_slice(),
    ] {
        for value in table {
            *value *= scale_factor;
        }
    }
    scale_factor
}

/// Centers the agents on the origin (based on the extent of positions, radii
/// and subpoints), then scales like [`scale_agent_data`]. Returns the scale
/// factor that was used.
pub fn center_and_scale_agent_data(
    agent_data: &mut AgentData,
    input_scale_factor: Option<f64>,
) -> f64 {
    let (min, max) = get_min_max_positions(agent_data);
    let translation = [0, 1, 2].map(|axis| -0.5 * (max[axis] + min[axis]));
    translate_agent_positions(agent_data, translation, &IndexMap::new());
    let scale_factor = input_scale_factor.unwrap_or_else(|| scale_factor_for_extent(min, max));
    scale_agent_data(agent_data, Some(scale_factor))
}

/// Adds up numbers in the same order as numpy's `sum`/`mean`, so the result
/// is the same down to the last bit.
///
/// Floating-point addition rounds, so the order of the additions changes
/// the last digits of a sum. A plain loop adds front to back. numpy does
/// that only for fewer than 8 numbers; beyond that it keeps 8 running
/// totals (one for every 8th number) and combines them at the end, and it
/// splits arrays of more than 128 numbers in two halves, recursively
/// ("pairwise summation", which is also more accurate).
fn numpy_sum(values: &[f64]) -> f64 {
    const BLOCK_SIZE: usize = 128;
    let n = values.len();
    if n < 8 {
        return values.iter().sum();
    }
    if n <= BLOCK_SIZE {
        // `as_chunks::<8>()` splits the slice into groups of exactly 8
        // values (each a `[f64; 8]`) and the few left over at the end.
        let (chunks, remainder) = values.as_chunks::<8>();
        let mut totals = [0.0; 8];
        for chunk in chunks {
            for (total, value) in totals.iter_mut().zip(chunk) {
                *total += value;
            }
        }
        let mut sum = ((totals[0] + totals[1]) + (totals[2] + totals[3]))
            + ((totals[4] + totals[5]) + (totals[6] + totals[7]));
        for value in remainder {
            sum += value;
        }
        return sum;
    }
    // split in two, the first part a multiple of 8 long
    let half = n / 2;
    let (first, second) = values.split_at(half - half % 8);
    numpy_sum(first) + numpy_sum(second)
}

/// For each agent with fiber subpoints, moves the agent position by the mean
/// of its subpoints and shifts the subpoints back by the same amount
/// (Python: `center_fiber_positions`).
pub fn center_fiber_positions(agent_data: &mut AgentData) {
    let rows = agent_data
        .n_subpoints
        .rows()
        .min(agent_data.subpoints.rows())
        .min(agent_data.positions.rows());
    let cols = agent_data
        .n_subpoints
        .cols()
        .min(agent_data.subpoints.cols())
        .min(agent_data.positions.cols());
    for t in 0..rows {
        for a in 0..cols {
            let n_subpoints = agent_data.n_subpoints[(t, a)].min(agent_data.subpoints.depth());
            if n_subpoints == 0 {
                continue;
            }
            let subpoints = &mut agent_data.subpoints[(t, a)][..n_subpoints];
            // `iter_mut().enumerate()` gives each coordinate of the position
            // (writable) together with its axis number 0, 1 or 2.
            for (axis, coordinate) in agent_data.positions[(t, a)].iter_mut().enumerate() {
                // every third value starting at `axis`: all the x's, y's or z's
                let count = subpoints
                    .iter()
                    .skip(axis)
                    .step_by(VALUES_PER_3D_POINT)
                    .count();
                if count == 0 {
                    continue;
                }
                let axis_values: Vec<f64> = subpoints
                    .iter()
                    .skip(axis)
                    .step_by(VALUES_PER_3D_POINT)
                    .copied()
                    .collect();
                let center = numpy_sum(&axis_values) / count as f64;
                for value in subpoints.iter_mut().skip(axis).step_by(VALUES_PER_3D_POINT) {
                    *value -= center;
                }
                *coordinate += center;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::DimensionData;

    fn two_agents() -> AgentData {
        let mut agent_data = AgentData::from_dimensions(DimensionData {
            total_steps: 1,
            max_agents: 3,
            max_subpoints: 6,
        });
        agent_data.n_agents[0] = 2;
        agent_data.types[0] = vec!["A".to_string(), "B".to_string()];
        agent_data.positions[(0, 0)].copy_from_slice(&[0.0, 0.0, 0.0]);
        agent_data.positions[(0, 1)].copy_from_slice(&[100.0, 10.0, -10.0]);
        agent_data.radii[(0, 1)] = 2.0;
        agent_data
    }

    #[test]
    fn extent_includes_radii_and_ignores_padding() {
        let mut agent_data = two_agents();
        agent_data.positions[(0, 2)].copy_from_slice(&[999.0; 3]); // padding slot
        let (min, max) = get_min_max_positions(&agent_data);
        assert_eq!(min, [-1.0, -1.0, -12.0]);
        assert_eq!(max, [102.0, 12.0, 1.0]);
        assert_eq!(calculate_scale_factor(&agent_data), 64.0 / 103.0);
    }

    #[test]
    fn extent_includes_subpoints() {
        let mut agent_data = two_agents();
        agent_data.n_subpoints[(0, 0)] = 6;
        agent_data.subpoints[(0, 0)].copy_from_slice(&[0.0, 0.0, 0.0, -500.0, 50.0, 5.0]);
        let (min, max) = get_min_max_positions(&agent_data);
        assert_eq!(min, [-500.0, -1.0, -12.0]);
        assert_eq!(max, [102.0, 50.0, 5.0]);
    }

    #[test]
    fn empty_data_has_scale_one() {
        let agent_data = AgentData::from_dimensions(DimensionData::new(2, 0));
        assert_eq!(get_min_max_positions(&agent_data), ([0.0; 3], [0.0; 3]));
        assert_eq!(calculate_scale_factor(&agent_data), 1.0);
    }

    #[test]
    fn small_scenes_are_scaled_up() {
        let mut agent_data = two_agents();
        agent_data.positions[(0, 1)].copy_from_slice(&[0.5, 0.0, 0.0]);
        agent_data.radii[(0, 0)] = 0.25;
        agent_data.radii[(0, 1)] = 0.25;
        // extent: x from -0.25 to 0.75 = 1.0 -> scale 4
        let scale = scale_agent_data(&mut agent_data, None);
        assert_eq!(scale, 4.0);
        assert_eq!(&agent_data.positions[(0, 1)], &[2.0, 0.0, 0.0]);
        assert_eq!(agent_data.radii[(0, 0)], 1.0);
    }

    #[test]
    fn centers_then_scales() {
        let mut agent_data = two_agents();
        let scale = center_and_scale_agent_data(&mut agent_data, Some(2.0));
        assert_eq!(scale, 2.0);
        // extent was x: -1..102, y: -1..12, z: -12..1 -> center (50.5, 5.5, -5.5)
        assert_eq!(&agent_data.positions[(0, 0)], &[-101.0, -11.0, 11.0]);
        assert_eq!(&agent_data.positions[(0, 1)], &[99.0, 9.0, -9.0]);
        assert_eq!(agent_data.radii[(0, 1)], 4.0);
    }

    #[test]
    fn translates_per_type() {
        let mut agent_data = two_agents();
        let mut per_type = IndexMap::new();
        per_type.insert("B".to_string(), [1.0, 1.0, 1.0]);
        translate_agent_positions(&mut agent_data, [10.0, 0.0, 0.0], &per_type);
        assert_eq!(&agent_data.positions[(0, 0)], &[10.0, 0.0, 0.0]);
        assert_eq!(&agent_data.positions[(0, 1)], &[101.0, 11.0, -9.0]);
    }

    #[test]
    fn fibers_are_centered_on_their_points() {
        let mut agent_data = two_agents();
        agent_data.n_subpoints[(0, 0)] = 6;
        agent_data.subpoints[(0, 0)].copy_from_slice(&[0.0, 0.0, 0.0, 10.0, 20.0, 30.0]);
        center_fiber_positions(&mut agent_data);
        assert_eq!(&agent_data.positions[(0, 0)], &[5.0, 10.0, 15.0]);
        assert_eq!(
            &agent_data.subpoints[(0, 0)],
            &[-5.0, -10.0, -15.0, 5.0, 10.0, 15.0]
        );
        // the agent without subpoints is untouched
        assert_eq!(&agent_data.positions[(0, 1)], &[100.0, 10.0, -10.0]);
    }
}
