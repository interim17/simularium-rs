//! Centering fibers on their points, with sums rounded exactly like numpy's.
//!
//! [`crate::spatial::center_fiber_positions`] does the same job, but adds
//! the coordinates up one after the other. numpy's `mean` does that only
//! for fewer than 8 numbers; for more it keeps 8 running sums and combines
//! them at the end ("pairwise summation", which is faster and loses less
//! precision). The two orders round differently in the last digit, so for
//! fibers of 8 or more points the shared function's output is not
//! byte-identical to Python's. This module is the same function with
//! numpy's summation order.
//!
//! It lives here only so that this engine does not change a file shared
//! with the other engines; the summation belongs in `spatial.rs`.

use crate::constants::VALUES_PER_3D_POINT;
use crate::data::AgentData;

/// The sum of `values`, added up in the order numpy's `sum` / `mean` use
/// for one-dimensional data (`pairwise_sum` in numpy's `loops_utils.h.src`).
pub(crate) fn numpy_sum(values: &[f64]) -> f64 {
    let n = values.len();
    if n < 8 {
        // few numbers: one after the other
        return values.iter().sum();
    }
    if n <= 128 {
        // Eight running sums, fed round-robin with the numbers that fill
        // whole groups of eight ...
        let (groups, rest) = values.as_chunks::<8>();
        let mut sums = groups[0];
        for group in &groups[1..] {
            for (sum, value) in sums.iter_mut().zip(group) {
                *sum += value;
            }
        }
        // ... combined in pairs, then the leftover numbers one by one.
        let mut total = ((sums[0] + sums[1]) + (sums[2] + sums[3]))
            + ((sums[4] + sums[5]) + (sums[6] + sums[7]));
        for value in rest {
            total += value;
        }
        return total;
    }
    // Many numbers: split in two halves (the first a multiple of 8 long)
    // and add up each the same way. This function calling itself is fine:
    // each call works on half as many numbers.
    let half = n / 2;
    let (first, second) = values.split_at(half - half % 8);
    numpy_sum(first) + numpy_sum(second)
}

/// For each agent with fiber subpoints, moves the agent position by the
/// mean of its subpoints and shifts the subpoints back by the same amount
/// (Python: `TrajectoryConverter.center_fiber_positions`).
pub(crate) fn center_fiber_positions(agent_data: &mut AgentData) {
    let rows = agent_data
        .n_subpoints
        .rows()
        .min(agent_data.positions.rows());
    let cols = agent_data
        .n_subpoints
        .cols()
        .min(agent_data.positions.cols());
    for t in 0..rows.min(agent_data.subpoints.rows()) {
        for a in 0..cols.min(agent_data.subpoints.cols()) {
            let n_subpoints = agent_data.n_subpoints[(t, a)].min(agent_data.subpoints.depth());
            if n_subpoints == 0 {
                continue;
            }
            let subpoints = &mut agent_data.subpoints[(t, a)][..n_subpoints];
            // `iter_mut().enumerate()` gives each coordinate of the position
            // (writable) together with its axis number 0, 1 or 2.
            for (axis, coordinate) in agent_data.positions[(t, a)].iter_mut().enumerate() {
                // every third value starting at `axis`: all x's, y's or z's
                let coordinates: Vec<f64> = subpoints
                    .iter()
                    .skip(axis)
                    .step_by(VALUES_PER_3D_POINT)
                    .copied()
                    .collect();
                if coordinates.is_empty() {
                    continue;
                }
                let center = numpy_sum(&coordinates) / coordinates.len() as f64;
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

    #[test]
    fn sums_in_numpy_order() {
        assert_eq!(numpy_sum(&[]), 0.0);
        assert_eq!(numpy_sum(&[1.5, 2.5]), 4.0);
        // float(np.sum(np.array([1.0 / i for i in range(1, n + 1)]))).
        // For all but the first, adding one after the other gives a
        // different last digit.
        for (n, numpy_result) in [
            (7, 2.5928571428571425),
            (25, 3.815958177753507),
            (50, 4.499205338329424),
            (128, 5.433147092589173),
            (129, 5.440899030573669),
            (300, 6.282663880299504),
            (1000, 7.485470860550345),
        ] {
            let terms: Vec<f64> = (1..=n).map(|i| 1.0 / f64::from(i)).collect();
            assert_eq!(numpy_sum(&terms), numpy_result, "n = {n}");
            if n > 7 {
                assert_ne!(terms.iter().sum::<f64>(), numpy_result, "n = {n}");
            }
        }
    }

    #[test]
    fn centers_a_fiber_on_its_points() {
        use crate::data::DimensionData;
        let mut agent_data = AgentData::from_dimensions(DimensionData {
            total_steps: 1,
            max_agents: 2,
            max_subpoints: 6,
        });
        agent_data.n_agents[0] = 2;
        agent_data.n_subpoints[(0, 1)] = 6;
        agent_data.subpoints[(0, 1)].copy_from_slice(&[1.0, 2.0, 3.0, 3.0, 6.0, 9.0]);
        agent_data.positions[(0, 1)].copy_from_slice(&[10.0, 10.0, 10.0]);
        center_fiber_positions(&mut agent_data);
        assert_eq!(agent_data.positions[(0, 1)], [12.0, 14.0, 16.0]);
        assert_eq!(
            agent_data.subpoints[(0, 1)],
            [-1.0, -2.0, -3.0, 1.0, 2.0, 3.0]
        );
        // the agent without subpoints is left alone
        assert_eq!(agent_data.positions[(0, 0)], [0.0, 0.0, 0.0]);
    }
}
