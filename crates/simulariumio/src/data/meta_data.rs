//! Python: `data_objects/meta_data.py`

use super::{CameraData, ModelMetaData};
use crate::constants::DEFAULT_BOX_SIZE;
use crate::error::Result;
use crate::util::{is_close, json_str_or, json_to_f64, unpack_position_vector};
use serde_json::Value;

/// Metadata for a simulation trajectory.
#[derive(Debug, Clone, Default)]
pub struct MetaData {
    /// XYZ dimensions of the simulation bounding volume. `None` means "not
    /// specified": a converter then uses the size found in the engine's data,
    /// or `[100, 100, 100]`.
    pub box_size: Option<[f64; 3]>,
    /// The camera's initial settings, which it also returns to when reset.
    pub camera_defaults: CameraData,
    /// A multiplier for the scene, for when the visualization is too large or
    /// too small. `None` means "calculate one from the position data".
    pub scale_factor: Option<f64>,
    /// A title for this run of the model.
    pub trajectory_title: String,
    /// Metadata for the model that produced this trajectory.
    pub model_meta_data: ModelMetaData,
}

impl MetaData {
    /// Metadata with the given box size and defaults for everything else.
    pub fn with_box_size(box_size: [f64; 3]) -> Self {
        Self {
            box_size: Some(box_size),
            ..Self::default()
        }
    }

    /// Creates `MetaData` from the JSON dict the web form produces: optional
    /// keys `size`, `trajectoryTitle`, `modelInfo`, `scaleFactor` plus the
    /// camera keys of [`CameraData::from_dict`] (Python: `MetaData.from_dict`).
    ///
    /// `None`, JSON `null` or an empty object all give `MetaData::default()`.
    pub fn from_dict(meta_info: Option<&Value>) -> Result<Self> {
        // A `match` with a guard (`if ...`): keep the dict only when it has content.
        let info = match meta_info {
            Some(info) if info.as_object().is_some_and(|map| !map.is_empty()) => info,
            _ => return Ok(Self::default()),
        };
        Ok(Self {
            box_size: Some(unpack_position_vector(info.get("size"), DEFAULT_BOX_SIZE)?),
            camera_defaults: CameraData::from_dict(info)?,
            scale_factor: Some(match info.get("scaleFactor") {
                Some(value) => json_to_f64(value, "scaleFactor")?,
                None => 1.0,
            }),
            trajectory_title: json_str_or(info, "trajectoryTitle", "")?,
            model_meta_data: match info.get("modelInfo") {
                Some(model_info) if !model_info.is_null() => ModelMetaData::from_dict(model_info)?,
                _ => ModelMetaData::default(),
            },
        })
    }

    /// Settles the final box size once the scale factor is known
    /// (Python: `MetaData._set_box_size`). Engine converters call this at the
    /// end of reading:
    ///
    /// - the user gave a box size: scale it;
    /// - otherwise, the engine's data had one (`from_engine`): scale that;
    /// - otherwise: the default box, unscaled.
    pub fn set_box_size(&mut self, from_engine: Option<[f64; 3]>, scale_factor: f64) {
        // `.or(...)` picks the first `Some` of the two options.
        self.box_size = match self.box_size.or(from_engine) {
            // `size.map(...)` on an array applies the closure to each element.
            Some(size) => Some(size.map(|value| value * scale_factor)),
            None => Some(DEFAULT_BOX_SIZE),
        };
    }
}

impl PartialEq for MetaData {
    fn eq(&self, other: &Self) -> bool {
        // Matching on a tuple of both options handles all four combinations.
        let scale_factors_match = match (self.scale_factor, other.scale_factor) {
            (None, None) => true,
            (Some(a), Some(b)) => is_close(a, b),
            _ => false,
        };
        self.box_size == other.box_size
            && self.camera_defaults == other.camera_defaults
            && scale_factors_match
            && self.trajectory_title == other.trajectory_title
            && self.model_meta_data == other.model_meta_data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Python: test_from_dict.py::test_metadata_from_dict
    #[test]
    fn metadata_from_dict() {
        let full = json!({
            "size": {"x": 10.0, "y": 11.0, "z": 12.0},
            "trajectoryTitle": "title",
            "scaleFactor": 2.0,
            "cameraPosition": {"x": "1.0", "y": "25.0"},
            "lookAtPosition": {"y": "111.9"},
            "upVector": {"y": "9.0"},
            "fovDegrees": "25.0",
        });
        let expected = MetaData {
            box_size: Some([10.0, 11.0, 12.0]),
            camera_defaults: CameraData {
                position: [1.0, 25.0, 120.0],
                look_at_position: [0.0, 111.9, 0.0],
                up_vector: [0.0, 9.0, 0.0],
                fov_degrees: 25.0,
            },
            scale_factor: Some(2.0),
            trajectory_title: "title".into(),
            model_meta_data: ModelMetaData::default(),
        };
        assert_eq!(MetaData::from_dict(Some(&full)).unwrap(), expected);
        assert_eq!(
            MetaData::from_dict(Some(&json!({}))).unwrap(),
            MetaData::default()
        );
        assert_eq!(MetaData::from_dict(None).unwrap(), MetaData::default());
    }

    #[test]
    fn box_size_resolution() {
        let mut given = MetaData::with_box_size([1.0, 2.0, 3.0]);
        given.set_box_size(Some([9.0, 9.0, 9.0]), 2.0);
        assert_eq!(given.box_size, Some([2.0, 4.0, 6.0]));

        let mut from_engine = MetaData::default();
        from_engine.set_box_size(Some([9.0, 9.0, 9.0]), 2.0);
        assert_eq!(from_engine.box_size, Some([18.0, 18.0, 18.0]));

        let mut fallback = MetaData::default();
        fallback.set_box_size(None, 2.0);
        assert_eq!(fallback.box_size, Some(DEFAULT_BOX_SIZE));
    }
}
