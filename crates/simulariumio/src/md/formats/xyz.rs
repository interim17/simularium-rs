//! The XYZ trajectory format (MDAnalysis: `topology/XYZParser.py` and
//! `coordinates/XYZ.py`).
//!
//! ```text
//! 3                          number of atoms
//!  frame 0                   a comment line, ignored
//! type_27  42.5  -22.6  61.2 name x y z
//! type_27  0     0      0
//! H        -50.8 77.5   15.7
//! 3                          the next frame: same layout, same atom count
//!  frame 100
//! ...
//! ```
//!
//! As in MDAnalysis, the atom count and the names are taken from the first
//! frame only, and every frame is assumed to be `count + 2` lines long.

use super::{Atom, Frame, Structure, parse_coordinate};
use crate::error::{Result, SimulariumError};

/// The comment line and the atom count line that precede each frame's atoms.
const HEADER_LINES: usize = 2;

/// Parses a whole XYZ file.
pub(crate) fn parse(text: &str) -> Result<Structure> {
    let lines: Vec<&str> = text.lines().collect();
    let n_atoms: usize = lines
        .first()
        .and_then(|line| line.trim().parse().ok())
        .ok_or_else(|| {
            SimulariumError::input("XYZ data should start with a line holding the number of atoms")
        })?;
    // `saturating_add` stops at the largest number instead of overflowing
    // (which would panic) if the file claims an absurd atom count.
    let lines_per_frame = n_atoms.saturating_add(HEADER_LINES);
    // MDAnalysis counts its attempts to read a line, including the one that
    // hits the end of the file: hence the `+ 1`. The effect is that a file
    // missing the last line of its last frame still counts that frame (and
    // then fails to read it, here with an error).
    let n_frames = (lines.len() + 1) / lines_per_frame;
    if n_frames == 0 {
        return Err(SimulariumError::input(format!(
            "XYZ data announces {n_atoms} atoms but ends before listing them"
        )));
    }

    let mut frames: Vec<Frame> = Vec::with_capacity(n_frames);
    for frame_index in 0..n_frames {
        let first_line = frame_index * lines_per_frame + HEADER_LINES;
        let mut frame = Frame::with_capacity(n_atoms);
        for atom_index in 0..n_atoms {
            let line_number = first_line + atom_index;
            // `get` returns `None` past the end instead of panicking like `[i]`.
            let line = lines.get(line_number).copied().unwrap_or("");
            // columns 1 to 3, skipping the name in column 0
            let mut columns = line.split_whitespace().skip(1).map(parse_coordinate);
            // `next()` gives `Option<Option<f32>>`: is there a column, and is
            // it a number? The pattern accepts only "yes" three times.
            let (Some(Some(x)), Some(Some(y)), Some(Some(z))) =
                (columns.next(), columns.next(), columns.next())
            else {
                return Err(SimulariumError::input(format!(
                    "XYZ data line {}: expected an atom name and 3 coordinates, found '{line}'",
                    line_number + 1
                )));
            };
            frame.push([x, y, z]);
        }
        frames.push(frame);
    }

    // The coordinate loop above has already checked that the first frame's
    // lines exist and have a first column, so `unwrap_or` never triggers.
    let atoms = (0..n_atoms)
        .map(|atom_index| Atom {
            id: atom_index as i64 + 1,
            name: lines
                .get(HEADER_LINES + atom_index)
                .and_then(|line| line.split_whitespace().next())
                .unwrap_or("")
                .to_string(),
            residue_name: String::new(),
            residue_index: 0,
            element: String::new(),
        })
        .collect();
    Ok(Structure {
        atoms,
        bonds: Vec::new(),
        frames,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO_FRAMES: &str =
        "2\n first\nA 1 2 3\nB\t4.5\t-5e0\t6 extra\n2\n second\nX 7 8 9\nY 0 0 0";

    #[test]
    fn reads_names_from_the_first_frame_and_all_positions() {
        let structure = parse(TWO_FRAMES).unwrap();
        let names: Vec<&str> = structure.atoms.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["A", "B"]);
        assert_eq!(structure.atoms[1].id, 2);
        assert_eq!(
            structure.frames,
            vec![
                vec![[1.0, 2.0, 3.0], [4.5, -5.0, 6.0]],
                vec![[7.0, 8.0, 9.0], [0.0, 0.0, 0.0]]
            ]
        );
        assert!(structure.bonds.is_empty());
    }

    #[test]
    fn trailing_blank_lines_are_not_a_frame() {
        let text = format!("{TWO_FRAMES}\n\n\n");
        assert_eq!(parse(&text).unwrap().frames.len(), 2);
    }

    #[test]
    fn malformed_files_are_errors() {
        for text in [
            "",
            "three\n\nA 1 2 3\n",
            "2\n\nA 1 2 3\n",      // ends early
            "1\n\nA 1 2\n",        // missing coordinate
            "1\n\nA 1 2 x\n",      // not a number
            "1\n\nA 1 2 3\n1\n\n", // second frame cut short
            "-1\n\n",
        ] {
            assert!(
                matches!(parse(text), Err(SimulariumError::InputData(_))),
                "{text:?}"
            );
        }
    }
}
