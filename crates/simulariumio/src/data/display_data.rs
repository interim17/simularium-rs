//! Python: `data_objects/display_data.py` and `constants.DISPLAY_TYPE`

use crate::constants::VALUES_PER_3D_POINT;
use crate::error::{Result, SimulariumError};
use crate::util::{json_str_or, json_to_f64};
use indexmap::IndexMap;
use serde_json::Value;
use std::fmt;

/// The kind of geometry the viewer draws for an agent type.
///
/// The text form of each variant (see [`DisplayType::as_str`]) is written into
/// files; changing it requires a format version bump.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisplayType {
    /// No display type; written as JSON `null`.
    None,
    Sphere,
    /// A molecule structure file (`.pdb`), given by URL.
    Pdb,
    /// A mesh file (`.obj`), given by URL.
    Obj,
    /// A line through the agent's subpoints (3 values per point: x, y, z).
    Fiber,
    /// Several spheres moving as one agent (4 values per sphere: x, y, z, radius).
    SphereGroup,
}

impl DisplayType {
    /// The name used in `.simularium` files, or `None` for [`DisplayType::None`].
    ///
    /// `&'static str` is a string that lives for the whole program (a literal).
    pub fn as_str(self) -> Option<&'static str> {
        match self {
            DisplayType::None => None,
            DisplayType::Sphere => Some("SPHERE"),
            DisplayType::Pdb => Some("PDB"),
            DisplayType::Obj => Some("OBJ"),
            DisplayType::Fiber => Some("FIBER"),
            DisplayType::SphereGroup => Some("SPHERE_GROUP"),
        }
    }

    /// Parses the file/UI name (`"SPHERE"`, `"FIBER"`, ...) of a display type.
    /// `agent_name` is only used to make the error message helpful.
    pub fn from_name(name: &str, agent_name: &str) -> Result<Self> {
        match name {
            "NONE" => Ok(DisplayType::None),
            "SPHERE" => Ok(DisplayType::Sphere),
            "PDB" => Ok(DisplayType::Pdb),
            "OBJ" => Ok(DisplayType::Obj),
            "FIBER" => Ok(DisplayType::Fiber),
            "SPHERE_GROUP" => Ok(DisplayType::SphereGroup),
            other => Err(SimulariumError::data(format!(
                "In {agent_name}'s DisplayData, {other} is not a display type, \
                 try \"SPHERE\" or see DISPLAY_TYPE documentation for other options."
            ))),
        }
    }

    /// How many values one item occupies in an agent's subpoints
    /// (Python: `SUBPOINT_VALUES_PER_ITEM`).
    pub fn subpoint_values_per_item(self) -> usize {
        match self {
            // fibers store an xyz position for each control point
            DisplayType::Fiber => VALUES_PER_3D_POINT,
            // sphere groups store an xyz position and a radius for each sphere
            DisplayType::SphereGroup => VALUES_PER_3D_POINT + 1,
            // other types don't use subpoints
            _ => 1,
        }
    }
}

impl fmt::Display for DisplayType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str().unwrap_or("None"))
    }
}

/// How to display one type of agent.
///
/// Build one with [`DisplayData::new`] and the chainable `with_*` methods:
///
/// ```
/// use simulariumio::{DisplayData, DisplayType};
/// let display = DisplayData::new("Actin", DisplayType::Fiber)
///     .with_radius(2.0)
///     .with_color("#ff0000")
///     .unwrap(); // with_color fails on a malformed color
/// assert_eq!(display.color, "#ff0000");
/// ```
///
/// (Python has optional keyword arguments; Rust has neither optional nor named
/// arguments, so "constructor with the required fields + one small method per
/// optional field" is the usual replacement. Each method takes `self` by
/// value and returns it, which is what makes the calls chainable.)
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayData {
    /// Display name for this type of agent.
    pub name: String,
    /// The type of geometry to display.
    pub display_type: DisplayType,
    /// Radius for rendering this agent: the line thickness for fibers, the
    /// scale for everything else. `None` means "not specified, use the radius
    /// from the simulation data" (`Option<f64>` is `number | undefined`).
    pub radius: Option<f64>,
    /// Local path or web URL of the geometry file, for `Pdb` and `Obj`.
    /// Empty means none.
    pub url: String,
    /// Hex color such as `"#FFFFFF"` or `"#FFF"`. Empty means "use the
    /// viewer's default colors".
    pub color: String,
}

impl DisplayData {
    /// Display data with just a name and geometry type.
    pub fn new(name: impl Into<String>, display_type: DisplayType) -> Self {
        Self {
            name: name.into(),
            display_type,
            radius: None,
            url: String::new(),
            color: String::new(),
        }
    }

    /// Sets the radius.
    pub fn with_radius(mut self, radius: f64) -> Self {
        self.radius = Some(radius);
        self
    }

    /// Sets the geometry file URL.
    pub fn with_url(mut self, url: impl Into<String>) -> Self {
        self.url = url.into();
        self
    }

    /// Sets the color. Fails unless it looks like `#xxx` or `#xxxxxx`.
    pub fn with_color(mut self, color: impl Into<String>) -> Result<Self> {
        let color = color.into();
        check_color(&color)?;
        self.color = color;
        Ok(self)
    }

    /// Creates `DisplayData` from a JSON dict with the keys `name`, `radius`,
    /// `displayType`, `url` and `color`, all optional
    /// (Python: `DisplayData.from_dict`).
    pub fn from_dict(display_info: &Value) -> Result<Self> {
        let name = json_str_or(display_info, "name", "[No name]")?;
        let radius = match display_info.get("radius") {
            Some(value) => json_to_f64(value, "radius")?,
            None => 1.0,
        };
        let display_type = match display_info.get("displayType") {
            None => DisplayType::Sphere,
            Some(Value::String(type_name)) => DisplayType::from_name(type_name, &name)?,
            Some(Value::Null) => DisplayType::None,
            Some(other) => {
                return Err(SimulariumError::data(format!(
                    "In {name}'s DisplayData, {other} is not a display type"
                )));
            }
        };
        let color = json_str_or(display_info, "color", "")?;
        check_color(&color)?;
        Ok(Self {
            name,
            display_type,
            radius: Some(radius),
            url: json_str_or(display_info, "url", "")?,
            color,
        })
    }
}

impl fmt::Display for DisplayData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: display_type={}, url={}, color={} ",
            self.name, self.display_type, self.url, self.color
        )
    }
}

fn check_color(color: &str) -> Result<()> {
    // Python checks `len(color)`, which counts characters; `str::len` counts
    // bytes, so count `chars()` to treat non-ASCII input the same way.
    let n_chars = color.chars().count();
    if !color.is_empty() && ((n_chars != 4 && n_chars != 7) || !color.starts_with('#')) {
        return Err(SimulariumError::data(format!(
            "{color} should be provided as '#xxxxxx' or '#xxx'"
        )));
    }
    Ok(())
}

/// Creates a map from agent name to `DisplayData` out of the JSON produced by
/// the web form: `{ "0": { "<agent name>": { ...display info... } }, ... }`
/// (Python: `utils.unpack_display_data`).
///
/// `IndexMap` is a hash map that remembers insertion order, like a JS object or
/// a Python dict. (Rust's built-in `HashMap` iterates in random order and
/// `BTreeMap` in sorted order.)
pub fn unpack_display_data(data_dict: &Value) -> Result<IndexMap<String, DisplayData>> {
    let outer = data_dict
        .as_object()
        .ok_or_else(|| SimulariumError::data("displayData should be an object"))?;
    let mut display_data = IndexMap::new();
    for agent_info in outer.values() {
        let agents = agent_info
            .as_object()
            .ok_or_else(|| SimulariumError::data("displayData entries should be objects"))?;
        for (agent_name, agent_data) in agents {
            display_data.insert(agent_name.clone(), DisplayData::from_dict(agent_data)?);
        }
    }
    Ok(display_data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn color_must_be_hex() {
        let base = DisplayData::new("A", DisplayType::Sphere);
        assert!(base.clone().with_color("#fff").is_ok());
        assert!(base.clone().with_color("#ffffff").is_ok());
        assert!(base.clone().with_color("").is_ok());
        assert!(base.clone().with_color("ffffff").is_err());
        assert!(base.clone().with_color("#ffff").is_err());
    }

    #[test]
    fn subpoint_item_sizes() {
        assert_eq!(DisplayType::Fiber.subpoint_values_per_item(), 3);
        assert_eq!(DisplayType::SphereGroup.subpoint_values_per_item(), 4);
        assert_eq!(DisplayType::Sphere.subpoint_values_per_item(), 1);
    }

    // Python: test_from_dict.py::test_display_data_from_dict
    #[test]
    fn display_data_from_dict() {
        // the radius arrives as text from the web form
        let full = json!({"name": "name0", "radius": "1.2", "url": "test.obj", "color": "#0080ff"});
        let expected = DisplayData::new("name0", DisplayType::Sphere)
            .with_radius(1.2)
            .with_url("test.obj")
            .with_color("#0080ff")
            .unwrap();
        assert_eq!(DisplayData::from_dict(&full).unwrap(), expected);

        let partial = json!({"name": "name0", "displayType": "SPHERE"});
        assert_eq!(
            DisplayData::from_dict(&partial).unwrap(),
            DisplayData::new("name0", DisplayType::Sphere).with_radius(1.0)
        );

        // not in the Python test: other display types, defaults, bad input
        let obj = json!({"displayType": "OBJ"});
        assert_eq!(
            DisplayData::from_dict(&obj).unwrap(),
            DisplayData::new("[No name]", DisplayType::Obj).with_radius(1.0)
        );
        assert!(DisplayData::from_dict(&json!({"displayType": "CUBE"})).is_err());
        assert!(DisplayData::from_dict(&json!({"color": "blue"})).is_err());
    }

    // Python: test_from_dict.py::test_unpack_display_data
    #[test]
    fn unpacks_display_data() {
        let dict = json!({
            "0": {"key0": {"name": "name0", "radius": "1.2", "url": "test.obj"}},
            "1": {"key1": {"name": "name1"}},
        });
        let result = unpack_display_data(&dict).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(
            result["key0"],
            DisplayData::new("name0", DisplayType::Sphere)
                .with_radius(1.2)
                .with_url("test.obj")
        );
        assert_eq!(
            result["key1"],
            DisplayData::new("name1", DisplayType::Sphere).with_radius(1.0)
        );
        // insertion order is kept
        assert_eq!(result.keys().collect::<Vec<_>>(), ["key0", "key1"]);
        assert!(unpack_display_data(&json!({})).unwrap().is_empty());
    }
}
