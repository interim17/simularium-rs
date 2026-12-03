//! What every engine converter has in common: the [`Converter`] trait, the
//! generic input a CLI or GUI can fill in without knowing the engine
//! ([`EngineInput`]), progress reporting, and the display-name helpers.

use crate::data::{DisplayData, DisplayType, InputFileData, MetaData, TrajectoryData, UnitData};
use crate::error::{Result, SimulariumError};
use indexmap::IndexMap;
use serde_json::{Map, Value};

/// Describes one input file an engine converter needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputFileSpec {
    /// The key under which the file is passed in [`EngineInput::files`].
    pub key: &'static str,
    /// What the file is, for a file picker label or `--help` text.
    pub description: &'static str,
    /// Usual file extensions without the dot, e.g. `["txt"]`. Empty = any.
    pub extensions: &'static [&'static str],
    /// Must the file be provided?
    pub required: bool,
    /// Does this input stand for *many* files (e.g. one per saved timestep)?
    /// Each one is then passed under the key `"<key>/<file name>"`, with the
    /// file name also set as the file's path.
    pub multiple: bool,
}

/// Describes one engine-specific option (beyond files, units and display
/// data, which every engine has).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionSpec {
    /// The key under which the value is passed in [`EngineInput::options`].
    pub key: &'static str,
    /// What the option does.
    pub description: &'static str,
    /// The default, as JSON text (e.g. `"true"`), for display.
    pub default: &'static str,
}

/// Static facts about an engine, enough for a UI to list it and ask for the
/// right inputs. Every field is `&'static`: the data is baked into the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineInfo {
    /// Stable machine name, lower case, e.g. `"smoldyn"` (CLI argument, URL).
    pub id: &'static str,
    /// Human-readable name, e.g. `"Smoldyn"`.
    pub name: &'static str,
    /// One sentence about the engine and the output it expects.
    pub description: &'static str,
    /// The engine's website.
    pub url: &'static str,
    /// The input files the converter reads.
    pub input_files: &'static [InputFileSpec],
    /// Engine-specific options.
    pub options: &'static [OptionSpec],
}

/// Engine-independent conversion input: what a CLI or GUI collects from the
/// user. Each engine converter turns this into its own typed input (for
/// example [`SmoldynData`](crate::smoldyn::SmoldynData)) in
/// [`Converter::input_from_generic`].
///
/// Code that knows which engine it is dealing with can skip this type and
/// build the engine's input struct directly.
#[derive(Debug, Clone, Default)]
pub struct EngineInput {
    /// File contents, keyed by [`InputFileSpec::key`].
    pub files: IndexMap<String, InputFileData>,
    /// Box size, scale factor, camera, titles.
    pub meta_data: MetaData,
    /// Engine type name -> how to display agents of that type.
    pub display_data: IndexMap<String, DisplayData>,
    /// `None` = the engine's default (usually seconds).
    pub time_units: Option<UnitData>,
    /// `None` = the engine's default (usually meters).
    pub spatial_units: Option<UnitData>,
    /// Plots already in `.simularium` format.
    pub plots: Vec<Value>,
    /// Engine-specific options, keyed by [`OptionSpec::key`].
    pub options: Map<String, Value>,
}

impl EngineInput {
    /// Input with a single file and defaults for everything else.
    pub fn with_file(key: impl Into<String>, file: InputFileData) -> Self {
        let mut input = Self::default();
        input.files.insert(key.into(), file);
        input
    }

    /// Removes and returns a required file. Taking it *out* of the map moves
    /// ownership of the (possibly large) contents to the caller without a copy.
    pub fn take_file(&mut self, key: &str) -> Result<InputFileData> {
        self.files
            .shift_remove(key)
            .ok_or_else(|| SimulariumError::missing(key))
    }

    /// Removes and returns an optional file.
    pub fn take_optional_file(&mut self, key: &str) -> Option<InputFileData> {
        self.files.shift_remove(key)
    }

    /// A boolean option, or `default` if it was not given.
    pub fn bool_option(&self, key: &str, default: bool) -> Result<bool> {
        match self.options.get(key) {
            None | Some(Value::Null) => Ok(default),
            Some(Value::Bool(value)) => Ok(*value),
            Some(other) => Err(SimulariumError::data(format!(
                "option '{key}' should be true or false, found {other}"
            ))),
        }
    }

    /// A numeric option, or `default` if it was not given.
    pub fn number_option(&self, key: &str, default: f64) -> Result<f64> {
        match self.options.get(key) {
            None | Some(Value::Null) => Ok(default),
            Some(value) => crate::util::json_to_f64(value, key),
        }
    }
}

/// Reports conversion progress to an optional callback.
///
/// Python reports every `callback_interval` *seconds*, which needs a clock;
/// WebAssembly in the browser has none that plain Rust can read. So this
/// reports every time progress has advanced by at least `interval` (a
/// fraction of the whole job) since the last report.
///
/// The callback is stored as `Box<dyn FnMut(f64) + 'a>`: a heap-allocated
/// closure of any concrete type. `FnMut` means it may modify what it captured
/// (e.g. push to a list, update a progress bar), and `'a` lets it borrow
/// things from the caller's scope instead of having to own them.
pub struct ProgressReporter<'a> {
    callback: Option<Box<dyn FnMut(f64) + 'a>>,
    interval: f64,
    last_reported: f64,
}

impl<'a> ProgressReporter<'a> {
    /// A reporter that does nothing, for callers who don't want progress.
    pub fn none() -> Self {
        Self {
            callback: None,
            interval: 1.0,
            last_reported: 0.0,
        }
    }

    /// Calls `callback` with the fraction complete (above 0, up to 1) each
    /// time it has grown by at least `interval`; `0.01` reports every percent.
    pub fn new(callback: impl FnMut(f64) + 'a, interval: f64) -> Self {
        Self {
            callback: Some(Box::new(callback)),
            interval: interval.max(0.0),
            last_reported: 0.0,
        }
    }

    /// Converters call this as they work their way through the input
    /// (Python: `check_report_progress`). Cheap enough to call per line.
    pub fn report(&mut self, fraction_complete: f64) {
        let fraction = fraction_complete.min(1.0);
        if fraction <= self.last_reported || fraction < self.last_reported + self.interval {
            return;
        }
        if let Some(callback) = &mut self.callback {
            callback(fraction);
            self.last_reported = fraction;
        }
    }
}

/// The interface of an engine converter: code that reads one simulation
/// engine's output files and produces a [`TrajectoryData`].
///
/// It is used *statically*: implementors are zero-size marker types (e.g.
/// `pub struct SmoldynConverter;`) and the functions take no `self`, like
/// static methods on a class. The engine registry in `engine.rs` calls them
/// through the trait.
///
/// See the crate documentation ("Adding an engine converter") for a
/// walk-through.
pub trait Converter {
    /// The engine-specific, fully typed input, e.g. `SmoldynData`.
    /// (An *associated type*: each implementation names its own.)
    type Input;

    /// Name, description and expected inputs, for listings and UIs.
    const INFO: EngineInfo;

    /// Builds the typed input from the generic one, reporting missing files
    /// or bad options as errors.
    fn input_from_generic(generic: EngineInput) -> Result<Self::Input>;

    /// Parses the engine's output into a [`TrajectoryData`], already centered
    /// / scaled as the input asks, calling `progress.report(fraction)` along
    /// the way. The input is consumed (taken by value): converters are free
    /// to move its parts into the result instead of copying them.
    fn read(input: Self::Input, progress: &mut ProgressReporter<'_>) -> Result<TrajectoryData>;
}

/// If `raw_type_name` matches a key of the display data, ignoring case,
/// returns the `DisplayData` for that key
/// (Python: `TrajectoryConverter._get_display_data_for_agent`).
pub fn get_display_data_for_agent<'a>(
    raw_type_name: &str,
    display_data: &'a IndexMap<String, DisplayData>,
) -> Option<&'a DisplayData> {
    // The `'a` on the map and on the return type says: the returned reference
    // points into `display_data` (not into `raw_type_name`).
    let wanted = raw_type_name.to_lowercase();
    display_data
        .iter()
        .find(|(input_name, _)| input_name.to_lowercase() == wanted)
        .map(|(_, display)| display)
}

/// The display name for an agent type, given the raw type name from the
/// engine. If there is no `DisplayData` for the type yet, one is added with
/// the raw name and a sphere
/// (Python: `TrajectoryConverter._get_display_type_name_from_raw`).
pub fn get_display_type_name_from_raw(
    raw_type_name: &str,
    display_data: &mut IndexMap<String, DisplayData>,
) -> String {
    if let Some(display) = get_display_data_for_agent(raw_type_name, display_data) {
        return display.name.clone();
    }
    display_data.insert(
        raw_type_name.to_string(),
        DisplayData::new(raw_type_name, DisplayType::Sphere),
    );
    raw_type_name.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Python: test_trajectory_converter.py::test_get_display_data_for_agent
    #[test]
    fn display_data_lookup_ignores_case() {
        let mut display_data = IndexMap::new();
        display_data.insert(
            "Agent#State".to_string(),
            DisplayData::new("shown", DisplayType::Obj),
        );
        for key in ["Agent#State", "agent#state", "AGENT#STATE"] {
            assert_eq!(
                get_display_data_for_agent(key, &display_data).unwrap().name,
                "shown"
            );
        }
        assert!(get_display_data_for_agent("agent", &display_data).is_none());

        assert_eq!(
            get_display_type_name_from_raw("AGENT#state", &mut display_data),
            "shown"
        );
        assert_eq!(
            get_display_type_name_from_raw("other", &mut display_data),
            "other"
        );
        assert_eq!(
            display_data["other"],
            DisplayData::new("other", DisplayType::Sphere)
        );
    }

    #[test]
    fn progress_is_reported_in_steps() {
        let mut calls = Vec::new();
        {
            // The closure borrows `calls` mutably; the inner scope ends that
            // borrow so `calls` can be read again below.
            let mut progress = ProgressReporter::new(|fraction| calls.push(fraction), 0.25);
            for step in 1..=10 {
                progress.report(f64::from(step) / 10.0);
            }
            progress.report(5.0); // clamped to 1.0, which was already reported
        }
        assert_eq!(calls, vec![0.3, 0.6, 0.9]);
        ProgressReporter::none().report(0.5); // does nothing, must not panic
    }

    #[test]
    fn engine_input_options() {
        let mut input = EngineInput::with_file("data", InputFileData::new("abc").unwrap());
        input
            .options
            .insert("center".to_string(), Value::Bool(false));
        input.options.insert("n".to_string(), Value::from(2.5));
        assert!(!input.bool_option("center", true).unwrap());
        assert!(input.bool_option("absent", true).unwrap());
        assert!(input.bool_option("n", true).is_err());
        assert_eq!(input.number_option("n", 1.0).unwrap(), 2.5);
        assert!(input.take_file("data").is_ok());
        assert!(matches!(
            input.take_file("data"),
            Err(SimulariumError::MissingData(_))
        ));
    }
}
