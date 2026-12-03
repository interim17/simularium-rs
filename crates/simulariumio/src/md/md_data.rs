//! Python: `md/md_data.py`

use super::bonds::BondGuessing;
use super::formats::MdFormat;
use crate::data::{DisplayData, InputFileData, MetaData, UnitData};
use indexmap::IndexMap;
use serde_json::Value;

/// Everything needed to convert a molecular dynamics trajectory.
///
/// The Python class takes an MDAnalysis `Universe`, an object the caller
/// builds from one or two files plus settings. Here the files and those
/// settings are fields of this struct:
///
/// | Python | Here |
/// |---|---|
/// | `Universe("traj.xyz")` | `MdData::new(file)` |
/// | `Universe("top.pdb", "traj.xyz")` | `.with_trajectory_file(file)` |
/// | `Universe(..., format="XYZ")` | `.with_file_format(MdFormat::Xyz)` |
/// | `Universe(..., guess_bonds=True, vdwradii={...})` | `.with_guess_bonds(BondGuessing { .. })` |
///
/// ```
/// use simulariumio::InputFileData;
/// use simulariumio::md::MdData;
///
/// let xyz = "1\n frame 0\nH 0.0 1.0 2.0\n1\n frame 1\nH 0.5 1.0 2.0\n";
/// let input = MdData::new(InputFileData::new(xyz).unwrap().with_path("traj.xyz"))
///     .with_nth_timestep_to_read(2);
/// assert_eq!(input.nth_timestep_to_read, 2);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct MdData {
    /// The MD file: an XYZ trajectory or a PDB file. It supplies the atoms
    /// (names, bonds) and, unless there is a `trajectory_file`, their
    /// positions over time.
    pub md_file: InputFileData,
    /// An optional second file to take the positions from instead, e.g. an
    /// XYZ trajectory to go with a PDB structure. It must have the same
    /// number of atoms in the same order.
    pub trajectory_file: Option<InputFileData>,
    /// The format of `md_file`. `None` = work it out from the file name, or
    /// failing that the contents (see [`MdFormat::detect`]).
    pub file_format: Option<MdFormat>,
    /// The format of `trajectory_file`. `None` = work it out.
    pub trajectory_format: Option<MdFormat>,
    /// Visualize every Nth timestep: with 10, only every 10th frame is
    /// read. Default: 1.
    pub nth_timestep_to_read: usize,
    /// Box size, scale factor, camera defaults, titles.
    pub meta_data: MetaData,
    /// The atom name *or* the element abbreviation mapped to display name
    /// and rendering info. Default: the name `<element>#<atom name>`, the
    /// element's van der Waals radius (else 1.0), spheres in Jmol's element
    /// colours.
    pub display_data: IndexMap<String, DisplayData>,
    /// Multiplier and unit name for time values. Default: 1 second.
    /// The time of a frame is its number (0, 1, 2...) in the file.
    pub time_units: UnitData,
    /// Multiplier and unit name for spatial values (positions, radii, box
    /// size). Default: 1 meter.
    pub spatial_units: UnitData,
    /// Draw bonds between atoms, as fibers of type `bond`? Default: false.
    /// The bonds are those in the file (PDB `CONECT` records) plus the
    /// guessed ones, if `guess_bonds` is set.
    pub draw_bonds: bool,
    /// Guess bonds from the distances between atoms in the first frame?
    /// `None` (the default) = no. An `Option` holding the settings, rather
    /// than a `bool` next to three numbers that only sometimes matter.
    pub guess_bonds: Option<BondGuessing>,
    /// Plots already in `.simularium` format.
    pub plots: Vec<Value>,
}

impl MdData {
    /// Input with the Python defaults: every timestep, default metadata, no
    /// display data, seconds and meters, no bonds, no plots.
    pub fn new(md_file: InputFileData) -> Self {
        Self {
            md_file,
            trajectory_file: None,
            file_format: None,
            trajectory_format: None,
            nth_timestep_to_read: 1,
            meta_data: MetaData::default(),
            display_data: IndexMap::new(),
            time_units: UnitData::seconds(),
            spatial_units: UnitData::meters(),
            draw_bonds: false,
            guess_bonds: None,
            plots: Vec::new(),
        }
    }

    /// Takes the positions from a second file.
    pub fn with_trajectory_file(mut self, trajectory_file: InputFileData) -> Self {
        self.trajectory_file = Some(trajectory_file);
        self
    }

    /// Sets the format of the MD file instead of detecting it.
    pub fn with_file_format(mut self, file_format: MdFormat) -> Self {
        self.file_format = Some(file_format);
        self
    }

    /// Sets the format of the trajectory file instead of detecting it.
    pub fn with_trajectory_format(mut self, trajectory_format: MdFormat) -> Self {
        self.trajectory_format = Some(trajectory_format);
        self
    }

    /// Reads only every Nth timestep.
    pub fn with_nth_timestep_to_read(mut self, nth_timestep_to_read: usize) -> Self {
        self.nth_timestep_to_read = nth_timestep_to_read;
        self
    }

    /// Sets the metadata.
    pub fn with_meta_data(mut self, meta_data: MetaData) -> Self {
        self.meta_data = meta_data;
        self
    }

    /// Sets the display data.
    pub fn with_display_data(mut self, display_data: IndexMap<String, DisplayData>) -> Self {
        self.display_data = display_data;
        self
    }

    /// Sets the time units.
    pub fn with_time_units(mut self, time_units: UnitData) -> Self {
        self.time_units = time_units;
        self
    }

    /// Sets the spatial units.
    pub fn with_spatial_units(mut self, spatial_units: UnitData) -> Self {
        self.spatial_units = spatial_units;
        self
    }

    /// Sets whether to draw bonds.
    pub fn with_draw_bonds(mut self, draw_bonds: bool) -> Self {
        self.draw_bonds = draw_bonds;
        self
    }

    /// Guesses bonds from distances, with the given settings.
    pub fn with_guess_bonds(mut self, settings: BondGuessing) -> Self {
        self.guess_bonds = Some(settings);
        self
    }

    /// Sets the plots.
    pub fn with_plots(mut self, plots: Vec<Value>) -> Self {
        self.plots = plots;
        self
    }
}
