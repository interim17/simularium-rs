//! The PDB format (MDAnalysis: `topology/PDBParser.py` and
//! `coordinates/PDB.py`).
//!
//! PDB is a fixed-column format: what a value means is decided by the
//! character positions it occupies, not by spaces between values.
//!
//! ```text
//! ATOM      2  COM gag    0      126.490  68.071  40.818     0     0CL
//! 0     6    12  17  22 26    30      38      46      54    60    66        76
//! |rec  |serial|name|res|resid|   x   |   y   |   z   |                segid |element
//! ```
//!
//! MDAnalysis reads such a file in three independent passes, each with its
//! own idea of which lines count. The three functions below mirror them, so
//! that odd files are understood (or rejected) the same way:
//!
//! 1. [`parse_atoms`]: the atoms, from `ATOM` / `HETATM` lines up to the
//!    first line starting with `END` (so: the first model);
//! 2. [`parse_bonds`]: bonds, from `CONECT` lines anywhere in the file;
//! 3. [`parse_frames`]: positions, one frame per `MODEL` block.

use super::{Atom, Frame, Structure, parse_coordinate};
use crate::error::{Result, SimulariumError};
use std::collections::{BTreeSet, HashMap};

/// Parses a whole PDB file.
pub(crate) fn parse(text: &str) -> Result<Structure> {
    let lines: Vec<&str> = text.lines().collect();
    let (atoms, serials_are_reliable) = parse_atoms(&lines);
    let bonds = if serials_are_reliable {
        parse_bonds(&lines, &atoms)?
    } else {
        Vec::new()
    };
    let frames = parse_frames(&lines, atoms.len())?;
    Ok(Structure {
        atoms,
        bonds,
        frames,
    })
}

/// Python's `line[start:end]`: the characters in columns `start` up to (not
/// including) `end`, or fewer if the line is shorter. Never panics.
///
/// Rust strings are indexed by *byte*, and slicing in the middle of a
/// multi-byte character panics, so lines with non-ASCII characters take the
/// slower path that counts characters.
fn columns(line: &str, start: usize, end: usize) -> &str {
    if line.is_ascii() {
        let end = end.min(line.len());
        return &line[start.min(end)..end];
    }
    let byte_offset = |column: usize| {
        line.char_indices()
            .nth(column)
            .map_or(line.len(), |(offset, _)| offset)
    };
    &line[byte_offset(start)..byte_offset(end.max(start))]
}

/// Decodes a serial number written in "hybrid-36", the convention for PDB
/// files with more than 99999 atoms: `A0000` follows `99999`, with letters
/// as extra digits (MDAnalysis: `hy36decode`). `None` if `text` is not that.
fn hybrid36_decode(text: &str) -> Option<i64> {
    const WIDTH: u32 = 5;
    let first = text.chars().next()?;
    if text.chars().count() != WIDTH as usize || !first.is_ascii_alphabetic() {
        return None;
    }
    // All "digits" must have the case of the first one.
    let mut value: i64 = 0;
    for c in text.chars() {
        let same_case = c.is_ascii_digit() || c.is_ascii_uppercase() == first.is_ascii_uppercase();
        // `to_digit(36)` reads 0-9 and a-z / A-Z as the values 0 to 35.
        let digit = c.to_digit(36).filter(|_| c.is_ascii() && same_case)?;
        value = value * 36 + i64::from(digit);
    }
    let offset = 36_i64.pow(WIDTH - 1);
    Some(if first.is_ascii_uppercase() {
        value - 10 * offset + 10_i64.pow(WIDTH)
    } else {
        value + 16 * offset + 10_i64.pow(WIDTH)
    })
}

/// Pass 1: the atoms. Also says whether the serial numbers could all be
/// read; if not, bonds (which refer to atoms by serial) cannot be trusted.
fn parse_atoms(lines: &[&str]) -> (Vec<Atom>, bool) {
    let mut atoms: Vec<Atom> = Vec::new();
    // per atom, what makes two neighbouring atoms part of the same residue
    let mut residue_keys: Vec<(i64, String, String)> = Vec::new();
    let mut chain_ids: Vec<String> = Vec::new();
    let mut segment_ids: Vec<String> = Vec::new();
    let mut serials_are_reliable = true;
    // Serials that overflowed their 5 columns ("*****") are numbered from here.
    let mut next_wrapped_serial = 100_000;
    let mut previous_residue_id = 0;

    for line in lines {
        // MDAnalysis strips the line first, so the columns of an indented
        // line are counted from its first non-blank character.
        let line = line.trim();
        if line.starts_with("END") {
            break;
        }
        if !(line.starts_with("ATOM") || line.starts_with("HETATM")) {
            continue;
        }
        let serial_text = columns(line, 6, 11);
        let id = serial_text
            .trim()
            .parse::<i64>()
            .ok()
            .or_else(|| hybrid36_decode(serial_text))
            .unwrap_or_else(|| {
                serials_are_reliable = false;
                next_wrapped_serial += 1;
                next_wrapped_serial - 1
            });
        // Residue numbers have 4 columns and wrap around after 9999; a big
        // jump backwards means "add another 10000". A missing number is 1.
        let residue_id = match columns(line, 22, 26).trim().parse::<i64>() {
            Ok(mut residue_id) => {
                while residue_id - previous_residue_id < -5000 {
                    residue_id += 10_000;
                }
                previous_residue_id = residue_id;
                residue_id
            }
            Err(_) => 1,
        };
        let residue_name = columns(line, 17, 21).trim().to_string();
        let insertion_code = columns(line, 26, 27).trim().to_string();
        residue_keys.push((residue_id, residue_name.clone(), insertion_code));
        chain_ids.push(columns(line, 21, 22).trim().to_string());
        segment_ids.push(columns(line, 66, 76).trim().to_string());
        atoms.push(Atom {
            id,
            name: columns(line, 12, 16).trim().to_string(),
            residue_name,
            residue_index: 0, // filled in below
            element: columns(line, 76, 78).trim().to_string(),
        });
    }

    // Files without segment IDs are grouped by chain ID instead.
    if segment_ids.iter().all(String::is_empty) {
        segment_ids = chain_ids;
    }
    // A new residue starts wherever the residue number, name, insertion code
    // or segment differs from the previous atom's (MDAnalysis:
    // `change_squash`). Two separate runs of atoms with the same residue
    // number are two residues.
    let mut residue_index = 0;
    for index in 1..atoms.len() {
        if residue_keys[index] != residue_keys[index - 1]
            || segment_ids[index] != segment_ids[index - 1]
        {
            residue_index += 1;
        }
        atoms[index].residue_index = residue_index;
    }
    (atoms, serials_are_reliable)
}

/// Pass 2: the bonds of the `CONECT` records, as sorted pairs of atom
/// indexes. A record lists an atom's serial followed by the serials of the
/// atoms it is bonded to, 5 columns each:
///
/// ```text
/// CONECT    1    2    3
/// ```
fn parse_bonds(lines: &[&str], atoms: &[Atom]) -> Result<Vec<(usize, usize)>> {
    // serial -> index. If a serial occurs twice the later atom wins, as in
    // Python's `dict(...)`.
    let index_of_serial: HashMap<i64, usize> = atoms
        .iter()
        .enumerate()
        .map(|(index, atom)| (atom.id, index))
        .collect();
    // A `BTreeSet` keeps its items unique AND sorted, which is the order
    // MDAnalysis returns bonds in.
    let mut bonds = BTreeSet::new();
    for (line_number, line) in lines.iter().enumerate() {
        if columns(line, 0, 6) != "CONECT" {
            continue;
        }
        let record = line.trim();
        let serial = |start: usize| {
            let text = columns(record, start, start + 5);
            text.trim().parse::<i64>().map_err(|_| {
                SimulariumError::input(format!(
                    "PDB data line {}: '{text}' in a CONECT record is not an atom serial number",
                    line_number + 1
                ))
            })
        };
        let from = serial(6)?;
        let partners_width = record.chars().count().saturating_sub(11);
        let n_partners = partners_width / 5;
        if n_partners == 0 {
            continue; // a record with a single atom bonds nothing
        }
        if partners_width % n_partners != 0 {
            // MDAnalysis calls such a record corrupt (the test is its own,
            // odd as it is) and then ignores ALL bonds in the file.
            return Ok(Vec::new());
        }
        for partner in 0..n_partners {
            let to = serial(11 + partner * 5)?;
            // Serials that match no atom (e.g. of TER records) are skipped.
            if let (Some(&a), Some(&b)) = (index_of_serial.get(&from), index_of_serial.get(&to)) {
                bonds.insert((a.min(b), a.max(b)));
            }
        }
    }
    Ok(bonds.into_iter().collect())
}

/// Pass 3: the positions. Each `MODEL` record starts a frame; a file without
/// any is a single frame.
fn parse_frames(lines: &[&str], n_atoms: usize) -> Result<Vec<Frame>> {
    // Index of the first line of each frame. The frame starts after its
    // MODEL line, or at its CRYST1 line (the simulation box) when every
    // model has its own.
    let mut model_starts: Vec<usize> = Vec::new();
    let mut box_starts: Vec<usize> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if line.starts_with("MODEL") {
            model_starts.push(index + 1);
        } else if line.starts_with("CRYST") {
            box_starts.push(index);
        }
    }
    if model_starts.is_empty() {
        model_starts.push(0);
    }
    let starts: Vec<usize> = if box_starts.len() == model_starts.len() {
        // `zip` pairs the two lists up item by item
        model_starts
            .iter()
            .zip(&box_starts)
            .map(|(model, cryst)| *model.min(cryst))
            .collect()
    } else {
        model_starts
    };

    let mut frames = Vec::with_capacity(starts.len());
    for (frame_index, &start) in starts.iter().enumerate() {
        // a frame runs up to the start of the next one, or the end of the file
        let stop = starts.get(frame_index + 1).copied().unwrap_or(lines.len());
        // `get(a..b)` returns `None` instead of panicking if the range is
        // not valid (a CRYST1 line in an unexpected place can make a > b).
        let frame_lines = lines.get(start..stop).unwrap_or(&[]);
        let mut frame = Frame::new();
        for (offset, line) in frame_lines.iter().enumerate() {
            // Unlike pass 1 this compares the full 6 columns, unstripped.
            if !matches!(columns(line, 0, 6), "ATOM  " | "HETATM") {
                continue;
            }
            let coordinate = |from: usize, to: usize| {
                let text = columns(line, from, to);
                parse_coordinate(text).ok_or_else(|| {
                    SimulariumError::input(format!(
                        "PDB data line {}: '{text}' in columns {} to {to} is not a coordinate",
                        start + offset + 1,
                        from + 1
                    ))
                })
            };
            frame.push([
                coordinate(30, 38)?,
                coordinate(38, 46)?,
                coordinate(46, 54)?,
            ]);
        }
        if frame.len() != n_atoms {
            return Err(SimulariumError::input(format!(
                "PDB data: the number of atoms ({}) in frame {frame_index} differs from the \
                 number of atoms ({n_atoms}) in the first model. Trajectories with varying \
                 numbers of atoms are not supported",
                frame.len()
            )));
        }
        frames.push(frame);
    }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a standard ATOM line from its parts.
    fn atom_line(serial: &str, name: &str, residue: &str, resid: i64, xyz: [f64; 3]) -> String {
        format!(
            "ATOM  {serial:>5} {name:<4} {residue:<4}A{resid:>4}    {:8.3}{:8.3}{:8.3}  1.00  0.00           C  ",
            xyz[0], xyz[1], xyz[2]
        )
    }

    #[test]
    fn slices_columns_like_python() {
        assert_eq!(columns("abcdef", 2, 4), "cd");
        assert_eq!(columns("abc", 2, 10), "c");
        assert_eq!(columns("abc", 5, 10), "");
        assert_eq!(columns("aébcd", 1, 3), "éb");
        assert_eq!(columns("aé", 1, 9), "é");
    }

    #[test]
    fn decodes_hybrid36_serials() {
        assert_eq!(hybrid36_decode("A0000"), Some(100_000));
        assert_eq!(hybrid36_decode("A0001"), Some(100_001));
        assert_eq!(hybrid36_decode("ZZZZZ"), Some(43_770_015));
        assert_eq!(hybrid36_decode("a0000"), Some(43_770_016));
        assert_eq!(hybrid36_decode("12345"), None);
        assert_eq!(hybrid36_decode("*****"), None);
        assert_eq!(hybrid36_decode("A00a0"), None);
        assert_eq!(hybrid36_decode("A0"), None);
    }

    #[test]
    fn reads_atoms_residues_and_positions() {
        let text = [
            "TITLE     test".to_string(),
            "CRYST1  134.02   134.02   134.02   90     90     90      P1".to_string(),
            atom_line("1", "N", "ALA", 1, [1.0, 2.0, 3.0]),
            atom_line("2", "CA", "ALA", 1, [4.0, 5.0, 6.5]),
            atom_line("3", "N", "GLY", 2, [-7.25, 8.0, 9.0]),
            atom_line("4", "N", "GLY", 1, [0.0, 0.0, 0.0]),
            "END".to_string(),
        ]
        .join("\n");
        let structure = parse(&text).unwrap();
        let summary: Vec<(i64, &str, &str, usize, &str)> = structure
            .atoms
            .iter()
            .map(|a| {
                (
                    a.id,
                    a.name.as_str(),
                    a.residue_name.as_str(),
                    a.residue_index,
                    a.element.as_str(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (1, "N", "ALA", 0, "C"),
                (2, "CA", "ALA", 0, "C"),
                (3, "N", "GLY", 1, "C"),
                (4, "N", "GLY", 2, "C"),
            ]
        );
        assert_eq!(structure.frames.len(), 1);
        assert_eq!(structure.frames[0][2], [-7.25, 8.0, 9.0]);
        assert_eq!(structure.frames[0][1], [4.0, 5.0, 6.5]);
    }

    #[test]
    fn models_are_frames_and_the_first_gives_the_atoms() {
        let model = |n: i64, x: f64| {
            [
                format!("MODEL     {n:>4}"),
                atom_line("1", "O", "HOH", 1, [x, 0.0, 0.0]),
                "HETATM    2 ZN    ZN A   2       1.000   1.000   1.000".to_string(),
                "ENDMDL".to_string(),
            ]
            .join("\n")
        };
        let text = format!(
            "{}\n{}\n{}\nEND\n",
            model(1, 1.0),
            model(2, 2.0),
            model(3, 3.0)
        );
        let structure = parse(&text).unwrap();
        assert_eq!(structure.atoms.len(), 2);
        assert_eq!(structure.atoms[1].name, "ZN");
        let xs: Vec<f32> = structure.frames.iter().map(|frame| frame[0][0]).collect();
        assert_eq!(xs, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn conect_records_become_sorted_unique_bonds() {
        let text = [
            atom_line("10", "C1", "LIG", 1, [0.0; 3]),
            atom_line("11", "C2", "LIG", 1, [1.0; 3]),
            atom_line("12", "C3", "LIG", 1, [2.0; 3]),
            "CONECT   12   11".to_string(),
            "CONECT   10   11   12".to_string(),
            "CONECT   11   10   99".to_string(), // 99 is not an atom
            "CONECT   10".to_string(),
        ]
        .join("\n");
        assert_eq!(parse(&text).unwrap().bonds, [(0, 1), (0, 2), (1, 2)]);
    }

    #[test]
    fn unreadable_serials_are_numbered_and_disable_bonds() {
        let text = [
            atom_line("99999", "C1", "LIG", 1, [0.0; 3]),
            atom_line("*****", "C2", "LIG", 1, [1.0; 3]),
            atom_line("*****", "C3", "LIG", 1, [1.0; 3]),
            "CONECT99999100000".to_string(),
        ]
        .join("\n");
        let structure = parse(&text).unwrap();
        let ids: Vec<i64> = structure.atoms.iter().map(|a| a.id).collect();
        assert_eq!(ids, [99_999, 100_000, 100_001]);
        assert!(structure.bonds.is_empty());
    }

    #[test]
    fn residue_numbers_wrap_and_default_to_one() {
        let text = [
            atom_line("1", "C", "LIG", 9999, [0.0; 3]),
            atom_line("2", "C", "LIG", 0, [0.0; 3]),
            "ATOM      3  C   LIG A          0.000   0.000   0.000".to_string(),
        ]
        .join("\n");
        let (atoms, _) = parse_atoms(&text.lines().collect::<Vec<_>>());
        // 9999, then 0 read as 10000, then a missing number read as 1
        let residues: Vec<usize> = atoms.iter().map(|a| a.residue_index).collect();
        assert_eq!(residues, [0, 1, 2]);
    }

    #[test]
    fn malformed_files_are_errors() {
        // a coordinate that is not a number
        let bad_number = "ATOM      1  C   LIG A   1       1.000     abc   1.000";
        // a line too short to hold coordinates
        let short = "ATOM      1  C   LIG A   1";
        // the second model has fewer atoms than the first
        let uneven = format!(
            "MODEL 1\n{a}\n{a}\nENDMDL\nMODEL 2\n{a}\nENDMDL\n",
            a = atom_line("1", "C", "LIG", 1, [0.0; 3])
        );
        let bad_conect = format!(
            "{}\nCONECT    x    1",
            atom_line("1", "C", "LIG", 1, [0.0; 3])
        );
        for text in [bad_number, short, uneven.as_str(), bad_conect.as_str()] {
            assert!(
                matches!(parse(text), Err(SimulariumError::InputData(_))),
                "{text:?}"
            );
        }
        // no atoms at all is a valid, empty structure with one empty frame
        let empty = parse("REMARK nothing here\n").unwrap();
        assert!(empty.atoms.is_empty());
        assert_eq!(empty.frames, vec![Frame::new()]);
    }
}
