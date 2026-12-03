//! Python: `cellpack/cellpack_converter.py`

use super::recipe_loader::{
    Ingredient, get_all_ingredients, input_error, load_recipe, member, parse_json,
};
use super::{CellpackData, HandType};
use crate::constants::{VALUES_PER_3D_POINT, viz_type};
use crate::converter::{
    Converter, EngineInfo, EngineInput, InputFileSpec, OptionSpec, ProgressReporter,
    get_display_data_for_agent,
};
use crate::data::{AgentData, CameraData, DimensionData, DisplayData, DisplayType, TrajectoryData};
use crate::error::{Result, SimulariumError};
use crate::mcell::rotation::{
    EulerSequence, Mat3, Vec3, euler_from_quat, quat_from_matrix, quat_normalized,
};
use crate::spatial::center_fiber_positions;
use crate::spatial::scale_agent_data;
use indexmap::IndexMap;
use serde_json::Value;

/// Reads cellPACK packing results: the recipe JSON and the results JSON.
/// See the [module documentation](super) for the supported recipes and the
/// differences from Python.
pub struct CellpackConverter;

/// Keys of the files in [`EngineInput::files`].
const RESULTS_KEY: &str = "results_file";
const RECIPE_KEY: &str = "recipe_file";
/// Key (or key prefix, see [`CellpackConverter::input_from_generic`]) of the
/// included ingredient files.
const INCLUDE_FILES_KEY: &str = "include_files";
/// Keys of the options in [`EngineInput::options`].
const GEOMETRY_TYPE_KEY: &str = "geometry_type";
const HANDEDNESS_KEY: &str = "handedness";
const GEOMETRY_URL_KEY: &str = "geometry_url";

/// Where cellPACK's own geometry files are.
const DEFAULT_CELLPACK_URL: &str =
    "https://raw.githubusercontent.com/mesoscope/cellPACK_data/master/cellPACK_database_1.1.0/";

/// The radius of an ingredient whose results give none. cellPACK lengths
/// are scaled by 0.1 by default, so this shows as a radius of 1.
const DEFAULT_RADIUS: f64 = 10.0;

impl Converter for CellpackConverter {
    type Input = CellpackData;

    const INFO: EngineInfo = EngineInfo {
        id: "cellpack",
        name: "cellPACK",
        description: "Packs molecular ingredients into 3D models of cells and organelles. \
                      Reads a packing's results JSON and the recipe JSON that produced it \
                      (recipes in the original cellPACK 1.x format).",
        url: "https://cellpack.org",
        input_files: &[
            InputFileSpec {
                key: RESULTS_KEY,
                description: "cellPACK results file: where each ingredient was placed",
                extensions: &["json"],
                required: true,
                multiple: false,
            },
            InputFileSpec {
                key: RECIPE_KEY,
                description: "cellPACK recipe file that was used to produce the results",
                extensions: &["json"],
                required: true,
                multiple: false,
            },
            InputFileSpec {
                key: INCLUDE_FILES_KEY,
                description: "MULTIPLE FILES, only needed if the recipe refers to ingredients \
                              kept in separate files (`\"include\": \"<file name>\"`): those \
                              files. Every file other than the results and the recipe is \
                              taken as one of these; each needs its file name (as its \
                              `file_path`, or as its key in the files map)",
                extensions: &["json"],
                required: false,
                multiple: true,
            },
        ],
        options: &[
            OptionSpec {
                key: GEOMETRY_TYPE_KEY,
                description: "Text, one of \"PDB\", \"OBJ\", \"SPHERE\", \"FIBER\". How to \
                              display ingredients: PDB = each one's PDB structure, OBJ = each \
                              one's mesh file, otherwise spheres (and fibers for ingredients \
                              that grow)",
                default: "\"PDB\"",
            },
            OptionSpec {
                key: HANDEDNESS_KEY,
                description: "Text, \"RIGHT\" or \"LEFT\". The handedness of the data's \
                              coordinate system, for ingredients whose recipe does not say",
                default: "\"RIGHT\"",
            },
            OptionSpec {
                key: GEOMETRY_URL_KEY,
                description: "Text or null. With geometry_type \"OBJ\": the base URL of the \
                              mesh files; an ingredient's URL is this plus its mesh file \
                              name plus `.obj`. null = cellPACK's geometry folder on GitHub",
                default: "null",
            },
        ],
    };

    /// The generic input has one slot per file key, but a recipe may need
    /// any number of included ingredient files. So: the entries
    /// `results_file` and `recipe_file` are those two files, and **every
    /// other entry** is an included file. Its name is its `file_path` if it
    /// has one, otherwise its key in the map (minus an optional
    /// `include_files/` prefix), e.g. key `snake.json` or
    /// `include_files/snake.json`.
    fn input_from_generic(mut generic: EngineInput) -> Result<CellpackData> {
        let geometry_type = match text_option(&generic, GEOMETRY_TYPE_KEY)? {
            Some(name) => DisplayType::from_name(&name.to_uppercase(), "the cellPACK ingredients")?,
            None => DisplayType::Pdb,
        };
        let handedness = match text_option(&generic, HANDEDNESS_KEY)? {
            Some(name) => HandType::from_name(name)?,
            None => HandType::Right,
        };
        let geometry_url = text_option(&generic, GEOMETRY_URL_KEY)?.map(str::to_string);
        let mut input = CellpackData::new(
            generic.take_file(RESULTS_KEY)?,
            generic.take_file(RECIPE_KEY)?,
        );
        // `std::mem::take` moves the map out (leaving an empty one), so the
        // file contents are moved into the list, not copied.
        input.include_files = std::mem::take(&mut generic.files)
            .into_iter()
            .map(|(key, mut file)| {
                if file.file_path.is_empty() {
                    let prefix = format!("{INCLUDE_FILES_KEY}/");
                    file.file_path = key.strip_prefix(&prefix).unwrap_or(&key).to_string();
                }
                file
            })
            .collect();
        input.meta_data = generic.meta_data;
        input.display_data = generic.display_data;
        input.plots = generic.plots;
        input.geometry_type = geometry_type;
        input.handedness = handedness;
        input.geometry_url = geometry_url;
        if let Some(units) = generic.time_units {
            input.time_units = units;
        }
        if let Some(units) = generic.spatial_units {
            input.spatial_units = units;
        }
        Ok(input)
    }

    fn read(
        mut input: CellpackData,
        progress: &mut ProgressReporter<'_>,
    ) -> Result<TrajectoryData> {
        // Default scale for cellPACK => Simularium. The user is supposed to
        // send in the cellPACK scale factor, if any at all.
        let input_scale_factor = input.meta_data.scale_factor.map(|factor| factor * 0.1);

        let recipe = load_recipe(&input.recipe_file, &input.include_files)?;
        let results = parse_json(&input.results_file, "the results file")?;
        let all_ingredients = get_all_ingredients(&recipe, &results)?;

        let (box_center, box_size) = bounding_box(&recipe)?;
        let mut agent_data = process_ingredients(
            &all_ingredients,
            box_center,
            input.geometry_type,
            input.handedness,
            input.geometry_url.as_deref(),
            &mut input.display_data,
            progress,
        )?;
        agent_data.display_data = input.display_data;
        let scale_factor = scale_agent_data(&mut agent_data, input_scale_factor);
        center_fiber_positions(&mut agent_data);

        input.meta_data.scale_factor = Some(scale_factor);
        input.meta_data.set_box_size(Some(box_size), scale_factor);
        // Set the camera position based on the bounding box. (Upstream
        // quirks: the user's camera settings are dropped, and the depth is
        // the unscaled one.)
        let camera_z_position = if box_size[2] > 10.0 {
            box_size[2]
        } else {
            100.0
        };
        input.meta_data.camera_defaults = CameraData {
            position: [10.0, 0.0, camera_z_position],
            look_at_position: [10.0, 0.0, 0.0],
            ..CameraData::default()
        };
        input.spatial_units.multiply(1.0 / scale_factor);
        Ok(TrajectoryData {
            meta_data: input.meta_data,
            agent_data,
            time_units: input.time_units,
            spatial_units: input.spatial_units,
            plots: input.plots,
        })
    }
}

/// A text option, or `None` if it was not given (or given as null).
fn text_option<'a>(generic: &'a EngineInput, key: &str) -> Result<Option<&'a str>> {
    match generic.options.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(other) => Err(SimulariumError::data(format!(
            "option '{key}' should be text, found {other}"
        ))),
    }
}

/// A JSON number as `f64`; `what` describes it for the error message.
fn number(value: &Value, what: &str) -> Result<f64> {
    value
        .as_f64()
        .ok_or_else(|| input_error(format!("{what} should be a number, found {value}")))
}

/// Element `index` of a JSON array (Python: `IndexError` / `TypeError`).
fn element<'a>(value: &'a Value, index: usize, what: &str) -> Result<&'a Value> {
    value
        .get(index)
        .ok_or_else(|| input_error(format!("{what} should be a list of at least {}", index + 1)))
}

/// The first three numbers of a JSON array as a point.
fn point(value: &Value, what: &str) -> Result<Vec3> {
    let mut result = [0.0; 3];
    for (axis, coordinate) in result.iter_mut().enumerate() {
        *coordinate = number(element(value, axis, what)?, what)?;
    }
    Ok(result)
}

/// The center and the size of the recipe's bounding box
/// (Python: `_get_box_center` and `_get_boxsize`).
fn bounding_box(recipe: &Value) -> Result<(Vec3, Vec3)> {
    let bounding_box = member(
        member(recipe, "options", "the recipe")?,
        "boundingBox",
        "options",
    )?;
    let what = "the recipe's boundingBox corners";
    let low = point(element(bounding_box, 0, what)?, what)?;
    let high = point(element(bounding_box, 1, what)?, what)?;
    let center = [0, 1, 2].map(|axis| (high[axis] - low[axis]) / 2.0 + low[axis]);
    let size = [0, 1, 2].map(|axis| high[axis] - low[axis]);
    Ok((center, size))
}

/// The placements and curves of one ingredient, checked and counted.
struct IngredientResults<'a> {
    /// `results`: one `[position, rotation]` per placed copy.
    placements: &'a [Value],
    /// `nbCurve`: the number of fibers, each in `curve<i>`. 0 if absent.
    n_curves: usize,
}

impl<'a> IngredientResults<'a> {
    fn new(ingredient: &Ingredient<'a>) -> Result<Self> {
        let key = ingredient.key;
        let placements = ingredient
            .results
            .get("results")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                input_error(format!(
                    "ingredient '{key}' in the results file has no list of 'results'"
                ))
            })?;
        let n_curves = match ingredient.results.get("nbCurve") {
            None | Some(Value::Null) => 0,
            Some(value) => value.as_u64().ok_or_else(|| {
                input_error(format!(
                    "'nbCurve' of ingredient '{key}' should be a whole number, found {value}"
                ))
            })? as usize,
        };
        Ok(Self {
            placements,
            n_curves,
        })
    }
}

/// The points of fiber number `index` of an ingredient.
fn curve<'a>(ingredient: &Ingredient<'a>, index: usize) -> Result<&'a [Value]> {
    let name = format!("curve{index}");
    ingredient
        .results
        .get(&name)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| {
            input_error(format!(
                "ingredient '{}' in the results file should have a list '{name}'",
                ingredient.key
            ))
        })
}

/// Fills the agent tables from the ingredients, not yet scaled
/// (Python: `_process_ingredients`, `_parse_dimensions`).
fn process_ingredients(
    all_ingredients: &[Ingredient<'_>],
    box_center: Vec3,
    geometry_type: DisplayType,
    mut handedness: HandType,
    geometry_url: Option<&str>,
    display_data: &mut IndexMap<String, DisplayData>,
    progress: &mut ProgressReporter<'_>,
) -> Result<AgentData> {
    // First pass: check and count, to size the tables. (`collect` into a
    // `Result<Vec<_>>` stops at the first error.)
    let all_results: Vec<IngredientResults> = all_ingredients
        .iter()
        .map(IngredientResults::new)
        .collect::<Result<_>>()?;
    let mut dimensions = DimensionData::new(1, 0);
    for (ingredient, results) in all_ingredients.iter().zip(&all_results) {
        dimensions.max_agents += results.placements.len() + results.n_curves;
        for index in 0..results.n_curves {
            let n_values = curve(ingredient, index)?.len() * VALUES_PER_3D_POINT;
            dimensions.max_subpoints = dimensions.max_subpoints.max(n_values);
        }
    }
    let total_agents = dimensions.max_agents;
    let mut result = AgentData::from_dimensions(dimensions);

    // cellPACK results are a single model: one time step
    let t = 0;
    // The index of the next agent; it is also the agent's ID.
    let mut agent = 0;
    for (ingredient, results) in all_ingredients.iter().zip(&all_results) {
        let recipe_data = ingredient.recipe_data;
        let raw_name = recipe_data
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                input_error(format!(
                    "ingredient '{}' has no 'name' in the recipe",
                    ingredient.key
                ))
            })?;
        // `.cloned()` copies the display data out of the map, which ends
        // the borrow of the map so that it can be changed below.
        let type_name = match get_display_data_for_agent(raw_name, display_data).cloned() {
            // display data from the user: use its name for the agents
            Some(user_display) => {
                let new_name = user_display.name.clone();
                display_data.insert(new_name.clone(), user_display);
                new_name
            }
            // none: work it out from the recipe
            None => {
                let display = ingredient_display_data(geometry_type, recipe_data, geometry_url)?
                    .into_display_data(raw_name)?;
                display_data.insert(raw_name.to_string(), display);
                raw_name.to_string()
            }
        };
        // Upstream quirk: this stays in force for the ingredients after
        // this one, until another one has a "coordsystem".
        if let Some(coordinate_system) = recipe_data.get("coordsystem") {
            handedness = if coordinate_system == "left" {
                HandType::Left
            } else {
                HandType::Right
            };
        }

        if !results.placements.is_empty() {
            let radius = placement_radius(ingredient)?;
            for placement in results.placements {
                let what = format!("a placement of ingredient '{}'", ingredient.key);
                let position = point(element(placement, 0, &what)?, &what)?;
                // (`+ 0.0` is Python's offset for surface agents, which is
                // always zero so far; it only matters for the sign of -0.0)
                let centered = [0, 1, 2].map(|axis| (position[axis] + 0.0) - box_center[axis]);
                result.positions[(t, agent)].copy_from_slice(&centered);
                let rotation = euler_angles(element(placement, 1, &what)?, handedness, &what)?;
                result.rotations[(t, agent)].copy_from_slice(&rotation);
                result.viz_types[(t, agent)] = viz_type::DEFAULT;
                result.unique_ids[(t, agent)] = agent as i64;
                result.radii[(t, agent)] = radius;
                result.types[t].push(type_name.clone());
                result.n_agents[t] += 1;
                agent += 1;
                progress.report(agent as f64 / total_agents as f64);
            }
        } else {
            let radius = match ingredient.results.get("encapsulatingRadius") {
                Some(value) => number(value, "encapsulatingRadius")?,
                None => DEFAULT_RADIUS,
            };
            for index in 0..results.n_curves {
                // A fiber's own position is the origin; its shape is in the
                // subpoints (the converter later moves the position to
                // their center).
                result.viz_types[(t, agent)] = viz_type::FIBER;
                result.unique_ids[(t, agent)] = agent as i64;
                result.radii[(t, agent)] = radius;
                result.types[t].push(type_name.clone());
                let what = format!("a point of curve{index} of ingredient '{}'", ingredient.key);
                let points = curve(ingredient, index)?;
                for (point_index, curve_point) in points.iter().enumerate() {
                    let curve_point = point(curve_point, &what)?;
                    let first = point_index * VALUES_PER_3D_POINT;
                    for axis in 0..VALUES_PER_3D_POINT {
                        result.subpoints[(t, agent)][first + axis] =
                            curve_point[axis] - box_center[axis];
                    }
                }
                result.n_subpoints[(t, agent)] = points.len() * VALUES_PER_3D_POINT;
                result.n_agents[t] += 1;
                agent += 1;
                progress.report(agent as f64 / total_agents as f64);
            }
        }
    }
    Ok(result)
}

/// The radius of an ingredient's placed copies, from the results file:
/// its first `radii` value, else its `encapsulatingRadius`, else 10.
fn placement_radius(ingredient: &Ingredient<'_>) -> Result<f64> {
    let results = ingredient.results;
    if let Some(radii) = results.get("radii") {
        // "radii": [{"radii": [100]}]
        let first = radii
            .get(0)
            .and_then(|sphere| sphere.get("radii"))
            .and_then(|radii| radii.get(0))
            .ok_or_else(|| {
                input_error(format!(
                    "'radii' of ingredient '{}' in the results file should look like \
                     [{{\"radii\": [<number>]}}]",
                    ingredient.key
                ))
            })?;
        number(first, "an ingredient radius")
    } else if let Some(radius) = results.get("encapsulatingRadius") {
        number(radius, "encapsulatingRadius")
    } else {
        Ok(DEFAULT_RADIUS)
    }
}

/// Euler angles in radians for a placement's rotation, which is either a
/// quaternion `[x, y, z, w]` or a matrix (a list of rows, 3×3 or 4×4)
/// (Python: `_get_euler`).
fn euler_angles(rotation: &Value, handedness: HandType, what: &str) -> Result<Vec3> {
    let what = format!("the rotation of {what}");
    // Python: "is the first element a list?"
    let is_matrix = rotation.get(0).is_some_and(Value::is_array);
    let quat = if is_matrix {
        let mut matrix: Mat3 = [[0.0; 3]; 3];
        for (index, row) in matrix.iter_mut().enumerate() {
            *row = point(element(rotation, index, &what)?, &what)?;
        }
        quat_from_matrix(&matrix).ok_or_else(|| {
            input_error(format!(
                "{what} is not a rotation matrix (its determinant is not positive)"
            ))
        })?
    } else {
        let values = rotation.as_array().map(Vec::as_slice).unwrap_or(&[]);
        if values.len() != 4 {
            return Err(input_error(format!(
                "{what} should be a quaternion (4 numbers) or a matrix, found {rotation}"
            )));
        }
        let mut quat = [0.0; 4];
        for (component, value) in quat.iter_mut().zip(values) {
            *component = number(value, &what)?;
        }
        quat_normalized(quat)
            .ok_or_else(|| input_error(format!("{what} is a quaternion of length zero")))?
    };
    Ok(match handedness {
        HandType::Left => {
            let euler = euler_from_quat(quat, EulerSequence::INTRINSIC_ZYX);
            [euler[0], euler[1], -euler[2]]
        }
        HandType::Right => euler_from_quat(quat, EulerSequence::INTRINSIC_XYZ),
    })
}

/// How to display an ingredient, as worked out from its recipe entry.
#[derive(Debug, PartialEq)]
struct IngredientDisplay {
    display_type: DisplayType,
    color: String,
    url: String,
}

impl IngredientDisplay {
    fn into_display_data(self, name: &str) -> Result<DisplayData> {
        let display = DisplayData::new(name, self.display_type).with_url(self.url);
        // Fails for a recipe color with components above 1, as in Python.
        display.with_color(self.color)
    }
}

/// Reads `ingredient[key]` as text. JSON `null` counts as "not there"
/// (where Python would crash on it).
fn text_property<'a>(ingredient: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match ingredient.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(other) => Err(input_error(format!(
            "'{key}' of an ingredient in the recipe should be text, found {other}"
        ))),
    }
}

/// A recipe color (three numbers from 0 to 1) as `#rrggbb`, formatted like
/// Python's `"#%02x%02x%02x" % (int(r * 255), ...)`.
fn hex_color(color: &Value) -> Result<String> {
    let components = color.as_array().map(Vec::as_slice).unwrap_or(&[]);
    if components.len() != 3 {
        return Err(input_error(format!(
            "an ingredient 'color' in the recipe should be 3 numbers, found {color}"
        )));
    }
    let mut hex = String::from("#");
    for component in components {
        // `as i64` cuts off the decimals, like Python's `int()`
        let value = (number(component, "an ingredient color component")? * 255.0) as i64;
        if value < 0 {
            // Python prints a minus sign; the result is not a usable color
            hex.push_str(&format!("-{:x}", value.unsigned_abs()));
        } else {
            // `{:02x}`: lower-case hexadecimal, at least 2 digits
            hex.push_str(&format!("{value:02x}"));
        }
    }
    Ok(hex)
}

/// The file name without folders and without its extension
/// (Python: `os.path.splitext(os.path.basename(path))[0]`).
fn file_stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rfind('.') {
        // A dot only starts an extension if something other than dots
        // comes before it (".hidden" and "..." have no extension).
        Some(dot) if name[..dot].chars().any(|c| c != '.') => &name[..dot],
        _ => name,
    }
}

/// Display type, color and geometry URL for an ingredient that has no
/// display data from the user (Python: `_get_ingredient_display_data`).
fn ingredient_display_data(
    geometry_type: DisplayType,
    ingredient: &Value,
    geometry_url: Option<&str>,
) -> Result<IngredientDisplay> {
    let color = match ingredient.get("color") {
        None | Some(Value::Null) => String::new(),
        Some(color) => hex_color(color)?,
    };
    // A mesh that is `null` is no mesh. `Some(Value::Null)` is "the key is
    // there, with the value null"; `filter` turns it into `None`.
    let mesh_file = ingredient
        .get("meshFile")
        .filter(|mesh_file| !mesh_file.is_null());

    let (display_type, url) =
        if let (DisplayType::Obj, Some(mesh_file)) = (geometry_type, mesh_file) {
            let mesh_type = text_property(ingredient, "meshType")?.unwrap_or("file");
            if mesh_type == "file" {
                let Some(mesh_path) = mesh_file.as_str() else {
                    return Err(input_error(format!(
                        "'meshFile' of an ingredient in the recipe should be a file name, \
                     found {mesh_file}"
                    )));
                };
                let url = match geometry_url {
                    // Upstream quirk: the folder, without the file name.
                    None => format!("{DEFAULT_CELLPACK_URL}geometries/"),
                    Some(base) => format!("{base}{}.obj", file_stem(mesh_path)),
                };
                (DisplayType::Obj, url)
            } else {
                // "raw" meshes (vertices and faces inside the recipe) and
                // anything else: not supported upstream either, drawn as spheres
                (DisplayType::Sphere, String::new())
            }
        } else if geometry_type == DisplayType::Pdb {
            let pdb_name = match ingredient.get("source") {
                // "source": {"pdb": "1ysx"}
                Some(source) if !source.is_null() => text_property(source, "pdb")?,
                _ => text_property(ingredient, "pdb")?,
            }
            .unwrap_or("");
            let url = if pdb_name.contains(".pdb") {
                // a file in the cellPACK database
                format!("{DEFAULT_CELLPACK_URL}other/{pdb_name}")
            } else {
                // a PDB ID, which the viewer downloads from the Protein Data Bank
                pdb_name.to_string()
            };
            (DisplayType::Pdb, url)
        } else {
            let grows = ingredient.get("Type").is_some_and(|kind| kind == "Grow");
            let display_type = if grows {
                DisplayType::Fiber
            } else {
                DisplayType::Sphere
            };
            (display_type, String::new())
        };
    Ok(IngredientDisplay {
        display_type,
        color,
        url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Python: test_get_ingredient_display_data
    #[test]
    fn display_data_from_the_recipe() {
        let example_pdb = json!({
            "meshFile": "autoPACKserver/geometries/i1ysx_23kD_1.dae",
            "coordsystem": "left",
            "encapsulatingRadius": 14.59,
            "name": "i1ysx_23kD",
            "Type": "MultiSphere",
            "source": {"pdb": "1ysx", "transform": {"center": "true"}},
            "pdb": "1ysx",
        });
        let example_obj = json!({
            "color": [0.7843, 0.204, 0.204],
            "encapsulatingRadius": 75,
            "meshFile": "autoPACKserver/geometries/Bacteria_Rad25_1_4.dae",
            "name": "Bacteria_Rad25_1_3",
            "Type": "MultiSphere",
        });
        let example_fiber = json!({
            "color": [1, 0.498, 0.314],
            "Type": "Grow",
            "source": {"pdb": "1ATZ", "transform": {"center": "true"}},
            "name": "snake",
        });
        let display = |geometry_type, ingredient: &Value, url| {
            ingredient_display_data(geometry_type, ingredient, url).unwrap()
        };
        assert_eq!(
            display(DisplayType::Pdb, &example_pdb, Some("url/")),
            IngredientDisplay {
                display_type: DisplayType::Pdb,
                color: String::new(),
                url: "1ysx".to_string(),
            }
        );
        assert_eq!(
            display(DisplayType::Obj, &example_obj, Some("url/")),
            IngredientDisplay {
                display_type: DisplayType::Obj,
                color: "#c73434".to_string(),
                url: "url/Bacteria_Rad25_1_4.obj".to_string(),
            }
        );
        assert_eq!(
            display(DisplayType::Fiber, &example_fiber, Some("url/")),
            IngredientDisplay {
                display_type: DisplayType::Fiber,
                color: "#ff7e50".to_string(),
                url: String::new(),
            }
        );

        // more cases than the Python test has
        // OBJ without a base URL: the default folder, no file name
        assert_eq!(
            display(DisplayType::Obj, &example_obj, None).url,
            format!("{DEFAULT_CELLPACK_URL}geometries/")
        );
        // OBJ for an ingredient without a mesh: sphere or fiber by its Type
        assert_eq!(
            display(DisplayType::Obj, &example_fiber, Some("url/")).display_type,
            DisplayType::Fiber
        );
        let no_mesh = json!({"meshFile": null, "pdb": null, "color": null, "Type": "SingleSphere"});
        assert_eq!(
            display(DisplayType::Obj, &no_mesh, None),
            IngredientDisplay {
                display_type: DisplayType::Sphere,
                color: String::new(),
                url: String::new(),
            }
        );
        // PDB: a file name is looked up in the cellPACK database, null is no URL
        let pdb_file = json!({"pdb": "HIV_1.pdb"});
        assert_eq!(
            display(DisplayType::Pdb, &pdb_file, None).url,
            format!("{DEFAULT_CELLPACK_URL}other/HIV_1.pdb")
        );
        let null_source = json!({"source": {"pdb": null}, "pdb": "ignored"});
        assert_eq!(display(DisplayType::Pdb, &null_source, None).url, "");
        assert_eq!(display(DisplayType::Pdb, &no_mesh, None).url, "");
        // a mesh given as vertices inside the recipe is drawn as a sphere
        let raw_mesh = json!({"meshFile": {"verts": []}, "meshType": "raw"});
        assert_eq!(
            display(DisplayType::Obj, &raw_mesh, None).display_type,
            DisplayType::Sphere
        );
        // no Type at all: a sphere
        assert_eq!(
            display(DisplayType::Sphere, &json!({}), None).display_type,
            DisplayType::Sphere
        );
        // malformed properties
        for bad in [
            json!({"color": [1, 0]}),
            json!({"color": "red"}),
            json!({"color": [1, 0, "x"]}),
            json!({"meshFile": 5}),
            json!({"meshFile": {"verts": []}}),
        ] {
            assert!(ingredient_display_data(DisplayType::Obj, &bad, None).is_err());
        }
        assert!(ingredient_display_data(DisplayType::Pdb, &json!({"pdb": 5}), None).is_err());
    }

    #[test]
    fn colors_are_formatted_like_python() {
        assert_eq!(hex_color(&json!([0.498, 0.498, 0.498])).unwrap(), "#7e7e7e");
        assert_eq!(hex_color(&json!([0, 1, 0.999])).unwrap(), "#00fffe");
        // out of range components give what Python gives: not a color
        let too_bright = hex_color(&json!([1.5, 0, 0])).unwrap();
        assert_eq!(too_bright, "#17e0000");
        let display = IngredientDisplay {
            display_type: DisplayType::Sphere,
            color: too_bright,
            url: String::new(),
        };
        assert!(matches!(
            display.into_display_data("x"),
            Err(SimulariumError::Data(_))
        ));
        assert_eq!(hex_color(&json!([-0.02, 0, 0])).unwrap(), "#-50000");
    }

    #[test]
    fn file_names_lose_folder_and_extension() {
        assert_eq!(
            file_stem("autoPACKserver/geometries/Bacteria_Rad25_1_4.dae"),
            "Bacteria_Rad25_1_4"
        );
        assert_eq!(file_stem("channel.v2.dae"), "channel.v2");
        assert_eq!(file_stem("no_extension"), "no_extension");
        assert_eq!(file_stem("folder.d/.hidden"), ".hidden");
        assert_eq!(file_stem(""), "");
    }

    // Python: test_get_rotation, and what scipy returns for it
    // (tests/data/golden/cellpack_rotation_scipy.json)
    #[test]
    fn rotations_match_python() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/golden/cellpack_rotation_scipy.json"
        );
        let cases: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let floats = |value: &Value| -> Vec<f64> {
            let numbers = value.as_array().unwrap();
            numbers.iter().map(|v| v.as_f64().unwrap()).collect()
        };
        for (name, exact) in [("quat", true), ("exact_matrix", true), ("matrix", false)] {
            let case = &cases[name];
            for (hand_name, handedness) in [("left", HandType::Left), ("right", HandType::Right)] {
                let angles = euler_angles(&case["input"], handedness, "a test").unwrap();
                let expected = floats(&case[hand_name]);
                if exact {
                    assert_eq!(angles.to_vec(), expected, "{name} {hand_name}");
                } else {
                    // a matrix with 7 decimals is repaired first, by a
                    // different method than scipy's
                    for (a, e) in angles.iter().zip(&expected) {
                        assert!((a - e).abs() < 1e-14, "{name} {hand_name}: {angles:?}");
                    }
                }
            }
        }
        // both describe a turn of 45° around y, then 45° around z
        let round = |angles: Vec3| angles.map(|angle| (angle * 100.0).round() / 100.0);
        for handedness in [HandType::Left, HandType::Right] {
            assert_eq!(
                round(euler_angles(&cases["quat"]["input"], handedness, "a test").unwrap()),
                round(euler_angles(&cases["matrix"]["input"], handedness, "a test").unwrap())
            );
        }
        // malformed rotations
        for bad in [
            json!([0, 0, 0, 0]),
            json!([0, 0, 1]),
            json!([0, 0, "1", 0]),
            json!("north"),
            json!([[1, 0, 0], [0, 1, 0]]),
            json!([[1, 0, 0], [0, 1, 0], [0, 0, -1]]),
            json!([[1, 0], [0, 1], [0, 0]]),
        ] {
            assert!(
                euler_angles(&bad, HandType::Right, "a test").is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn bounding_box_center_and_size() {
        let recipe = json!({"options": {"boundingBox": [[-50, -20.5, 0], [150, 79.5, 40]]}});
        assert_eq!(
            bounding_box(&recipe).unwrap(),
            ([50.0, 29.5, 20.0], [200.0, 100.0, 40.0])
        );
        for bad in [
            json!({}),
            json!({"options": {}}),
            json!({"options": {"boundingBox": [[0, 0, 0]]}}),
            json!({"options": {"boundingBox": [[0, 0, 0], [1, 1]]}}),
            json!({"options": {"boundingBox": [[0, 0, 0], [1, 1, "1"]]}}),
        ] {
            assert!(bounding_box(&bad).is_err(), "{bad}");
        }
    }
}
