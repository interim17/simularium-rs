//! The engine registry: the list of simulation engines this crate can convert
//! from, so a CLI or GUI can show them and dispatch to the right converter
//! without hard-coding any engine.

use crate::converter::{Converter, EngineInfo, EngineInput, ProgressReporter};
use crate::data::TrajectoryData;
use crate::error::Result;

// `macro_rules!` defines a macro: a compile-time template that takes the
// registry table below and expands into ordinary Rust code. It exists so that
// registering an engine is ONE line; the enum variant, the list of all
// engines, the info lookup and the dispatch are all generated from it and can
// never get out of sync.
//
// Reading the pattern: `$( ... ),*` means "zero or more comma-separated
// repetitions of", `$variant:ident` captures an identifier and
// `$converter:ty` a type. In the body, `$( ... )*` repeats its contents once
// per captured entry.
macro_rules! engines {
    ( $( $(#[$doc:meta])* $variant:ident => $converter:ty ),* $(,)? ) => {
        /// A simulation engine this crate can convert output from.
        ///
        /// `#[non_exhaustive]` tells code outside this crate that variants
        /// will be added, so a `match` there needs a `_ =>` arm and keeps
        /// compiling when a new engine is registered.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum Engine {
            $( $(#[$doc])* $variant, )*
        }

        impl Engine {
            /// Every registered engine, in registration order.
            pub const ALL: &'static [Engine] = &[ $( Engine::$variant, )* ];

            /// Name, description and expected inputs of the engine.
            pub fn info(self) -> &'static EngineInfo {
                match self {
                    // `<T as Converter>::INFO` reads the associated constant
                    // that the converter type defines for the trait.
                    $( Engine::$variant => &<$converter as Converter>::INFO, )*
                }
            }

            /// Runs the engine's converter on generic input.
            pub fn convert(
                self,
                input: EngineInput,
                progress: &mut ProgressReporter<'_>,
            ) -> Result<TrajectoryData> {
                match self {
                    $( Engine::$variant => {
                        let typed = <$converter as Converter>::input_from_generic(input)?;
                        <$converter as Converter>::read(typed, progress)
                    } )*
                }
            }
        }
    };
}

// ─── THE REGISTRY ───────────────────────────────────────────────────────────
// To register a new engine, add ONE line: `Variant => path::to::Converter,`.
// Keep the list alphabetical; the doc comment becomes the variant's docs.
engines! {
    /// [cellPACK](https://cellpack.org): packing of molecules into cell models.
    Cellpack => crate::cellpack::CellpackConverter,
    /// [Cytosim](https://gitlab.com/f.nedelec/cytosim): cytoskeleton simulator.
    Cytosim => crate::cytosim::CytosimConverter,
    /// [MCell](https://mcell.org): Monte Carlo reaction-diffusion in 3D cell geometry.
    Mcell => crate::mcell::McellConverter,
    /// Molecular dynamics trajectories of atoms (XYZ and PDB files).
    Md => crate::md::MdConverter,
    /// [MEDYAN](http://medyan.org/): mechanochemical dynamics of active networks.
    Medyan => crate::medyan::MedyanConverter,
    /// [NERDSS](https://github.com/mjohn218/NERDSS): structure-resolved reaction-diffusion.
    Nerdss => crate::nerdss::NerdssConverter,
    /// [PhysiCell](http://physicell.org): physics-based multicellular simulator.
    PhysiCell => crate::physicell::PhysicellConverter,
    /// [Smoldyn](http://www.smoldyn.org): particle-based reaction-diffusion.
    Smoldyn => crate::smoldyn::SmoldynConverter,
    /// [SpringSaLaD](https://vcell.org/ssalad): particle-based simulator of multivalent molecules.
    Springsalad => crate::springsalad::SpringsaladConverter,
}

impl Engine {
    /// The stable machine name, e.g. `"smoldyn"`.
    pub fn id(self) -> &'static str {
        self.info().id
    }

    /// The human-readable name, e.g. `"Smoldyn"`.
    pub fn name(self) -> &'static str {
        self.info().name
    }

    /// One sentence about the engine.
    pub fn description(self) -> &'static str {
        self.info().description
    }

    /// Finds an engine by its id, ignoring case. `None` if there is no such engine.
    pub fn from_id(id: &str) -> Option<Engine> {
        // `copied()` turns the `&Engine` items of the slice into `Engine` values
        // (possible because the enum is `Copy`).
        Engine::ALL
            .iter()
            .copied()
            .find(|engine| engine.id().eq_ignore_ascii_case(id.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn registry_is_consistent() {
        assert!(!Engine::ALL.is_empty());
        let mut ids = HashSet::new();
        for engine in Engine::ALL {
            let info = engine.info();
            assert!(!info.name.is_empty() && !info.description.is_empty());
            assert_eq!(info.id, info.id.to_lowercase(), "ids are lower case");
            assert!(ids.insert(info.id), "duplicate engine id {}", info.id);
            assert_eq!(Engine::from_id(info.id), Some(*engine));
            // (not "at least one required file": Cytosim takes any one of four)
            assert!(!info.input_files.is_empty());
        }
    }

    #[test]
    fn looks_up_engines_by_id() {
        assert_eq!(Engine::from_id("smoldyn"), Some(Engine::Smoldyn));
        assert_eq!(Engine::from_id(" Smoldyn "), Some(Engine::Smoldyn));
        assert_eq!(Engine::from_id("nope"), None);
        assert_eq!(Engine::Smoldyn.name(), "Smoldyn");
    }
}
