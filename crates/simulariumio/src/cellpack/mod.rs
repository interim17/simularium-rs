//! Converter for [cellPACK](https://cellpack.org) packing results
//! (Python: the `simulariumio.cellpack` package).
//!
//! cellPACK fills a volume with "ingredients" (proteins, vesicles, fibers).
//! A packing is described by two JSON files:
//!
//! - the **recipe**: the bounding box and, per ingredient, its properties
//!   (name, color, mesh or PDB structure, kind of ingredient);
//! - the **results**: per ingredient, where each copy was placed and how it
//!   is turned (a quaternion or a matrix), or the points of each fiber.
//!
//! The result is a trajectory with a single frame.
//!
//! ## Which recipes are supported
//!
//! Python reads the recipe with `RecipeLoader` of the `cellpack` package
//! (version 1.0.3, the one upstream requires). The part of it the converter
//! uses is ported in `recipe_loader.rs`, and reads what that version reads:
//! **recipes in the original format**, with `options.boundingBox` and
//! ingredients under `cytoplasme.ingredients` and/or
//! `compartments.<name>.surface|interior.ingredients` (the format of the
//! cellPACK 1.x database, whatever its `recipe.version`).
//!
//! Not supported, with an error that says so:
//!
//! - **Recipes in the newer format** (`format_version`, `objects`,
//!   `composition`, `bounding_box`). `cellpack` 1.0.3 cannot read them
//!   either: upstream's converter crashes on them.
//! - **`compartments.include`** (a list of other recipe files to merge in).
//!   Upstream crashes on it too.
//! - **Downloading.** An ingredient can be a reference to another file
//!   (`{"include": "snake.json"}`), which `cellpack` downloads from the
//!   cellPACK database on GitHub or takes from its cache folder. This crate
//!   never touches the network or the disk: pass those files in
//!   [`CellpackData::include_files`]. A missing one is an error that names
//!   the file. The recipe's `recipe.paths` (alternative download locations)
//!   are ignored for the same reason.
//!
//! ## Deliberate differences from the Python converter
//!
//! - Included ingredient files are passed in, see above.
//! - Where an ingredient property is JSON `null`, Python often crashes
//!   (`"pdb": null` with the PDB geometry type, `"meshFile": null` with OBJ,
//!   `"color": null`). Here `null` means the same as leaving the key out: no
//!   PDB name, no mesh, no color. Likewise an ingredient without a `Type`
//!   is drawn as a sphere, and one without placements and without `nbCurve`
//!   is skipped.
//! - Other malformed input is an error instead of a crash: positions or
//!   rotations that are not numbers, a rotation matrix that is a mirror
//!   image, a quaternion of length zero, an ingredient in the results that
//!   the recipe does not have.
//! - Rotation maths is written out by hand (shared with the MCell
//!   converter, `src/mcell/rotation.rs`). For quaternions the angles are
//!   identical to scipy's; for a rotation given as a matrix that is not
//!   exactly a rotation matrix (e.g. written with 7 decimals) they can
//!   differ around the 15th digit.
//!
//! Upstream quirks that were kept so the output matches:
//!
//! - a scale factor given in the metadata is multiplied by 0.1;
//! - the camera is always replaced: at `(10, 0, z)` looking at
//!   `(10, 0, 0)`, with `z` the unscaled depth of the bounding box if that
//!   is more than 10, else 100;
//! - once an ingredient has a `coordsystem`, the ingredients after it that
//!   have none inherit it instead of the `handedness` setting;
//! - with the OBJ geometry type but no `geometry_url`, every mesh gets the
//!   URL of the default *folder*, without a file name;
//! - an ingredient that is renamed by the display data is listed in the
//!   display data under both its old and its new name;
//! - radii come from the *results* file (`radii`, else
//!   `encapsulatingRadius`, else 10), not from the recipe.

mod cellpack_converter;
mod cellpack_data;
mod fiber_center;
mod recipe_loader;

pub use cellpack_converter::CellpackConverter;
pub use cellpack_data::{CellpackData, HandType};
