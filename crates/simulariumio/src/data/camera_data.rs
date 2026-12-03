//! Python: `data_objects/camera_data.py`

use crate::constants::default_camera;
use crate::error::Result;
use crate::util::{all_close, is_close, json_to_f64, unpack_position_vector};
use serde_json::Value;

/// Parameters that define a camera view of the 3D scene: the viewer starts
/// with them, and returns to them when the view is reset.
#[derive(Debug, Clone)]
pub struct CameraData {
    /// 3D position of the camera itself. Default: `[0, 0, 120]`.
    pub position: [f64; 3],
    /// The position the camera looks at. Default: the origin.
    pub look_at_position: [f64; 3],
    /// The vector that defines which direction is "up" in the camera's view.
    /// Default: `[0, 1, 0]`.
    pub up_vector: [f64; 3],
    /// The angle defining how much of the 3D world is seen from bottom to top
    /// of the camera view. Default: 75.
    pub fov_degrees: f64,
}

/// `Default` is the trait behind `CameraData::default()`; it replaces the
/// Python constructor's default arguments. To override one field use struct
/// update syntax, the Rust spelling of `{ ...defaults, fovDegrees: 60 }`:
///
/// ```
/// use simulariumio::CameraData;
/// let camera = CameraData { fov_degrees: 60.0, ..CameraData::default() };
/// assert_eq!(camera.position, [0.0, 0.0, 120.0]);
/// ```
impl Default for CameraData {
    fn default() -> Self {
        Self {
            position: default_camera::CAMERA_POSITION,
            look_at_position: default_camera::LOOK_AT_POSITION,
            up_vector: default_camera::UP_VECTOR,
            fov_degrees: default_camera::FOV_DEGREES,
        }
    }
}

impl CameraData {
    /// Creates `CameraData` from a JSON dict with the optional keys
    /// `cameraPosition`, `lookAtPosition`, `upVector` (each `{x, y, z}`) and
    /// `fovDegrees` (Python: `CameraData.from_dict`). This is the shape the
    /// web form produces, not the one stored in `.simularium` files.
    pub fn from_dict(camera_info: &Value) -> Result<Self> {
        Ok(Self {
            position: unpack_position_vector(
                camera_info.get("cameraPosition"),
                default_camera::CAMERA_POSITION,
            )?,
            look_at_position: unpack_position_vector(
                camera_info.get("lookAtPosition"),
                default_camera::LOOK_AT_POSITION,
            )?,
            up_vector: unpack_position_vector(
                camera_info.get("upVector"),
                default_camera::UP_VECTOR,
            )?,
            fov_degrees: match camera_info.get("fovDegrees") {
                Some(value) => json_to_f64(value, "fovDegrees")?,
                None => default_camera::FOV_DEGREES,
            },
        })
    }
}

/// `PartialEq` is the trait behind `==`. Most types `#[derive]` it (field by
/// field, exact); this one is written by hand because, like the Python
/// `__eq__`, floats are compared with a small tolerance.
impl PartialEq for CameraData {
    fn eq(&self, other: &Self) -> bool {
        all_close(&self.position, &other.position)
            && all_close(&self.look_at_position, &other.look_at_position)
            && all_close(&self.up_vector, &other.up_vector)
            && is_close(self.fov_degrees, other.fov_degrees)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Python: test_from_dict.py::test_camera_from_dict
    #[test]
    fn camera_from_dict() {
        let full = json!({
            "cameraPosition": {"x": "1.0", "y": "25.0"},
            "lookAtPosition": {"y": "111.9"},
            "upVector": {"y": "9.0"},
            "fovDegrees": "25.0",
        });
        let expected = CameraData {
            position: [1.0, 25.0, 120.0],
            look_at_position: [0.0, 111.9, 0.0],
            up_vector: [0.0, 9.0, 0.0],
            fov_degrees: 25.0,
        };
        assert_eq!(CameraData::from_dict(&full).unwrap(), expected);

        let partial = json!({"cameraPosition": {"z": 25.0}});
        let expected = CameraData {
            position: [0.0, 0.0, 25.0],
            ..CameraData::default()
        };
        assert_eq!(CameraData::from_dict(&partial).unwrap(), expected);

        assert_eq!(
            CameraData::from_dict(&json!({})).unwrap(),
            CameraData::default()
        );
    }
}
