//! The cellPACK converter. Python: converters/test_cellpack_converter.py.
//!
//! Every configuration of the Python test is converted here and compared
//! with the file Python wrote for it (`tests/data/golden/cellpack_*.json`
//! and `.bin`), byte for byte; the literal expectations of the Python test
//! are asserted as well.
//!
//! The inputs in `tests/data/cellpack/` are
//! - the upstream test files (`mock_*`, `two_ingredients_*`, `example_2D_*`);
//! - `Bacteria_Rad25_1_4.json`, `IngredientC_1_2.json`, `snake.json`: the
//!   ingredient files those recipes include, from the cellPACK database
//!   (Python downloads them);
//! - `synthetic_*`: a made-up recipe that has what the upstream files lack:
//!   compartments, rotation matrices, right-handed ingredients, PDB names.

mod common;

use common::{assert_matches_golden_json, read_bytes, read_text};
use indexmap::IndexMap;
use serde_json::{Value, json};
use simulariumio::cellpack::{CellpackConverter, CellpackData, HandType};
use simulariumio::file_format::SimulariumFile;
use simulariumio::writers::json::format_trajectory_data;
use simulariumio::{
    Converter, DisplayData, DisplayType, Engine, EngineInput, InputFileData, MetaData,
    ProgressReporter, SimulariumError, TrajectoryConverter, TrajectoryData, UnitData,
};

const AICS_URL: &str = "https://aics-simularium-data.s3.us-east-2.amazonaws.com/meshes/obj/";

fn file(name: &str) -> InputFileData {
    InputFileData::new(read_text(&format!("cellpack/{name}")))
        .unwrap()
        .with_path(name)
}

/// The results and recipe files `<name>_results.json` / `<name>_recipe.json`
/// with all the ingredient files any of the test recipes include.
fn example(name: &str) -> CellpackData {
    CellpackData::new(
        file(&format!("{name}_results.json")),
        file(&format!("{name}_recipe.json")),
    )
    .with_include_files(vec![
        file("Bacteria_Rad25_1_4.json"),
        file("IngredientC_1_2.json"),
        file("snake.json"),
        file("synthetic_filament.json"),
    ])
}

fn nanoseconds_and_nanometers(input: CellpackData) -> CellpackData {
    input
        .with_time_units(UnitData::new("ns", 1.0).unwrap())
        .with_spatial_units(UnitData::new("nm", 1.0).unwrap())
}

/// The input of most of the Python tests.
fn mock() -> CellpackData {
    nanoseconds_and_nanometers(example("mock"))
        .with_geometry_type(DisplayType::Sphere)
        .with_geometry_url(AICS_URL)
}

fn mock_with_display_data() -> CellpackData {
    let mut display_data = IndexMap::new();
    display_data.insert(
        "Sphere_radius_100".to_string(),
        DisplayData::new("New_name", DisplayType::Pdb)
            .with_url("pdbid")
            .with_color("#ff4741")
            .unwrap(),
    );
    mock()
        .with_display_data(display_data)
        .with_meta_data(MetaData {
            scale_factor: Some(100.0),
            ..MetaData::default()
        })
}

fn two_ingredients() -> CellpackData {
    nanoseconds_and_nanometers(example("two_ingredients"))
        .with_geometry_type(DisplayType::Obj)
        .with_handedness(HandType::Left)
        .with_geometry_url(AICS_URL)
}

fn convert(input: CellpackData) -> Result<TrajectoryData, SimulariumError> {
    CellpackConverter::read(input, &mut ProgressReporter::none())
}

/// Converts, checks that JSON and binary are identical to Python's files,
/// and returns the JSON structure for further assertions.
fn convert_and_check(input: CellpackData, golden_name: &str) -> SimulariumFile {
    let converter = TrajectoryConverter::new(convert(input).unwrap());
    assert_matches_golden_json(&converter.to_json(true).unwrap(), golden_name, true);
    let binary = converter.to_binary(true).unwrap();
    assert!(
        binary[0] == read_bytes(&format!("golden/{golden_name}.bin")),
        "{golden_name}: binary differs from Python's"
    );
    format_trajectory_data(converter.data()).unwrap()
}

fn assert_all_close(actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len());
    for (index, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert!(
            (a - e).abs() <= 1e-8 + 1e-5 * e.abs(),
            "value {index}: {a} != {e}"
        );
    }
}

/// The automatic scale factor for the mock data: one sphere of radius 100,
/// brought down to the viewer's maximum size of 64.
const AUTO_SCALE_FACTOR: f64 = 64.0 / 200.0;

// Python: test_typeMapping, test_camera_setting, test_box_size, test_bundleData
#[test]
fn mock_recipe_with_defaults() {
    let result = convert_and_check(mock(), "cellpack_default");
    let info = serde_json::to_value(&result.trajectory_info).unwrap();
    assert_eq!(
        info["typeMapping"],
        json!({
            "0": {
                "name": "Sphere_radius_100",
                "geometry": {"displayType": "SPHERE", "color": "#7e7e7e"},
            },
        })
    );
    assert_eq!(
        info["cameraDefault"],
        json!({
            "position": {"x": 10.0, "y": 0.0, "z": 100.0},
            "lookAtPosition": {"x": 10.0, "y": 0.0, "z": 0.0},
            "upVector": {"x": 0.0, "y": 1.0, "z": 0.0},
            "fovDegrees": 75.0,
        })
    );
    // the recipe's bounding box is 1000 x 1000 x 1
    assert_eq!(
        info["size"],
        json!({
            "x": 1000.0 * AUTO_SCALE_FACTOR,
            "y": 1000.0 * AUTO_SCALE_FACTOR,
            "z": 1.0 * AUTO_SCALE_FACTOR,
        })
    );
    assert_eq!(info["timeUnits"], json!({"magnitude": 1.0, "name": "ns"}));
    // 1 nm divided by the scale factor
    assert_eq!(
        info["spatialUnits"],
        json!({"magnitude": 3.125, "name": "nm"})
    );
    assert_eq!(result.trajectory_info.total_steps, 1);
    assert_all_close(
        &result.spatial_data.bundle_data[0].data,
        &[
            1000.0,                       // viz type
            0.0,                          // id
            0.0,                          // type
            250.0 * AUTO_SCALE_FACTOR,    // x: 750 shifted by the box center and scaled
            250.0 * AUTO_SCALE_FACTOR,    // y
            49.5 * AUTO_SCALE_FACTOR,     // z: 50 shifted by 0.5 and scaled
            std::f64::consts::FRAC_PI_2,  // x rotation: a quarter turn
            0.6435011087932847,           // y rotation
            -std::f64::consts::FRAC_PI_2, // the test data is left handed: negative z
            100.0 * AUTO_SCALE_FACTOR,    // radius
            0.0,                          // number of subpoints
        ],
    );
}

// Python: test_box_size_scale_factor, test_typeMapping_with_input_display_data
#[test]
fn provided_display_data_and_scale_factor() {
    let result = convert_and_check(mock_with_display_data(), "cellpack_display_data");
    // The input box was 1000 x 1000 x 1; it is scaled by the scale factor
    // and then by 0.1, the default cellPACK to Simularium scaling.
    let size = result.trajectory_info.size.unwrap();
    assert_eq!(
        [size.x, size.y, size.z],
        [
            1000.0 * 100.0 * 0.1,
            1000.0 * 100.0 * 0.1,
            1.0 * 100.0 * 0.1
        ]
    );
    assert_eq!(
        serde_json::to_value(&result.trajectory_info.type_mapping).unwrap(),
        json!({
            "0": {
                "name": "New_name",
                "geometry": {"displayType": "PDB", "url": "pdbid", "color": "#ff4741"},
            },
        })
    );
}

// The input of Python's test_callback_fn: a recipe whose two ingredients are
// kept in separate files.
#[test]
fn recipe_with_included_ingredients() {
    let result = convert_and_check(two_ingredients(), "cellpack_two_ingredients");
    assert_eq!(
        serde_json::to_value(&result.trajectory_info.type_mapping).unwrap(),
        json!({
            "0": {
                "name": "IngredientC_1_1",
                "geometry": {"displayType": "OBJ", "url": format!("{AICS_URL}IngredientC_1_2.obj")},
            },
            "1": {
                "name": "Bacteria_Rad25_1_3",
                "geometry": {
                    "displayType": "OBJ",
                    "url": format!("{AICS_URL}Bacteria_Rad25_1_4.obj"),
                    "color": "#c73434",
                },
            },
        })
    );
    // 3 + 34 placements, 11 values each
    assert_eq!(result.spatial_data.bundle_data[0].data.len(), 37 * 11);
}

// The upstream example with a fiber ("snake"), which no upstream test converts.
#[test]
fn recipe_with_a_fiber() {
    let result = convert_and_check(
        example("example_2D").with_geometry_type(DisplayType::Sphere),
        "cellpack_example_2d_sphere",
    );
    let mapping = serde_json::to_value(&result.trajectory_info.type_mapping).unwrap();
    assert_eq!(mapping["1"]["name"], json!("snake"));
    assert_eq!(mapping["1"]["geometry"]["displayType"], json!("FIBER"));
    // without a geometry URL every mesh gets the URL of the default folder
    let result = convert_and_check(
        example("example_2D").with_geometry_type(DisplayType::Obj),
        "cellpack_example_2d_obj",
    );
    let mapping = serde_json::to_value(&result.trajectory_info.type_mapping).unwrap();
    assert_eq!(
        mapping["0"]["geometry"]["url"],
        json!(
            "https://raw.githubusercontent.com/mesoscope/cellPACK_data/master/cellPACK_database_1.1.0/geometries/"
        )
    );
    // The default geometry type, PDB, makes Python crash on this recipe
    // (`"pdb": null`); here such ingredients just have no structure to load.
    let data = convert(example("example_2D")).unwrap();
    let display = &data.agent_data.display_data;
    assert_eq!(display["IngredientC_1_1"].display_type, DisplayType::Pdb);
    assert_eq!(display["IngredientC_1_1"].url, "");
    assert_eq!(display["snake"].url, "1ATZ");
}

// A made-up recipe with compartments, converted with every geometry type.
#[test]
fn recipe_with_compartments() {
    // defaults: PDB, right-handed
    let result = convert_and_check(example("synthetic"), "cellpack_synthetic_pdb");
    let mapping = serde_json::to_value(&result.trajectory_info.type_mapping).unwrap();
    // the ingredient's `name` is displayed, not its key `free_protein`
    assert_eq!(mapping["0"]["name"], json!("Free Protein"));
    assert_eq!(
        mapping["0"]["geometry"]["url"],
        json!(
            "https://raw.githubusercontent.com/mesoscope/cellPACK_data/master/cellPACK_database_1.1.0/other/1abc.pdb"
        )
    );
    assert_eq!(mapping["2"]["geometry"]["url"], json!("3def"));
    // 3 + 1 + 2 placements, 2 fibers, 1 placement
    let data = convert(example("synthetic")).unwrap();
    assert_eq!(data.agent_data.n_agents, vec![9]);
    assert_eq!(
        data.agent_data.n_subpoints.row(0),
        [0, 0, 0, 0, 0, 0, 12, 6, 0]
    );
    // the camera sits at the depth of the bounding box, 40
    let camera = result.trajectory_info.camera_default.unwrap();
    assert_eq!(camera.position.z, 40.0);

    convert_and_check(
        example("synthetic")
            .with_geometry_type(DisplayType::Obj)
            .with_geometry_url("https://example.com/obj/"),
        "cellpack_synthetic_obj",
    );
    convert_and_check(
        example("synthetic")
            .with_geometry_type(DisplayType::Obj)
            .with_handedness(HandType::Left),
        "cellpack_synthetic_obj_no_url",
    );

    // spheres, with everything else a user can set: box size, scale factor,
    // display data found regardless of case, a plot
    let mut display_data = IndexMap::new();
    display_data.insert(
        "CHANNEL".to_string(),
        DisplayData::new("Channel protein", DisplayType::Obj)
            .with_url("channel.obj")
            .with_radius(4.0),
    );
    let input = example("synthetic")
        .with_geometry_type(DisplayType::Sphere)
        .with_meta_data(MetaData {
            scale_factor: Some(2.5),
            ..MetaData::with_box_size([300.0, 200.0, 100.0])
        })
        .with_display_data(display_data)
        .with_plots(vec![json!({"layout": {"title": "a plot"}, "data": []})]);
    let data = convert(input.clone()).unwrap();
    // upstream quirk: the renamed ingredient is listed under both names
    let keys: Vec<&String> = data.agent_data.display_data.keys().collect();
    assert_eq!(
        keys,
        [
            "CHANNEL",
            "Free Protein",
            "Mesh_Raw",
            "Channel protein",
            "filament",
            "blob"
        ]
    );
    convert_and_check(input, "cellpack_synthetic_sphere");
}

#[test]
fn handedness_decides_the_rotation_convention() {
    // The recipe says nothing about the first ingredients' coordinate
    // system, so the setting applies to them ...
    let right = convert(example("synthetic")).unwrap();
    let left = convert(example("synthetic").with_handedness(HandType::Left)).unwrap();
    assert_ne!(
        right.agent_data.rotations[(0, 0)],
        left.agent_data.rotations[(0, 0)]
    );
    // ... but "channel" is marked left-handed, and (upstream quirk) so are
    // all ingredients after it: agents 4 to 8 do not depend on the setting.
    for agent in 4..9 {
        assert_eq!(
            right.agent_data.rotations[(0, agent)],
            left.agent_data.rotations[(0, agent)]
        );
    }
    // positions never depend on it
    assert_eq!(right.agent_data.positions, left.agent_data.positions);
}

// Python: test_input_file_error
#[test]
fn bad_input_files_are_errors() {
    let is_input_error =
        |input: CellpackData| matches!(convert(input), Err(SimulariumError::InputData(_)));
    // a results file passed as the recipe
    let mut input = mock();
    input.recipe_file = file("mock_results.json");
    assert!(is_input_error(input));
    // results that are not JSON
    let mut input = mock();
    input.results_file = InputFileData::new("SCENE simpleSystem\n\n").unwrap();
    assert!(is_input_error(input));
    // results that are not text at all
    let mut input = mock();
    input.results_file = InputFileData::new(vec![0xff, 0xfe, 0x00]).unwrap();
    assert!(is_input_error(input));
    // results of another recipe
    let mut input = mock();
    input.results_file = file("two_ingredients_results.json");
    assert!(is_input_error(input));

    // the included ingredient files were not provided
    let mut input = two_ingredients();
    input.include_files.clear();
    let error = convert(input).unwrap_err();
    assert!(matches!(error, SimulariumError::InputData(_)));
    assert!(error.to_string().contains("Bacteria_Rad25_1_4.json"));

    // malformed placements: each must be an error, never a panic
    let results: Value = serde_json::from_str(&read_text("cellpack/mock_results.json")).unwrap();
    // A nested function, not a closure: a function may return a borrow of
    // its argument, for a closure the compiler cannot work out the lifetime.
    fn ingredient(results: &mut Value) -> &mut Value {
        &mut results["cytoplasme"]["ingredients"]["Sphere_radius_100"]
    }
    // A list of functions that each damage the results in one way.
    // `Box<dyn Fn(..)>` is "some closure, whichever it is, on the heap":
    // every closure has its own type, and a list needs one element type.
    type Damage = Box<dyn Fn(&mut Value)>;
    let broken_results: Vec<Damage> = vec![
        Box::new(|r| ingredient(r)["results"] = json!("none")),
        Box::new(|r| ingredient(r)["results"] = json!([[[1, 2, 3]]])),
        Box::new(|r| ingredient(r)["results"] = json!([[[1, 2], [0, 0, 0, 1]]])),
        Box::new(|r| ingredient(r)["results"] = json!([[[1, 2, "3"], [0, 0, 0, 1]]])),
        Box::new(|r| ingredient(r)["results"] = json!([[[1, 2, 3], [0, 0, 0, 0]]])),
        Box::new(|r| ingredient(r)["results"] = json!([[[1, 2, 3], [0, 0, 1]]])),
        Box::new(|r| ingredient(r)["results"] = json!([5])),
        Box::new(|r| ingredient(r)["radii"] = json!([])),
        Box::new(|r| ingredient(r)["radii"] = json!([{"radii": ["big"]}])),
        Box::new(|r| ingredient(r)["nbCurve"] = json!(-1)),
        Box::new(|r| {
            ingredient(r)["results"] = json!([]);
            ingredient(r)["nbCurve"] = json!(1);
        }),
        Box::new(|r| {
            ingredient(r)["results"] = json!([]);
            ingredient(r)["nbCurve"] = json!(1);
            ingredient(r)["curve0"] = json!([[1, 2, 3], [4, 5]]);
        }),
        Box::new(|r| {
            ingredient(r).as_object_mut().unwrap().remove("results");
        }),
    ];
    for (index, break_it) in broken_results.iter().enumerate() {
        let mut broken = results.clone();
        break_it(&mut broken);
        let mut input = mock();
        input.results_file = InputFileData::new(broken.to_string()).unwrap();
        assert!(is_input_error(input), "broken results #{index}");
    }

    // An ingredient that was not placed at all is fine: no agents.
    let mut empty = results.clone();
    ingredient(&mut empty)["results"] = json!([]);
    let mut input = mock();
    input.results_file = InputFileData::new(empty.to_string()).unwrap();
    let data = convert(input).unwrap();
    assert_eq!(data.agent_data.n_agents, vec![0]);
}

// Python: test_callback_fn
#[test]
fn reports_progress() {
    let mut calls = Vec::new();
    {
        let mut progress = ProgressReporter::new(|fraction| calls.push(fraction), 0.0);
        CellpackConverter::read(two_ingredients(), &mut progress).unwrap();
    }
    // one call per placed ingredient
    assert_eq!(calls.len(), 37);
    let mut last = 0.0;
    for call in calls {
        // strictly increasing, never above 1.0 (100%)
        assert!(call > last && call <= 1.0);
        last = call;
    }
    assert_eq!(last, 1.0);
}

#[test]
fn converts_through_the_engine_registry() {
    assert_eq!(Engine::from_id("cellpack"), Some(Engine::Cellpack));
    let info = Engine::Cellpack.info();
    assert_eq!(info.name, "cellPACK");
    let files: Vec<(&str, bool)> = info
        .input_files
        .iter()
        .map(|file| (file.key, file.required))
        .collect();
    assert_eq!(
        files,
        [
            ("results_file", true),
            ("recipe_file", true),
            ("include_files", false)
        ]
    );
    let options: Vec<&str> = info.options.iter().map(|option| option.key).collect();
    assert_eq!(options, ["geometry_type", "handedness", "geometry_url"]);

    let contents = |name: &str| InputFileData::new(read_text(&format!("cellpack/{name}"))).unwrap();
    let mut generic =
        EngineInput::with_file("results_file", contents("two_ingredients_results.json"));
    generic.files.insert(
        "recipe_file".to_string(),
        contents("two_ingredients_recipe.json"),
    );
    // Three ways to name an included file: the file's own path, the bare
    // file name as key, or the key with an `include_files/` prefix.
    generic
        .files
        .insert("anything".to_string(), file("Bacteria_Rad25_1_4.json"));
    generic.files.insert(
        "include_files/IngredientC_1_2.json".to_string(),
        contents("IngredientC_1_2.json"),
    );
    generic
        .files
        .insert("snake.json".to_string(), contents("snake.json"));
    generic.time_units = Some(UnitData::new("ns", 1.0).unwrap());
    generic.spatial_units = Some(UnitData::new("nm", 1.0).unwrap());
    generic
        .options
        .insert("geometry_type".to_string(), json!("OBJ"));
    generic
        .options
        .insert("handedness".to_string(), json!("left"));
    generic
        .options
        .insert("geometry_url".to_string(), json!(AICS_URL));
    let via_registry = Engine::Cellpack
        .convert(generic.clone(), &mut ProgressReporter::none())
        .unwrap();
    assert_eq!(via_registry, convert(two_ingredients()).unwrap());

    // the defaults
    let mut defaults = generic.clone();
    defaults.options = serde_json::Map::new();
    defaults.time_units = None;
    defaults.spatial_units = None;
    let typed = CellpackConverter::input_from_generic(defaults).unwrap();
    assert_eq!(typed.geometry_type, DisplayType::Pdb);
    assert_eq!(typed.handedness, HandType::Right);
    assert_eq!(typed.geometry_url, None);
    assert_eq!(typed.time_units, UnitData::seconds());
    assert_eq!(typed.spatial_units, UnitData::meters());
    let names: Vec<&str> = typed
        .include_files
        .iter()
        .map(|file| file.file_path.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Bacteria_Rad25_1_4.json",
            "IngredientC_1_2.json",
            "snake.json"
        ]
    );

    // bad options and missing files
    for (key, value) in [
        ("geometry_type", json!("CUBE")),
        ("geometry_type", json!(3)),
        ("handedness", json!("up")),
        ("handedness", json!(true)),
        ("geometry_url", json!(5)),
    ] {
        let mut bad = generic.clone();
        bad.options.insert(key.to_string(), value.clone());
        assert!(
            matches!(
                CellpackConverter::input_from_generic(bad),
                Err(SimulariumError::Data(_))
            ),
            "{key} = {value}"
        );
    }
    for missing in ["results_file", "recipe_file"] {
        let mut incomplete = generic.clone();
        incomplete.files.shift_remove(missing);
        assert!(matches!(
            CellpackConverter::input_from_generic(incomplete),
            Err(SimulariumError::MissingData(_))
        ));
    }
}
