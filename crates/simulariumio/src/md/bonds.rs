//! Guessing bonds from distances (MDAnalysis 2.9.0:
//! `DefaultGuesser.guess_bonds`, what `Universe(..., guess_bonds=True)` runs).
//!
//! Two atoms are bonded if they are closer than `fudge_factor` times the sum
//! of their van der Waals radii, and further apart than `lower_bound` (atoms
//! almost on top of each other are taken for duplicates, not for a bond).
//! It is the algorithm the VMD viewer uses.

use super::elements::{guess_atom_element, vdw_radius};
use super::formats::{Atom, Frame};
use crate::error::{Result, SimulariumError};
use indexmap::IndexMap;
use std::collections::HashMap;

/// Settings for guessing bonds; the defaults are MDAnalysis's.
#[derive(Debug, Clone, PartialEq)]
pub struct BondGuessing {
    /// Van der Waals radii by atom type, added to (and overriding) the
    /// built-in table. The built-in table knows about 50 elements by their
    /// upper-case symbol; any other atom type needs a radius here, or
    /// guessing fails. Keys are case-sensitive.
    pub vdwradii: IndexMap<String, f64>,
    /// The fraction of the summed radii within which two atoms are bonded.
    /// Default: 0.55.
    pub fudge_factor: f64,
    /// The minimum length of a bond. Default: 0.1.
    pub lower_bound: f64,
}

impl Default for BondGuessing {
    fn default() -> Self {
        Self {
            vdwradii: IndexMap::new(),
            fudge_factor: 0.55,
            lower_bound: 0.1,
        }
    }
}

/// The type MDAnalysis gives each atom for looking up its radius: the
/// element column of the file if any atom has one (taken as written, even
/// where it is blank), else the element guessed from the atom name.
fn atom_types(atoms: &[Atom]) -> Vec<String> {
    let has_element_column = atoms.iter().any(|atom| !atom.element.is_empty());
    atoms
        .iter()
        .map(|atom| {
            if has_element_column {
                atom.element.clone()
            } else {
                guess_atom_element(&atom.name)
            }
        })
        .collect()
}

/// Guesses the bonds between `atoms` at the given positions. Returns pairs
/// of atom indexes, smaller index first, sorted.
pub(crate) fn guess_bonds(
    atoms: &[Atom],
    positions: &Frame,
    settings: &BondGuessing,
) -> Result<Vec<(usize, usize)>> {
    let types = atom_types(atoms);
    // every atom's radius, or the list of types that have none
    let mut radii = Vec::with_capacity(atoms.len());
    let mut unknown_types: Vec<&str> = Vec::new();
    for atom_type in &types {
        let radius = settings
            .vdwradii
            .get(atom_type)
            .copied()
            .or_else(|| vdw_radius(atom_type));
        match radius {
            Some(radius) => radii.push(radius),
            None if unknown_types.contains(&atom_type.as_str()) => {}
            None => unknown_types.push(atom_type),
        }
    }
    if !unknown_types.is_empty() {
        return Err(SimulariumError::data(format!(
            "cannot guess bonds without van der Waals radii for the atom types: {}. \
             These can be defined with the option 'vdwradii'",
            unknown_types.join(", ")
        )));
    }

    // No bond can be longer than twice the largest radius...
    let max_cutoff = 2.0 * radii.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if max_cutoff.is_nan() || max_cutoff <= 0.0 {
        return Ok(Vec::new());
    }
    // ...so instead of measuring every atom against every other (hopeless
    // for 100,000 atoms), sort the atoms into a grid of cubes of that size:
    // an atom's partners can only be in its own cube or the 26 around it.
    let cell_of =
        |position: &[f32; 3]| position.map(|value| (f64::from(value) / max_cutoff).floor() as i64);
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for (index, position) in positions.iter().enumerate().take(atoms.len()) {
        // `entry(...).or_default()` gets the cube's list, creating it if new
        grid.entry(cell_of(position)).or_default().push(index);
    }

    let mut bonds = Vec::new();
    for (i, position) in positions.iter().enumerate().take(atoms.len()) {
        let [cx, cy, cz] = cell_of(position);
        for (dx, dy, dz) in neighbour_offsets() {
            let cell = [
                cx.saturating_add(dx),
                cy.saturating_add(dy),
                cz.saturating_add(dz),
            ];
            let Some(candidates) = grid.get(&cell) else {
                continue;
            };
            // `j > i` so each pair is looked at once
            for &j in candidates.iter().filter(|&&j| j > i) {
                let other = &positions[j];
                let distance = (0..3)
                    .map(|axis| (f64::from(position[axis]) - f64::from(other[axis])).powi(2))
                    .sum::<f64>()
                    .sqrt();
                if distance > settings.lower_bound
                    && distance <= max_cutoff
                    && distance < (radii[i] + radii[j]) * settings.fudge_factor
                {
                    bonds.push((i, j));
                }
            }
        }
    }
    bonds.sort_unstable();
    // Cubes at the far edge of the number range can be visited twice.
    bonds.dedup();
    Ok(bonds)
}

/// The 27 combinations of -1, 0, 1 along x, y and z.
fn neighbour_offsets() -> impl Iterator<Item = (i64, i64, i64)> {
    // `move` makes each inner closure take its own copy of dx (and dy);
    // without it they would borrow variables that are gone by the time the
    // iterator is used.
    (-1..=1).flat_map(|dx| (-1..=1).flat_map(move |dy| (-1..=1).map(move |dz| (dx, dy, dz))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atoms(names: &[&str]) -> Vec<Atom> {
        names
            .iter()
            .enumerate()
            .map(|(index, name)| Atom {
                id: index as i64 + 1,
                name: name.to_string(),
                residue_name: String::new(),
                residue_index: 0,
                element: String::new(),
            })
            .collect()
    }

    #[test]
    fn bonds_atoms_within_reach() {
        // water: O-H is 0.96 A, bonded if < 0.55 * (1.52 + 1.1) = 1.441;
        // H-H is 1.5 A, not bonded as 0.55 * 2.2 = 1.21. A far O bonds nothing.
        let atoms = atoms(&["OW", "HW1", "HW2", "O"]);
        let positions = vec![
            [0.0, 0.0, 0.0],
            [0.96, 0.0, 0.0],
            [-0.24, 0.93, 0.0],
            [50.0, -50.0, 50.0],
        ];
        let bonds = guess_bonds(&atoms, &positions, &BondGuessing::default()).unwrap();
        assert_eq!(bonds, [(0, 1), (0, 2)]);
        // a larger fudge factor also bonds the hydrogens
        let generous = BondGuessing {
            fudge_factor: 0.9,
            ..BondGuessing::default()
        };
        assert_eq!(
            guess_bonds(&atoms, &positions, &generous).unwrap(),
            [(0, 1), (0, 2), (1, 2)]
        );
    }

    #[test]
    fn overlapping_atoms_are_not_bonded() {
        let atoms = atoms(&["C", "C"]);
        let positions = vec![[1.0, 1.0, 1.0], [1.05, 1.0, 1.0]];
        let bonds = guess_bonds(&atoms, &positions, &BondGuessing::default()).unwrap();
        assert!(bonds.is_empty());
    }

    #[test]
    fn bonds_across_grid_cells_are_found() {
        // radius 1.7 -> cubes of 3.4: the atoms sit either side of a boundary
        let atoms = atoms(&["C", "C", "C"]);
        let positions = vec![[3.3, 0.0, 0.0], [3.5, 0.0, 0.0], [-0.2, 0.1, -0.1]];
        // also across zero, where the cube index goes negative
        let bonds = guess_bonds(&atoms, &positions, &BondGuessing::default()).unwrap();
        assert_eq!(bonds, [(0, 1)]);
        let positions = vec![[0.5, 0.0, 0.0], [9.0, 9.0, 9.0], [-0.5, 0.1, -0.1]];
        let bonds = guess_bonds(&atoms, &positions, &BondGuessing::default()).unwrap();
        assert_eq!(bonds, [(0, 2)]);
    }

    #[test]
    fn unknown_types_need_a_radius() {
        let atoms = atoms(&["type_27", "type_27", "H"]);
        let positions = vec![[0.0; 3], [1.0, 0.0, 0.0], [50.0, 0.0, 0.0]];
        let error = guess_bonds(&atoms, &positions, &BondGuessing::default()).unwrap_err();
        assert!(error.to_string().contains("types: T."), "{error}");

        let mut settings = BondGuessing::default();
        settings.vdwradii.insert("T".to_string(), 90.0);
        // 0.55 * (90 + 1.1) = 50.1: the hydrogen is bonded to both others
        assert_eq!(
            guess_bonds(&atoms, &positions, &settings).unwrap(),
            [(0, 1), (0, 2), (1, 2)]
        );
    }

    #[test]
    fn the_element_column_wins_over_the_name() {
        let mut atoms = atoms(&["X1", "X2"]);
        atoms[0].element = "C".to_string();
        let positions = vec![[0.0; 3], [1.5, 0.0, 0.0]];
        // the second atom's blank element has no radius
        assert!(guess_bonds(&atoms, &positions, &BondGuessing::default()).is_err());
        atoms[1].element = "C".to_string();
        assert_eq!(
            guess_bonds(&atoms, &positions, &BondGuessing::default()).unwrap(),
            [(0, 1)]
        );
    }

    #[test]
    fn nothing_to_bond() {
        assert!(
            guess_bonds(&[], &Vec::new(), &BondGuessing::default())
                .unwrap()
                .is_empty()
        );
    }
}
