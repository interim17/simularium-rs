//! Python: `nerdss/nerdss_converter.py`

use super::NerdssData;
use crate::constants::{VALUES_PER_3D_POINT, viz_type};
use crate::converter::{
    Converter, EngineInfo, EngineInput, InputFileSpec, ProgressReporter,
    get_display_data_for_agent, get_display_type_name_from_raw,
};
use crate::data::{
    AgentData, DimensionData, DisplayData, DisplayType, InputFileData, TrajectoryData, UnitData,
};
use crate::error::{Result, SimulariumError};
use crate::md::formats::{Atom, Frame, MdFormat, Structure};

/// Reads trajectories written by NERDSS as one PDB file per saved timestep,
/// named after the timestep (`8750000.pdb`, `8775000.pdb`, ...).
///
/// NERDSS models each molecule as a rigid body: a PDB "residue" whose
/// "atoms" are the center of mass (`COM`) and the binding sites. Each atom
/// becomes a sphere of type `<residue name>#<atom name>`, and a fiber of
/// type `bonds` is drawn from the center of mass to each binding site.
///
/// A struct with no fields: it only exists as the type that the
/// [`Converter`] implementation hangs on.
pub struct NerdssConverter;

/// Under this key [`EngineInfo`] describes the PDB files. Because there are
/// many of them and `EngineInput::files` holds one file per key, the
/// converter takes *every* file in the map, whatever its key.
const FILES_KEY: &str = "pdb_files";
/// The display data key (and default display name) of the bond fibers.
const BONDS_KEY: &str = "bonds";
/// Atoms with this name mark a molecule's orientation and are not connected.
const REFERENCE_ATOM: &str = "ref";
/// The atom at a molecule's center of mass, where its bonds start.
const CENTER_OF_MASS_ATOM: &str = "COM";
/// A bond is a fiber with two points: 6 subpoint values.
const BOND_SUBPOINTS: usize = 2 * VALUES_PER_3D_POINT;

impl Converter for NerdssConverter {
    type Input = NerdssData;

    const INFO: EngineInfo = EngineInfo {
        id: "nerdss",
        name: "NERDSS",
        description: "Structure-resolved reaction-diffusion simulator for self-assembly. \
                      Reads its PDB output: one file per saved timestep, named after the \
                      timestep number.",
        url: "https://github.com/mjohn218/NERDSS",
        input_files: &[InputFileSpec {
            key: FILES_KEY,
            description: "ALL the PDB files of the trajectory (NERDSS writes them to its PDB \
                          folder). Pass each file under its own key: its file name, e.g. \
                          \"8750000.pdb\". The name without extension is the timestep number",
            extensions: &["pdb"],
            required: true,
        }],
        options: &[],
    };

    fn input_from_generic(generic: EngineInput) -> Result<NerdssData> {
        if generic.files.is_empty() {
            return Err(SimulariumError::missing(FILES_KEY));
        }
        // Every file is a PDB file. One that was not given a path is named
        // by its key in the map.
        let pdb_files = generic
            .files
            .into_iter()
            .map(|(key, file)| {
                if file.file_path.is_empty() {
                    file.with_path(key)
                } else {
                    file
                }
            })
            .collect();
        let mut input = NerdssData::new(pdb_files)
            .with_meta_data(generic.meta_data)
            .with_display_data(generic.display_data)
            .with_plots(generic.plots);
        if let Some(units) = generic.time_units {
            input.time_units = units;
        }
        if let Some(units) = generic.spatial_units {
            input.spatial_units = units;
        }
        Ok(input)
    }

    fn read(mut input: NerdssData, progress: &mut ProgressReporter<'_>) -> Result<TrajectoryData> {
        let mut agent_data = read_pdb_files(&mut input, progress)?;
        // display data (geometry and color), keyed by display name
        for display in input.display_data.values() {
            agent_data
                .display_data
                .insert(display.name.clone(), display.clone());
        }
        // NERDSS data is neither centered nor scaled.
        input.meta_data.scale_factor = Some(1.0);
        input.meta_data.set_box_size(None, 1.0);
        Ok(TrajectoryData {
            meta_data: input.meta_data,
            agent_data,
            // The magnitude went into the frame times; only the name is kept.
            time_units: UnitData::new(input.time_units.name(), 1.0)?,
            spatial_units: input.spatial_units,
            plots: input.plots,
        })
    }
}

/// One timestep: a parsed file and the bond fibers worked out from it.
struct Timestep {
    /// The timestep number, as text (the file name without extension).
    number: String,
    atoms: Vec<Atom>,
    positions: Frame,
    /// Per fiber, the start point followed by the end point.
    fibers: Vec<[f64; BOND_SUBPOINTS]>,
}

/// The file name without folders.
fn file_name(file_path: &str) -> &str {
    // `rsplit` splits from the right; its first piece is the part after the
    // last separator, or everything if there is none.
    file_path.rsplit(['/', '\\']).next().unwrap_or(file_path)
}

/// The file name without folders and without extension, like Python's
/// `os.path.splitext(file)[0]` on a directory listing.
fn file_stem(file_path: &str) -> &str {
    let name = file_name(file_path);
    match name.rfind('.') {
        // a leading dot (".hidden") does not start an extension
        Some(dot) if name[..dot].chars().any(|c| c != '.') => &name[..dot],
        _ => name,
    }
}

/// Parses the files and puts them in order of timestep number
/// (Python: the first loop of `_read_pdb_files`).
fn read_timesteps(
    pdb_files: &[InputFileData],
    progress: &mut ProgressReporter<'_>,
) -> Result<Vec<Timestep>> {
    if pdb_files.is_empty() {
        return Err(SimulariumError::input("no NERDSS PDB files were provided"));
    }
    // Python sorts the file names as text, then by number. The second sort
    // is stable, so the first only decides between names with the same
    // number ("007.pdb" and "7.pdb").
    let mut files: Vec<&InputFileData> = pdb_files.iter().collect();
    files.sort_by_key(|file| file_name(&file.file_path));
    let mut timesteps = Vec::with_capacity(files.len());
    for (file_index, file) in files.iter().enumerate() {
        let number = file_stem(&file.file_path);
        if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
            return Err(SimulariumError::input(format!(
                "File name is expected to be the timestep, {number} is invalid"
            )));
        }
        let Structure { atoms, frames, .. } = MdFormat::Pdb.parse(file).map_err(|error| {
            // say which of the many files the problem is in
            match error {
                SimulariumError::InputData(issue) => {
                    SimulariumError::input(format!("{}: {issue}", file.file_path))
                }
                other => other,
            }
        })?;
        // A PDB file with several models has several frames; like Python,
        // only the first is used. (The parser always returns at least one.)
        let positions = frames.into_iter().next().unwrap_or_default();
        let fibers = bond_fibers(&atoms, &positions);
        timesteps.push(Timestep {
            number: number.to_string(),
            atoms,
            positions,
            fibers,
        });
        // parsing is the first half of the work
        progress.report(0.5 * (file_index + 1) as f64 / files.len() as f64);
    }
    // Compare the numbers without converting them (they may not fit an
    // integer type): without leading zeros, a longer number is larger, and
    // numbers of the same length compare like text.
    timesteps.sort_by(|a, b| {
        let a = a.number.trim_start_matches('0');
        let b = b.number.trim_start_matches('0');
        a.len().cmp(&b.len()).then_with(|| a.cmp(b))
    });
    Ok(timesteps)
}

/// The intra-molecular bonds of one timestep: within each residue, a fiber
/// from the center of mass (`COM`) to every other atom except `ref`.
///
/// This follows the Python loop exactly. The `COM` atom may come after some
/// of the binding sites, so sites seen before it wait in `pending_sites`.
fn bond_fibers(atoms: &[Atom], positions: &Frame) -> Vec<[f64; BOND_SUBPOINTS]> {
    let fiber =
        |start: [f64; 3], end: [f64; 3]| [start[0], start[1], start[2], end[0], end[1], end[2]];
    let mut fibers = Vec::new();
    let mut current_residue = None;
    let mut center_of_mass: Option<[f64; 3]> = None;
    let mut pending_sites: Vec<[f64; 3]> = Vec::new();
    // `zip` stops at the shorter of the two lists; the PDB parser
    // guarantees they are equally long.
    for (atom, position) in atoms.iter().zip(positions) {
        if current_residue != Some(atom.residue_index) {
            current_residue = Some(atom.residue_index);
            center_of_mass = None;
            pending_sites.clear();
        }
        let position = position.map(f64::from);
        if atom.name == REFERENCE_ATOM {
            continue;
        }
        if atom.name == CENTER_OF_MASS_ATOM {
            center_of_mass = Some(position);
            for site in &pending_sites {
                fibers.push(fiber(position, *site));
            }
        } else if let Some(center) = center_of_mass {
            fibers.push(fiber(center, position));
        } else {
            pending_sites.push(position);
        }
    }
    fibers
}

/// Python: `_read_pdb_files`.
fn read_pdb_files(
    input: &mut NerdssData,
    progress: &mut ProgressReporter<'_>,
) -> Result<AgentData> {
    let timesteps = read_timesteps(&input.pdb_files, progress)?;
    // Each timestep holds its atoms followed by its bond fibers.
    let max_agents = timesteps
        .iter()
        .map(|timestep| timestep.atoms.len() + timestep.fibers.len())
        .max()
        .unwrap_or(0);
    let mut agent_data = AgentData::from_dimensions(DimensionData {
        total_steps: timesteps.len(),
        max_agents,
        max_subpoints: BOND_SUBPOINTS,
    });
    agent_data.n_timesteps = Some(timesteps.len());

    // The default for bonds goes in before the atom types, as in Python
    // (the order of the display data is the order types are written in).
    if !input.display_data.contains_key(BONDS_KEY) {
        input.display_data.insert(
            BONDS_KEY.to_string(),
            DisplayData::new(BONDS_KEY, DisplayType::Fiber).with_radius(0.5),
        );
    }

    // First the atoms of every timestep...
    let time_step_size = input.time_units.magnitude();
    for (time_index, timestep) in timesteps.iter().enumerate() {
        // we are assuming the time is the file name
        let number: f64 = timestep.number.parse().map_err(|_| {
            SimulariumError::input(format!(
                "File name is expected to be the timestep, {} is invalid",
                timestep.number
            ))
        })?;
        agent_data.times[time_index] = number * time_step_size;
        for (atom_index, (atom, position)) in
            timestep.atoms.iter().zip(&timestep.positions).enumerate()
        {
            let full_name = format!("{}#{}", atom.residue_name, atom.name);
            agent_data.types[time_index].push(get_display_type_name_from_raw(
                &full_name,
                &mut input.display_data,
            ));
            agent_data.unique_ids[(time_index, atom_index)] = atom.id;
            agent_data.positions[(time_index, atom_index)]
                .copy_from_slice(&position.map(f64::from));
            // the user-provided radius for this type, or 1.0
            agent_data.radii[(time_index, atom_index)] =
                get_display_data_for_agent(&full_name, &input.display_data)
                    .and_then(|display| display.radius)
                    .unwrap_or(1.0);
        }
    }

    // ...then the bonds, which get IDs after the largest atom ID anywhere.
    // (`BONDS_KEY` was inserted above, so the lookup cannot fail; the
    // defaults in `map_or` are only there to avoid an `unwrap`.)
    let bonds_display = get_display_data_for_agent(BONDS_KEY, &input.display_data);
    let bonds_name = bonds_display.map_or(BONDS_KEY, |display| display.name.as_str());
    // QUIRK kept from Python: display data for "bonds" WITHOUT a radius
    // gives the bonds the radius NaN (numpy's reading of `None`), not 0.5.
    let bonds_radius = bonds_display
        .and_then(|display| display.radius)
        .unwrap_or(f64::NAN);
    let mut next_unique_id = agent_data
        .unique_ids
        .as_slice()
        .iter()
        .copied()
        .max()
        .unwrap_or(0)
        .max(0) // Python's tables always have unused slots holding ID 0
        + 1;
    for (time_index, timestep) in timesteps.iter().enumerate() {
        let n_atoms = timestep.atoms.len();
        agent_data.n_agents[time_index] = n_atoms + timestep.fibers.len();
        for (fiber_index, fiber) in timestep.fibers.iter().enumerate() {
            let agent_index = n_atoms + fiber_index;
            agent_data.subpoints[(time_index, agent_index)].copy_from_slice(fiber);
            agent_data.n_subpoints[(time_index, agent_index)] = BOND_SUBPOINTS;
            agent_data.viz_types[(time_index, agent_index)] = viz_type::FIBER;
            agent_data.radii[(time_index, agent_index)] = bonds_radius;
            agent_data.types[time_index].push(bonds_name.to_string());
            agent_data.unique_ids[(time_index, agent_index)] = next_unique_id;
            next_unique_id += 1;
        }
        // filling the tables is the second half of the work
        progress.report(0.5 + 0.5 * (time_index + 1) as f64 / timesteps.len() as f64);
    }
    Ok(agent_data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_drop_folders_and_one_extension() {
        assert_eq!(file_stem("8750000.pdb"), "8750000");
        assert_eq!(file_stem("out/PDB/100.pdb"), "100");
        assert_eq!(file_stem("C:\\run\\100.pdb"), "100");
        assert_eq!(file_stem("100"), "100");
        assert_eq!(file_stem("1.2.pdb"), "1.2");
        assert_eq!(file_stem(".pdb"), ".pdb");
        assert_eq!(file_stem(""), "");
    }

    fn atom(name: &str, residue_index: usize) -> Atom {
        Atom {
            id: 0,
            name: name.to_string(),
            residue_name: "gag".to_string(),
            residue_index,
            element: String::new(),
        }
    }

    #[test]
    fn fibers_run_from_the_center_of_mass_to_each_site() {
        // residue 0: a site before COM, then COM, a site, and ref;
        // residue 1: a site without any COM (no fiber); residue 2: only COM
        let atoms = [
            atom("early", 0),
            atom("COM", 0),
            atom("late", 0),
            atom("ref", 0),
            atom("lonely", 1),
            atom("COM", 2),
        ];
        let positions: Frame = (0..6).map(|i| [i as f32, 0.0, 0.5]).collect();
        assert_eq!(
            bond_fibers(&atoms, &positions),
            [
                [1.0, 0.0, 0.5, 0.0, 0.0, 0.5],
                [1.0, 0.0, 0.5, 2.0, 0.0, 0.5]
            ]
        );
    }
}
