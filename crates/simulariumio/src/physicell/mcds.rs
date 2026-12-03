//! Reads one PhysiCell output snapshot: a MultiCellDS XML file plus the
//! `.mat` file with the cell data that it points to.
//!
//! Python: `physicell/dep/pyMCDS.py` (vendored from PhysiCell-Tools), of
//! which this ports only what the converter uses: the spatial unit name and
//! four per-cell variables. The XML has this shape (abridged):
//!
//! ```xml
//! <MultiCellDS>
//!   <microenvironment><domain>
//!     <mesh units="micron"> ... </mesh>
//!   </domain></microenvironment>
//!   <cellular_information><cell_populations><cell_population><custom>
//!     <simplified_data source="PhysiCell">
//!       <labels>
//!         <label index="0" size="1">ID</label>
//!         <label index="1" size="3">position</label>
//!         <label index="4" size="1">total_volume</label>
//!         ...
//!       </labels>
//!       <filename>output00000001_cells_physicell.mat</filename>
//!     </simplified_data>
//!   </custom></cell_population></cell_populations></cellular_information>
//! </MultiCellDS>
//! ```
//!
//! The `.mat` file holds one matrix named `cells` with a **column per cell**
//! and a row per variable; the labels name the rows, in order (a label of
//! size 3 names three rows).

use super::LoadResult;
use super::mat_file::read_matrix;
use roxmltree::{Document, Node};
use std::collections::HashMap;

/// The parts of one snapshot that the converter needs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Snapshot {
    /// The `units` attribute of the mesh, e.g. `"micron"`, if there is one.
    pub spatial_units: Option<String>,
    /// One entry per cell, in the file's order.
    pub cells: Vec<Cell>,
}

/// One cell (one column of the `cells` matrix; one row of Python's DataFrame).
/// Type and phase stay `f64` as stored; the converter turns them into
/// integers when it uses them, as Python does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cell {
    pub position: [f64; 3],
    pub total_volume: f64,
    pub cell_type: f64,
    pub current_phase: f64,
}

/// Reads a snapshot from the text of its XML file. `find_file` looks up the
/// contents of another file of the output directory by name; it replaces
/// Python's opening `output_path / filename`.
///
/// `impl Fn(&str) -> Option<&'a [u8]>` accepts any closure with that
/// signature, without the cost of a boxed callback.
pub(crate) fn read_snapshot<'a>(
    xml: &str,
    find_file: impl Fn(&str) -> Option<&'a [u8]>,
) -> LoadResult<Snapshot> {
    let document = Document::parse(xml).map_err(|error| format!("invalid XML: {error}"))?;
    let root = document.root_element();

    let mesh = descend(root, &["microenvironment", "domain", "mesh"])?;
    let spatial_units = mesh.attribute("units").map(str::to_string);

    // In order to get to the cell data we have to pass through a few levels.
    let custom = descend(
        root,
        &[
            "cellular_information",
            "cell_populations",
            "cell_population",
            "custom",
        ],
    )?;
    // There are two data sets; we want the PhysiCell one, there is more of it.
    let cell_node = custom
        .children()
        .find(|node| {
            node.has_tag_name("simplified_data") && node.attribute("source") == Some("PhysiCell")
        })
        .ok_or("no <simplified_data source=\"PhysiCell\"> element found")?;

    let labels = read_labels(child(cell_node, "labels")?)?;
    let file_name = child(cell_node, "filename")?.text().unwrap_or("").trim();
    let mat_bytes = find_file(file_name)
        .ok_or_else(|| format!("the file '{file_name}' that it refers to was not provided"))?;
    let matrix =
        read_matrix(mat_bytes, "cells").map_err(|error| format!("{file_name}: {error}"))?;
    if labels.len() > matrix.rows {
        return Err(format!(
            "{file_name}: the XML file names {} cell variables \
             but the 'cells' matrix has only {} rows",
            labels.len(),
            matrix.rows
        ));
    }

    // label -> row of the matrix. If a label is repeated the last one wins,
    // like assigning to the same dict key twice.
    let rows_by_label: HashMap<&str, usize> = labels
        .iter()
        .enumerate()
        .map(|(row, label)| (label.as_str(), row))
        .collect();
    let variable = |label: &str| -> LoadResult<Vec<f64>> {
        rows_by_label
            .get(label)
            .map(|row| matrix.row(*row))
            .ok_or_else(|| format!("the cell data has no variable '{label}'"))
    };
    let x = variable("position_x")?;
    let y = variable("position_y")?;
    let z = variable("position_z")?;
    let total_volume = variable("total_volume")?;
    let cell_type = variable("cell_type")?;
    let current_phase = variable("current_phase")?;
    // Every row has `matrix.cols` values, so indexing by `i` stays in range.
    let cells = (0..matrix.cols)
        .map(|i| Cell {
            position: [x[i], y[i], z[i]],
            total_volume: total_volume[i],
            cell_type: cell_type[i],
            current_phase: current_phase[i],
        })
        .collect();
    Ok(Snapshot {
        spatial_units,
        cells,
    })
}

/// The first child element with the given tag name
/// (Python: `node.find(name)`, where a miss surfaces as an `AttributeError`).
///
/// A `Node<'a, 'input>` borrows from the parsed document (`'a`), which in
/// turn borrows from the XML text (`'input`); returning a node with the same
/// lifetimes tells the compiler the child lives as long as its parent.
fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> LoadResult<Node<'a, 'input>> {
    node.children()
        .find(|candidate| candidate.has_tag_name(name))
        .ok_or_else(|| format!("no <{name}> element found in <{}>", node.tag_name().name()))
}

/// Follows a path of child elements down from `node`.
fn descend<'a, 'input>(mut node: Node<'a, 'input>, path: &[&str]) -> LoadResult<Node<'a, 'input>> {
    for name in path {
        node = child(node, name)?;
    }
    Ok(node)
}

/// Expands the `<label>` elements into one name per matrix row.
///
/// A label of size 1 names one row. A larger one names `size` rows:
/// `position` of size 3 becomes `position_x`, `position_y`, `position_z`
/// (likewise for the other vector quantities below), anything else gets
/// numbers: `_0`, `_1`, ...
fn read_labels(labels_node: Node) -> LoadResult<Vec<String>> {
    const VECTOR_LABELS: [&str; 5] = [
        "position",
        "orientation",
        "velocity",
        "migration_bias_direction",
        "motility_vector",
    ];
    let mut labels = Vec::new();
    for label in labels_node
        .children()
        .filter(|node| node.has_tag_name("label"))
    {
        // spaces would be awkward in names: "total volume" -> "total_volume"
        let name = label
            .text()
            .ok_or("a <label> has no text")?
            .replace(' ', "_");
        let size: i64 = label
            .attribute("size")
            .and_then(|size| size.trim().parse().ok())
            .ok_or_else(|| format!("the label '{name}' has no valid size"))?;
        if size <= 1 {
            labels.push(name);
        } else if size == 3 && VECTOR_LABELS.contains(&name.as_str()) {
            for axis in ["x", "y", "z"] {
                labels.push(format!("{name}_{axis}"));
            }
        } else if size > 100 {
            // pyMCDS prepares 100 numbered suffixes and fails beyond them
            return Err(format!(
                "the label '{name}' has size {size}, more than the 100 supported"
            ));
        } else {
            for index in 0..size {
                labels.push(format!("{name}_{index}"));
            }
        }
    }
    Ok(labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(labels: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?><MultiCellDS><microenvironment><domain>\
             <mesh units=\"micron\"/></domain></microenvironment>\
             <cellular_information><cell_populations><cell_population><custom>\
             <simplified_data source=\"BioFVM\"><filename>other.mat</filename></simplified_data>\
             <simplified_data source=\"PhysiCell\"><labels>{labels}</labels>\
             <filename>cells.mat</filename></simplified_data>\
             </custom></cell_population></cell_populations></cellular_information></MultiCellDS>"
        )
    }

    /// A Level 4 `.mat` file with a `cells` matrix (values given row by row).
    fn mat(rows: &[&[f64]]) -> Vec<u8> {
        let cols = rows.first().map_or(0, |row| row.len());
        let mut bytes = Vec::new();
        for header_value in [0, rows.len() as u32, cols as u32, 0, 5] {
            bytes.extend_from_slice(&header_value.to_le_bytes());
        }
        bytes.extend_from_slice(b"cells");
        for col in 0..cols {
            for row in rows {
                bytes.extend_from_slice(&row[col].to_le_bytes());
            }
        }
        bytes
    }

    const LABELS: &str = "<label index=\"0\" size=\"1\">ID</label>\
        <label index=\"1\" size=\"3\">position</label>\
        <label index=\"4\" size=\"1\">total volume</label>\
        <label index=\"5\" size=\"1\">cell_type</label>\
        <label index=\"6\" size=\"1\">current_phase</label>\
        <label index=\"7\" size=\"2\">pair</label>\
        <label index=\"9\" size=\"3\">motility_bias_direction</label>";

    #[test]
    fn labels_name_the_rows() {
        let xml = document(LABELS);
        let parsed = Document::parse(&xml).unwrap();
        let labels_node = parsed
            .descendants()
            .find(|node| node.has_tag_name("labels"))
            .unwrap();
        assert_eq!(
            read_labels(labels_node).unwrap(),
            [
                "ID",
                "position_x",
                "position_y",
                "position_z",
                "total_volume",
                "cell_type",
                "current_phase",
                "pair_0",
                "pair_1",
                // not one of the vector labels pyMCDS knows, so it is numbered
                "motility_bias_direction_0",
                "motility_bias_direction_1",
                "motility_bias_direction_2",
            ]
        );
    }

    #[test]
    fn reads_cells_from_the_referenced_file() {
        let cells = mat(&[
            &[0.0, 1.0],
            &[10.0, 20.0],
            &[11.0, 21.0],
            &[12.0, 22.0],
            &[100.0, 200.0],
            &[1.0, 2.0],
            &[4.0, 5.0],
            &[0.0, 0.0],
            &[0.0, 0.0],
            &[0.0, 0.0],
            &[0.0, 0.0],
            &[0.0, 0.0],
        ]);
        let find = |name: &str| (name == "cells.mat").then_some(cells.as_slice());
        let snapshot = read_snapshot(&document(LABELS), find).unwrap();
        assert_eq!(snapshot.spatial_units.as_deref(), Some("micron"));
        assert_eq!(
            snapshot.cells,
            [
                Cell {
                    position: [10.0, 11.0, 12.0],
                    total_volume: 100.0,
                    cell_type: 1.0,
                    current_phase: 4.0
                },
                Cell {
                    position: [20.0, 21.0, 22.0],
                    total_volume: 200.0,
                    cell_type: 2.0,
                    current_phase: 5.0
                },
            ]
        );
    }

    #[test]
    fn problems_are_errors() {
        let cells = mat(&[&[0.0], &[1.0], &[2.0], &[3.0], &[4.0], &[5.0], &[6.0]]);
        let find = |name: &str| (name == "cells.mat").then_some(cells.as_slice());
        let failure = |xml: &str| read_snapshot(xml, find).unwrap_err();

        assert!(failure("<MultiCellDS>").contains("invalid XML"));
        assert!(failure("<MultiCellDS/>").contains("<microenvironment>"));
        // more labels than rows in the matrix
        assert!(failure(&document(LABELS)).contains("only 7 rows"));
        // a variable the converter needs is not there
        let short = "<label size=\"1\">ID</label><label size=\"3\">position</label>";
        assert!(failure(&document(short)).contains("no variable 'total_volume'"));
        assert!(failure(&document("<label>ID</label>")).contains("size"));
        assert!(failure(&document("<label size=\"500\">many</label>")).contains("100"));
        assert!(failure(&document(LABELS).replace("PhysiCell", "Other")).contains("PhysiCell"));
        // the .mat file is missing or broken
        let error = read_snapshot(&document(short), |_| None).unwrap_err();
        assert!(error.contains("'cells.mat'"), "{error}");
        let error = read_snapshot(&document(short), |_| Some(&cells[..30])).unwrap_err();
        assert!(error.contains("truncated"), "{error}");
    }
}
