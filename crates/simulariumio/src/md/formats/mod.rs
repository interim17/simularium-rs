//! Readers for the molecular dynamics file formats this crate understands.
//!
//! Python hands the file to the MDAnalysis library, which reads dozens of
//! formats. Here the two plain-text ones are parsed by hand, following
//! MDAnalysis 2.9.0 line by line so the numbers come out the same:
//!
//! - [`xyz`]: XYZ trajectories (`XYZParser` + `XYZReader`);
//! - [`pdb`]: PDB files, single or multi-model (`PDBParser` + `PDBReader`).
//!
//! Both produce a [`Structure`], the small part of an MDAnalysis `Universe`
//! that the MD and NERDSS converters use. Binary formats (DCD, XTC, TRR, ...)
//! are rejected with an error that names the format.

pub(crate) mod pdb;
pub(crate) mod xyz;

use crate::data::InputFileData;
use crate::error::{Result, SimulariumError};

/// One atom of the topology (the part of a file that does not change from
/// frame to frame).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Atom {
    /// The serial number in the file (PDB), or 1, 2, 3... (XYZ).
    pub id: i64,
    /// The atom name, e.g. `CA`, `H`, `type_27`.
    pub name: String,
    /// The residue (molecule) name; empty for XYZ.
    pub residue_name: String,
    /// Which residue the atom belongs to, counting from 0 in file order.
    pub residue_index: usize,
    /// The element column of a PDB file; empty if absent and for XYZ.
    pub element: String,
}

/// The coordinates of every atom at one point in time. `f32` because that is
/// what MDAnalysis stores: the converters widen the *rounded* values to
/// `f64`, and so must we to produce the same output.
pub(crate) type Frame = Vec<[f32; 3]>;

/// What was read from one MD file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Structure {
    pub atoms: Vec<Atom>,
    /// Bonds listed in the file (PDB `CONECT` records) as pairs of indexes
    /// into `atoms`, smaller index first, sorted, without duplicates.
    pub bonds: Vec<(usize, usize)>,
    /// One entry per frame; each has exactly `atoms.len()` positions.
    pub frames: Vec<Frame>,
}

/// A file format the MD converter can read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MdFormat {
    /// XYZ trajectory: per frame an atom count, a comment line, then one
    /// `name x y z` line per atom.
    Xyz,
    /// Protein Data Bank file with fixed-column `ATOM` / `HETATM` records;
    /// several `MODEL` blocks are read as frames.
    Pdb,
}

/// Extensions of formats MDAnalysis reads and this crate does not, so the
/// error can say "DCD is not supported" instead of "could not parse".
const UNSUPPORTED_EXTENSIONS: &[&str] = &[
    "arc",
    "chemfiles",
    "config",
    "coor",
    "crd",
    "data",
    "dcd",
    "dms",
    "gms",
    "gro",
    "gsd",
    "h5md",
    "history",
    "inpcrd",
    "itp",
    "lammps",
    "lammpsdump",
    "mdcrd",
    "mmtf",
    "mol2",
    "namdbin",
    "nc",
    "ncdf",
    "parm7",
    "pdbqt",
    "pqr",
    "prmtop",
    "psf",
    "restrt",
    "rst7",
    "tng",
    "top",
    "tpr",
    "trc",
    "trj",
    "trr",
    "trz",
    "txyz",
    "xpdb",
    "xtc",
    "bz2",
    "gz",
];

fn unsupported(format: &str) -> SimulariumError {
    SimulariumError::input(format!(
        "the MD file format '{}' is not supported, \
         only the text formats XYZ and PDB can be read",
        format.to_uppercase()
    ))
}

impl MdFormat {
    /// The format with the given name or file extension, ignoring case:
    /// `"xyz"`, `"pdb"` or `"ent"` (how the PDB itself names its files).
    pub fn from_name(name: &str) -> Result<Self> {
        match name.trim().to_lowercase().as_str() {
            "xyz" => Ok(Self::Xyz),
            "pdb" | "ent" => Ok(Self::Pdb),
            other => Err(unsupported(other)),
        }
    }

    /// Works out the format of a file: from the extension of its
    /// `file_path` like MDAnalysis does, or, if the path is missing or has an
    /// extension that says nothing (`.txt`), from the contents.
    pub fn detect(file: &InputFileData) -> Result<Self> {
        // `rsplit_once` splits at the LAST dot: "run.1.pdb" -> ("run.1", "pdb").
        if let Some((_, extension)) = file.file_path.rsplit_once('.') {
            let extension = extension.to_lowercase();
            if UNSUPPORTED_EXTENSIONS.contains(&extension.as_str()) {
                return Err(unsupported(&extension));
            }
            if let Ok(format) = Self::from_name(&extension) {
                return Ok(format);
            }
        }
        let text = file.as_text()?;
        let first_line = text.lines().find(|line| !line.trim().is_empty());
        // An XYZ file starts with the number of atoms.
        if first_line.is_some_and(|line| line.trim().parse::<u64>().is_ok()) {
            return Ok(Self::Xyz);
        }
        const PDB_RECORDS: &[&str] = &["ATOM", "HETATM", "CRYST1", "MODEL", "HEADER", "REMARK"];
        if text
            .lines()
            .any(|line| PDB_RECORDS.iter().any(|record| line.starts_with(record)))
        {
            return Ok(Self::Pdb);
        }
        Err(SimulariumError::input(
            "could not tell the format of the MD file from its name or contents, \
             only the text formats XYZ and PDB can be read",
        ))
    }

    /// Parses a file of this format.
    pub(crate) fn parse(self, file: &InputFileData) -> Result<Structure> {
        let text = file.as_text()?;
        match self {
            Self::Xyz => xyz::parse(text),
            Self::Pdb => pdb::parse(text),
        }
    }
}

/// Reads one coordinate the way MDAnalysis does: the text becomes a 64-bit
/// float, which is then rounded to 32 bits. (Parsing straight to `f32` can
/// differ in the last bit, because the two roundings do not always compose.)
pub(crate) fn parse_coordinate(text: &str) -> Option<f32> {
    // `as f32` rounds to the nearest representable value.
    text.trim().parse::<f64>().ok().map(|value| value as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(contents: &str, name: &str) -> InputFileData {
        InputFileData::new(contents).unwrap().with_path(name)
    }

    #[test]
    fn detects_the_format_from_the_file_name() {
        assert_eq!(
            MdFormat::detect(&named("x", "a/b/traj.XYZ")).unwrap(),
            MdFormat::Xyz
        );
        assert_eq!(
            MdFormat::detect(&named("x", "1abc.pdb")).unwrap(),
            MdFormat::Pdb
        );
        assert_eq!(
            MdFormat::detect(&named("x", "pdb1abc.ent")).unwrap(),
            MdFormat::Pdb
        );
    }

    #[test]
    fn detects_the_format_from_the_contents() {
        assert_eq!(
            MdFormat::detect(&named("\n 3 \ncomment\n", "")).unwrap(),
            MdFormat::Xyz
        );
        assert_eq!(
            MdFormat::detect(&named("TITLE x\nATOM      1\n", "out.txt")).unwrap(),
            MdFormat::Pdb
        );
        assert!(MdFormat::detect(&named("hello\n", "")).is_err());
    }

    #[test]
    fn binary_formats_are_named_in_the_error() {
        for name in ["traj.dcd", "traj.XTC", "traj.trr", "traj.xyz.gz"] {
            let error = MdFormat::detect(&named("x", name)).unwrap_err();
            assert!(matches!(error, SimulariumError::InputData(_)));
            let extension = name.rsplit_once('.').unwrap().1.to_uppercase();
            assert!(error.to_string().contains(&extension), "{error}");
        }
        assert!(
            MdFormat::from_name("dcd")
                .unwrap_err()
                .to_string()
                .contains("DCD")
        );
        // binary contents without a telling name
        let file = InputFileData::new(vec![0xff, 0xfe, 0x00]).unwrap();
        assert!(MdFormat::detect(&file).is_err());
    }

    #[test]
    fn coordinates_are_rounded_twice() {
        // Just above the midpoint of two f32 values: f64 rounds it down onto
        // the midpoint, which then rounds to even (1.0).
        assert_eq!(
            parse_coordinate(" 1.00000005960464477539062500001 "),
            Some(1.0)
        );
        assert_eq!(parse_coordinate("abc"), None);
        assert_eq!(parse_coordinate(""), None);
    }
}
