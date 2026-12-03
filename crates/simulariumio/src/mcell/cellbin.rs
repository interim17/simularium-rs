//! Parser for MCell's binary `cellbin` visualization files.
//!
//! One file holds one time step. All numbers are little-endian:
//!
//! ```text
//! u32   1                          format version, must be 1
//! then, repeated until the end of the file, one block per molecule type:
//!   u8    length of the type name
//!   bytes the type name (UTF-8)
//!   u8    1 = surface molecules (normals follow), anything else = volume
//!   u32   n = number of position VALUES (3 per molecule)
//!   f32 × n   positions: x y z x y z ...
//!   f32 × n   normals, only for surface molecules: x y z x y z ...
//! ```
//!
//! Python reads this with `array.fromfile`; here a small cursor walks over
//! the bytes. Every read checks that enough bytes are left, so a truncated
//! file gives an error instead of a panic.

use crate::constants::VALUES_PER_3D_POINT;
use crate::error::{Result, SimulariumError};

/// The molecules of one type in one file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MoleculeBlock {
    /// The molecule type name as MCell wrote it.
    pub(crate) type_name: String,
    /// One xyz position per molecule.
    pub(crate) positions: Vec<[f64; 3]>,
    /// For surface molecules: one membrane normal per molecule.
    /// `None` for volume molecules. Kept as 32-bit floats, as in the file:
    /// Python does part of the rotation maths on them at that precision.
    pub(crate) normals: Option<Vec<[f32; 3]>>,
}

/// A read position in a byte slice.
///
/// The lifetime `'a` ties the cursor to the bytes it reads: the cursor only
/// *borrows* them, and the compiler makes sure they outlive it.
struct Cursor<'a> {
    bytes: &'a [u8],
    /// The file name, for error messages.
    file_name: &'a str,
}

impl<'a> Cursor<'a> {
    fn is_at_end(&self) -> bool {
        self.bytes.is_empty()
    }

    fn truncated(&self, what: &str) -> SimulariumError {
        SimulariumError::input(format!(
            "Error reading Mcell binary files: {} ends in the middle of {what}",
            self.file_name
        ))
    }

    /// Takes the next `count` bytes, or fails if fewer are left.
    fn take(&mut self, count: usize, what: &str) -> Result<&'a [u8]> {
        // `split_at_checked` returns `None` instead of panicking when the
        // slice is shorter than `count`.
        let Some((taken, rest)) = self.bytes.split_at_checked(count) else {
            return Err(self.truncated(what));
        };
        self.bytes = rest;
        Ok(taken)
    }

    fn u8(&mut self, what: &str) -> Result<u8> {
        Ok(self.take(1, what)?[0])
    }

    fn u32(&mut self, what: &str) -> Result<u32> {
        let bytes = self.take(4, what)?;
        // `from_le_bytes` assembles a number from its bytes, least
        // significant first ("little-endian", what x86 and ARM use).
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// Reads `n_values` 32-bit floats as xyz triples.
    fn points(&mut self, n_values: usize, what: &str) -> Result<Vec<[f32; 3]>> {
        // `checked_mul` guards against a huge count overflowing the
        // multiplication; `take` then guards against it exceeding the file.
        let n_bytes = n_values
            .checked_mul(4)
            .ok_or_else(|| self.truncated(what))?;
        let bytes = self.take(n_bytes, what)?;
        // `as_chunks::<4>()` views the bytes as a slice of `[u8; 4]` arrays
        // (plus a remainder of fewer than 4 bytes, empty here). The `::<4>`
        // passes the chunk size as a compile-time parameter.
        let (quads, _) = bytes.as_chunks::<4>();
        let values: Vec<f32> = quads.iter().map(|b| f32::from_le_bytes(*b)).collect();
        // ... and the same again to group the numbers in threes.
        let (triples, _) = values.as_chunks::<VALUES_PER_3D_POINT>();
        Ok(triples.to_vec())
    }
}

/// Parses one `cellbin` file into its blocks, in file order
/// (Python: `_read_binary_cellblender_viz_frame`).
pub(crate) fn parse_cellbin(bytes: &[u8], file_name: &str) -> Result<Vec<MoleculeBlock>> {
    let mut cursor = Cursor { bytes, file_name };
    if cursor.u32("the header")? != 1 {
        return Err(SimulariumError::input(format!(
            "Error reading Mcell binary files: {file_name} is not a cellbin file \
             (its first 4 bytes should hold the number 1)"
        )));
    }
    let mut blocks = Vec::new();
    while !cursor.is_at_end() {
        let name_length = usize::from(cursor.u8("a molecule type name")?);
        let name_bytes = cursor.take(name_length, "a molecule type name")?;
        let type_name = std::str::from_utf8(name_bytes)
            .map_err(|error| {
                SimulariumError::input(format!(
                    "Error reading Mcell binary files: a molecule type name in {file_name} \
                     is not valid text: {error}"
                ))
            })?
            .to_string();
        let is_surface_molecule = cursor.u8("a molecule block")? == 1;
        let n_values = cursor.u32("a molecule block")? as usize;
        if !n_values.is_multiple_of(VALUES_PER_3D_POINT) {
            return Err(SimulariumError::input(format!(
                "Error reading Mcell binary files: {file_name} lists {n_values} position values \
                 for '{type_name}', which is not a multiple of 3"
            )));
        }
        // Positions are widened to `f64`, the type of the trajectory tables
        // (every `f32` is exactly representable as an `f64`).
        let positions = cursor
            .points(n_values, "the positions")?
            .into_iter()
            .map(|point| point.map(f64::from))
            .collect();
        let normals = if is_surface_molecule {
            Some(cursor.points(n_values, "the surface normals")?)
        } else {
            None
        };
        blocks.push(MoleculeBlock {
            type_name,
            positions,
            normals,
        });
    }
    Ok(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a file with a volume molecule type `b` (1 molecule) and a
    /// surface molecule type `t2` (2 molecules).
    fn example() -> Vec<u8> {
        let mut bytes = 1u32.to_le_bytes().to_vec();
        bytes.extend([1, b'b', 0]);
        bytes.extend(3u32.to_le_bytes());
        for value in [1.0f32, 2.0, 3.0] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend([2, b't', b'2', 1]);
        bytes.extend(6u32.to_le_bytes());
        for value in [
            4.0f32, 5.0, 6.0, 7.0, 8.0, 9.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0,
        ] {
            bytes.extend(value.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn parses_volume_and_surface_blocks() {
        let blocks = parse_cellbin(&example(), "test.dat").unwrap();
        assert_eq!(
            blocks,
            vec![
                MoleculeBlock {
                    type_name: "b".to_string(),
                    positions: vec![[1.0, 2.0, 3.0]],
                    normals: None,
                },
                MoleculeBlock {
                    type_name: "t2".to_string(),
                    positions: vec![[4.0, 5.0, 6.0], [7.0, 8.0, 9.0]],
                    normals: Some(vec![[0.0, 0.0, 1.0], [0.0, 1.0, 0.0]]),
                },
            ]
        );
        // a header alone is a valid frame without molecules
        assert_eq!(parse_cellbin(&[1, 0, 0, 0], "empty.dat").unwrap(), vec![]);
    }

    #[test]
    fn every_truncation_is_an_error() {
        let bytes = example();
        // Cut the file at every possible length. The only cuts that leave a
        // valid file are "header only" and "after the first block".
        let end_of_first_block = 4 + 3 + 4 + 12;
        for length in 0..bytes.len() {
            let result = parse_cellbin(&bytes[..length], "cut.dat");
            if length == 4 || length == end_of_first_block {
                assert!(result.is_ok(), "length {length}");
            } else {
                assert!(
                    matches!(result, Err(SimulariumError::InputData(_))),
                    "length {length}"
                );
            }
        }
    }

    #[test]
    fn rejects_other_files() {
        assert!(parse_cellbin(b"seconds a\n0 15\n", "a.World.dat").is_err());
        // value count not a multiple of 3
        let mut bytes = 1u32.to_le_bytes().to_vec();
        bytes.extend([1, b'b', 0]);
        bytes.extend(4u32.to_le_bytes());
        bytes.extend([0u8; 16]);
        assert!(parse_cellbin(&bytes, "bad.dat").is_err());
        // a name that is not UTF-8
        let mut bytes = 1u32.to_le_bytes().to_vec();
        bytes.extend([1, 0xff, 0, 0, 0, 0, 0]);
        assert!(parse_cellbin(&bytes, "bad.dat").is_err());
        // a count far larger than the file
        let mut bytes = 1u32.to_le_bytes().to_vec();
        bytes.extend([1, b'b', 1]);
        bytes.extend(u32::MAX.to_le_bytes());
        assert!(parse_cellbin(&bytes, "bad.dat").is_err());
    }
}
