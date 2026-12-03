//! Python: `filters/transform_spatial_axes_filter.py`

use super::{Filter, subpoint_values_per_item};
use crate::constants::VALUES_PER_3D_POINT;
use crate::data::TrajectoryData;
use crate::error::{Result, SimulariumError};

/// Remaps the spatial axes to rotate and/or reflect the scene.
#[derive(Debug, Clone)]
pub struct TransformSpatialAxesFilter {
    /// Lower-cased axis names, one per output axis.
    axes_mapping: Vec<String>,
}

impl TransformSpatialAxesFilter {
    /// `axes_mapping` lists, for the new X, Y and Z, which old axis to take
    /// and with which sign: `["+X", "-Z", "+Y"]` maps `[x, y, z]` to
    /// `[x, -z, y]`. It must have exactly 3 entries.
    pub fn new(axes_mapping: &[&str]) -> Result<Self> {
        if axes_mapping.len() != VALUES_PER_3D_POINT {
            return Err(SimulariumError::data(format!(
                "axes_mapping must have length {VALUES_PER_3D_POINT}"
            )));
        }
        Ok(Self {
            axes_mapping: axes_mapping
                .iter()
                .map(|axis| axis.to_lowercase())
                .collect(),
        })
    }

    /// Transforms one XYZ coordinate. `set_direction = false` ignores the
    /// signs (used for the box size, which has no direction).
    fn transform_coordinate(&self, position: [f64; 3], set_direction: bool) -> [f64; 3] {
        let mut result = [0.0; 3];
        for (d, axis) in self.axes_mapping.iter().enumerate() {
            for (source, letter) in ['x', 'y', 'z'].into_iter().enumerate() {
                if axis.contains(letter) {
                    result[d] = position[source];
                }
            }
            if set_direction && axis.contains('-') {
                result[d] *= -1.0;
            }
        }
        result
    }
}

impl Filter for TransformSpatialAxesFilter {
    fn apply(&self, mut data: TrajectoryData) -> Result<TrajectoryData> {
        data.meta_data.box_size = data
            .meta_data
            .box_size
            .map(|size| self.transform_coordinate(size, false));
        let agent_data = &mut data.agent_data;
        agent_data.validate()?;
        for t in 0..agent_data.total_timesteps() {
            for a in 0..agent_data.n_agents[t] {
                let position = &mut agent_data.positions[(t, a)];
                let transformed =
                    self.transform_coordinate([position[0], position[1], position[2]], true);
                position.copy_from_slice(&transformed);

                let Some(values_per_item) = subpoint_values_per_item(agent_data, t, a)? else {
                    continue;
                };
                if values_per_item < VALUES_PER_3D_POINT {
                    continue; // items that are not points
                }
                let n_subpoints = agent_data.n_subpoints[(t, a)];
                // `chunks_exact_mut` hands out the items one at a time as
                // writable slices; the first three values of each are x, y, z.
                for item in
                    agent_data.subpoints[(t, a)][..n_subpoints].chunks_exact_mut(values_per_item)
                {
                    let transformed = self.transform_coordinate([item[0], item[1], item[2]], true);
                    item[..VALUES_PER_3D_POINT].copy_from_slice(&transformed);
                }
            }
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transforms_coordinates() {
        let filter = TransformSpatialAxesFilter::new(&["+X", "-Z", "+Y"]).unwrap();
        assert_eq!(
            filter.transform_coordinate([1.0, 2.0, 3.0], true),
            [1.0, -3.0, 2.0]
        );
        assert_eq!(
            filter.transform_coordinate([1.0, 2.0, 3.0], false),
            [1.0, 3.0, 2.0]
        );
        let filter = TransformSpatialAxesFilter::new(&["-Z", "-Y", "+X"]).unwrap();
        assert_eq!(
            filter.transform_coordinate([1.0, 2.0, 3.0], true),
            [-3.0, -2.0, 1.0]
        );
    }

    #[test]
    fn mapping_needs_three_axes() {
        assert!(matches!(
            TransformSpatialAxesFilter::new(&["+X", "+Y"]),
            Err(SimulariumError::Data(_))
        ));
    }
}
