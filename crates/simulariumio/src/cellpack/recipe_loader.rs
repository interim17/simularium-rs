//! Reading a cellPACK recipe: the part of `cellpack`'s `RecipeLoader`
//! (`cellpack/autopack/loaders/recipe_loader.py`, version 1.0.3) that the
//! converter needs.
//!
//! A recipe in the original format looks like this:
//!
//! ```json
//! {
//!   "recipe": { "name": "...", "version": "1.0" },
//!   "options": { "boundingBox": [[0, 0, 0], [1000, 1000, 1]] },
//!   "cytoplasme": { "ingredients": { "<key>": { <ingredient> }, ... } },
//!   "compartments": {
//!     "<compartment>": {
//!       "surface":  { "ingredients": { "<key>": { <ingredient> }, ... } },
//!       "interior": { "ingredients": { "<key>": { <ingredient> }, ... } }
//!     }
//!   }
//! }
//! ```
//!
//! An `<ingredient>` is either the ingredient's properties, or a reference
//! to a file that holds them: `{ "include": "snake.json" }`. Loading a
//! recipe means replacing every reference by the contents of its file.
//!
//! The results file has the same outline (without `options`), holding each
//! ingredient's placements. [`get_all_ingredients`] pairs every ingredient
//! of the results with its recipe entry.
//!
//! The JSON is handled as `serde_json::Value` trees instead of typed
//! structs: ingredients have dozens of optional properties, of which the
//! converter looks at a handful.

use crate::data::InputFileData;
use crate::error::{Result, SimulariumError};
use serde_json::Value;

/// All errors from reading the input files start the way Python's do.
pub(crate) fn input_error(issue: impl std::fmt::Display) -> SimulariumError {
    SimulariumError::input(format!("Error reading cellpack input file: {issue}"))
}

/// Parses an input file as JSON; `what` names it in the error message.
pub(crate) fn parse_json(file: &InputFileData, what: &str) -> Result<Value> {
    let text = file
        .as_text()
        .map_err(|error| input_error(format!("{what} is not a JSON file ({error})")))?;
    serde_json::from_str(text)
        .map_err(|error| input_error(format!("{what} is not valid JSON: {error}")))
}

/// The part of a path or URL after the last `/`.
fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `value[key]` where a JSON object with that key is expected (Python
/// raises `KeyError` or `TypeError` otherwise). `location` says where in
/// the file we are, for the error message.
pub(crate) fn member<'a>(value: &'a Value, key: &str, location: &str) -> Result<&'a Value> {
    value
        .get(key)
        .ok_or_else(|| input_error(format!("{location} has no '{key}'")))
}

/// Reads a recipe and resolves its `include` references
/// (Python: `RecipeLoader._load_json`).
pub(crate) fn load_recipe(
    recipe_file: &InputFileData,
    include_files: &[InputFileData],
) -> Result<Value> {
    let mut recipe = parse_json(recipe_file, "the recipe")?;
    if !recipe.is_object() {
        return Err(input_error("the recipe is not a JSON object"));
    }
    member(&recipe, "recipe", "the recipe")?;
    // The converter takes the bounding box from here. A recipe without it
    // is not a recipe in the original format.
    if recipe
        .get("options")
        .and_then(|options| options.get("boundingBox"))
        .is_none()
    {
        let is_new_format = ["format_version", "composition", "objects", "bounding_box"]
            .iter()
            .any(|key| recipe.get(key).is_some());
        return Err(input_error(if is_new_format {
            "the recipe is in the newer cellPACK recipe format (with `format_version`, \
             `objects` and `composition`), which is not supported; only recipes in the \
             original format, with `options.boundingBox` and `cytoplasme` / `compartments`, \
             can be converted"
        } else {
            "the recipe has no 'options' with a 'boundingBox'"
        }));
    }

    if recipe.get("cytoplasme").is_some() {
        // `&mut recipe["cytoplasme"]`: a writable borrow of that subtree.
        resolve_ingredients(&mut recipe["cytoplasme"], "cytoplasme", include_files)?;
    }
    if let Some(compartments) = recipe.get_mut("compartments") {
        match compartments {
            Value::Object(compartments) => {
                if compartments.contains_key("include") {
                    return Err(input_error(
                        "the recipe merges in other recipe files with 'compartments.include', \
                         which is not supported",
                    ));
                }
                for (name, compartment) in compartments.iter_mut() {
                    for region in ["surface", "interior"] {
                        if compartment.get(region).is_some() {
                            let location = format!("compartment '{name}' {region}");
                            resolve_ingredients(
                                &mut compartment[region],
                                &location,
                                include_files,
                            )?;
                        }
                    }
                }
            }
            // `"compartments": null` or `[]` or `""`: Python skips it
            Value::Null => {}
            Value::Array(list) if list.is_empty() => {}
            Value::String(text) if text.is_empty() => {}
            _ => {
                return Err(input_error(
                    "the recipe's 'compartments' is not a JSON object",
                ));
            }
        }
    }
    Ok(recipe)
}

/// Replaces every `{"include": "<file>"}` among `region.ingredients` by the
/// contents of that file (Python: `RecipeLoader._request_sub_recipe`).
fn resolve_ingredients(
    region: &mut Value,
    location: &str,
    include_files: &[InputFileData],
) -> Result<()> {
    let ingredients = region
        .get_mut("ingredients")
        .ok_or_else(|| input_error(format!("{location} in the recipe has no 'ingredients'")))?;
    let Value::Object(ingredients) = ingredients else {
        // an empty list or null instead of an object: nothing to resolve
        return Ok(());
    };
    for (key, ingredient) in ingredients.iter_mut() {
        let Some(include) = ingredient.get("include") else {
            continue;
        };
        let Some(file_name) = include.as_str() else {
            return Err(input_error(format!(
                "the 'include' of ingredient '{key}' is not a file name"
            )));
        };
        let file = include_files
            .iter()
            .find(|file| file.file_path == file_name)
            .or_else(|| {
                include_files.iter().find(|file| {
                    !file.file_path.is_empty() && base_name(&file.file_path) == base_name(file_name)
                })
            })
            .ok_or_else(|| {
                input_error(format!(
                    "ingredient '{key}' of the recipe is kept in the separate file \
                     '{file_name}', which was not provided. Add it to the included files \
                     (cellPACK's own are in the cellPACK_data repository on GitHub, \
                     folder cellPACK_database_1.1.0/recipes)"
                ))
            })?;
        // `*ingredient = ...` writes through the mutable reference: the
        // reference node is replaced by the file's contents.
        *ingredient = parse_json(file, &format!("the included file '{file_name}'"))?;
    }
    Ok(())
}

/// One ingredient: its placements from the results file and its properties
/// from the recipe. Both are borrowed from the parsed files (`'a`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ingredient<'a> {
    /// The ingredient's key in the files (the recipe's `name` property is
    /// what the converter displays; this is for error messages).
    pub(crate) key: &'a str,
    pub(crate) results: &'a Value,
    pub(crate) recipe_data: &'a Value,
}

/// Pairs each ingredient of the results with its entry in the recipe, in
/// the order of the results file: first those of the cytoplasm, then per
/// compartment those on its surface and those in its interior
/// (Python: `RecipeLoader.get_all_ingredients`).
pub(crate) fn get_all_ingredients<'a>(
    recipe: &'a Value,
    results: &'a Value,
) -> Result<Vec<Ingredient<'a>>> {
    if !results.is_object() {
        return Err(input_error("the results file is not a JSON object"));
    }
    let mut all_ingredients = Vec::new();
    if let Some(cytoplasm) = results.get("cytoplasme") {
        let recipe_region = recipe.get("cytoplasme");
        collect(cytoplasm, recipe_region, "cytoplasme", &mut all_ingredients)?;
    }
    if let Some(compartments) = results.get("compartments").and_then(Value::as_object) {
        for (name, compartment) in compartments {
            for region in ["surface", "interior"] {
                if let Some(results_region) = compartment.get(region) {
                    let recipe_region = recipe
                        .get("compartments")
                        .and_then(|compartments| compartments.get(name))
                        .and_then(|compartment| compartment.get(region));
                    let location = format!("compartment '{name}' {region}");
                    collect(
                        results_region,
                        recipe_region,
                        &location,
                        &mut all_ingredients,
                    )?;
                }
            }
        }
    }
    Ok(all_ingredients)
}

/// Adds the ingredients of one region (the cytoplasm, a compartment's
/// surface or interior) to `all_ingredients`.
fn collect<'a>(
    results_region: &'a Value,
    recipe_region: Option<&'a Value>,
    location: &str,
    all_ingredients: &mut Vec<Ingredient<'a>>,
) -> Result<()> {
    let results = member(
        results_region,
        "ingredients",
        &format!("{location} in the results"),
    )?;
    let Some(results) = results.as_object() else {
        if results.as_array().is_some_and(Vec::is_empty) || results.is_null() {
            return Ok(());
        }
        return Err(input_error(format!(
            "the 'ingredients' of {location} in the results are not a JSON object"
        )));
    };
    for (key, ingredient_results) in results {
        let recipe_data = recipe_region
            .and_then(|region| region.get("ingredients"))
            .and_then(|ingredients| ingredients.get(key))
            .ok_or_else(|| {
                input_error(format!(
                    "the results have an ingredient '{key}' in {location} that the recipe \
                     does not have. Do the two files belong together?"
                ))
            })?;
        all_ingredients.push(Ingredient {
            key,
            results: ingredient_results,
            recipe_data,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(value: &Value) -> InputFileData {
        InputFileData::new(value.to_string()).unwrap()
    }

    fn recipe() -> Value {
        json!({
            "recipe": {"name": "test"},
            "options": {"boundingBox": [[0, 0, 0], [1, 1, 1]]},
            "cytoplasme": {"ingredients": {
                "a": {"name": "A"},
                "b": {"include": "autoPACKserver/recipes/b_1.json", "name": "ignored"},
            }},
            "compartments": {"cell": {
                "surface": {"ingredients": {"c": {"include": "c.json"}}},
                "interior": {"ingredients": {"d": {"name": "D"}}},
            }},
        })
    }

    fn includes() -> Vec<InputFileData> {
        vec![
            file(&json!({"name": "C"})).with_path("some/folder/c.json"),
            file(&json!({"name": "B"})).with_path("b_1.json"),
        ]
    }

    #[test]
    fn resolves_included_ingredients() {
        let loaded = load_recipe(&file(&recipe()), &includes()).unwrap();
        // the reference is replaced as a whole, its own "name" is gone
        assert_eq!(
            loaded["cytoplasme"]["ingredients"]["b"],
            json!({"name": "B"})
        );
        assert_eq!(
            loaded["cytoplasme"]["ingredients"]["a"],
            json!({"name": "A"})
        );
        assert_eq!(
            loaded["compartments"]["cell"]["surface"]["ingredients"]["c"],
            json!({"name": "C"})
        );

        // a missing include is an error that names the file
        let error = load_recipe(&file(&recipe()), &includes()[..1]).unwrap_err();
        assert!(matches!(error, SimulariumError::InputData(_)));
        assert!(
            error
                .to_string()
                .contains("autoPACKserver/recipes/b_1.json")
        );
        // an included file that is not JSON
        let broken = vec![
            InputFileData::new("not json").unwrap().with_path("c.json"),
            includes().remove(1),
        ];
        assert!(load_recipe(&file(&recipe()), &broken).is_err());
    }

    #[test]
    fn pairs_results_with_the_recipe() {
        let loaded = load_recipe(&file(&recipe()), &includes()).unwrap();
        let results = json!({
            "cytoplasme": {"ingredients": {"b": {"results": [1]}, "a": {"results": [2]}}},
            "compartments": {"cell": {
                "interior": {"ingredients": {"d": {"results": [3]}}},
                "surface": {"ingredients": {"c": {"results": [4]}}},
            }},
        });
        let all = get_all_ingredients(&loaded, &results).unwrap();
        // results order, but surface before interior
        let keys: Vec<&str> = all.iter().map(|ingredient| ingredient.key).collect();
        assert_eq!(keys, ["b", "a", "c", "d"]);
        assert_eq!(all[0].recipe_data, &json!({"name": "B"}));
        assert_eq!(all[2].results, &json!({"results": [4]}));

        // no ingredients at all is fine
        let empty = json!({"cytoplasme": {"ingredients": {}}});
        assert!(get_all_ingredients(&loaded, &empty).unwrap().is_empty());
        assert!(get_all_ingredients(&loaded, &json!({})).unwrap().is_empty());
        // ingredients the recipe does not know are not
        for results in [
            json!({"cytoplasme": {"ingredients": {"x": {}}}}),
            json!({"compartments": {"cell": {"surface": {"ingredients": {"d": {}}}}}}),
            json!({"compartments": {"other": {"interior": {"ingredients": {"d": {}}}}}}),
            json!({"cytoplasme": {}}),
            json!([1, 2]),
        ] {
            assert!(get_all_ingredients(&loaded, &results).is_err(), "{results}");
        }
    }

    #[test]
    fn rejects_what_is_not_an_original_format_recipe() {
        let message = |recipe: Value| load_recipe(&file(&recipe), &[]).unwrap_err().to_string();
        assert!(message(json!([1])).contains("not a JSON object"));
        assert!(message(json!({"options": {"boundingBox": []}})).contains("no 'recipe'"));
        // a results file passed as the recipe (upstream's test_input_file_error)
        assert!(message(json!({"recipe": {}, "cytoplasme": {}})).contains("boundingBox"));
        let new_format = json!({
            "name": "one_sphere", "format_version": "2.0", "recipe": {},
            "bounding_box": [[0, 0, 0], [20, 20, 20]],
            "objects": {}, "composition": {},
        });
        assert!(message(new_format).contains("newer cellPACK recipe format"));
        let mut merged = recipe();
        merged["compartments"]["include"] = json!([{"from": "other.json"}]);
        let error = load_recipe(&file(&merged), &includes()).unwrap_err();
        assert!(error.to_string().contains("compartments.include"));
        let mut no_ingredients = recipe();
        no_ingredients["cytoplasme"] = json!({});
        assert!(message(no_ingredients).contains("no 'ingredients'"));
        assert!(load_recipe(&InputFileData::new("{oops").unwrap(), &[]).is_err());
    }
}
