//! Python: `filters/multiply_space_filter.py`

use super::Filter;
use crate::data::TrajectoryData;
use crate::error::Result;

/// Scales all spatial data (box size, positions, radii, subpoints) by a
/// multiplier, and adjusts the spatial units to compensate.
#[derive(Debug, Clone, Copy)]
pub struct MultiplySpaceFilter {
    /// The number to multiply spatial values by.
    pub multiplier: f64,
}

impl MultiplySpaceFilter {
    pub fn new(multiplier: f64) -> Self {
        Self { multiplier }
    }
}

impl Filter for MultiplySpaceFilter {
    fn apply(&self, mut data: TrajectoryData) -> Result<TrajectoryData> {
        // `Option::map` applies the closure only if there is a box size
        data.meta_data.box_size = data
            .meta_data
            .box_size
            .map(|size| size.map(|v| self.multiplier * v));
        let agent_data = &mut data.agent_data;
        for table in [
            agent_data.positions.as_mut_slice(),
            agent_data.radii.as_mut_slice(),
            agent_data.subpoints.as_mut_slice(),
        ] {
            for value in table {
                *value *= self.multiplier;
            }
        }
        data.spatial_units.multiply(1.0 / self.multiplier);
        Ok(data)
    }
}
