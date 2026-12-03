//! Running a conversion: request + input files in, output files + summary out.

use crate::describe::TrajectorySummary;
use crate::error::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use simulariumio::{
    DisplayData, Engine, EngineInput, InputFileData, MetaData, ProgressReporter,
    TrajectoryConverter, UnitData,
};
use ts_rs::TS;

/// Which flavour of `.simularium` file to write.
///
/// An enum with no data in its variants is like a TypeScript string union:
/// with `rename_all = "lowercase"` it travels as `"json"` or `"binary"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum OutputFormat {
    /// Human-readable, larger.
    Json,
    /// Compact and faster to load. `#[default]` makes this `OutputFormat::default()`.
    #[default]
    Binary,
}

/// A unit such as "nanometers" or "10 seconds".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UnitRequest {
    /// For example `"nm"`, `"s"`, `"micron"`.
    pub name: String,
    /// Multiplier on the unit. Usually 1.
    pub magnitude: f64,
}

/// Everything about a conversion except the files themselves.
///
/// `#[serde(default)]` on a field means "if the key is missing, use the
/// type's default" (empty map, `None`, ...), so a minimal request is just
/// `{ "engine": "smoldyn" }`. `#[ts(optional)]` mirrors that in the generated
/// TypeScript by marking the property with `?`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConversionRequest {
    /// An engine id from [`crate::list_engines`].
    pub engine: String,
    /// Engine-specific options, keyed as that engine's description says.
    #[serde(default)]
    #[ts(optional)]
    pub options: Option<Map<String, Value>>,
    /// Box size, title, camera and model info, in the same shape Python's
    /// `MetaData.from_dict` accepts: `{ "size": {"x": 100, "y": 100, "z": 100},
    /// "trajectoryTitle": "...", "scaleFactor": 1.0, ... }`.
    #[serde(default)]
    #[ts(optional)]
    pub meta_data: Option<Value>,
    /// How to draw each agent type, keyed by the engine's raw type name:
    /// `{ "<raw name>": { "name": "...", "displayType": "SPHERE",
    /// "radius": 1.0, "color": "#ff0000", "url": "..." } }`.
    #[serde(default)]
    #[ts(optional)]
    pub display_data: Option<Map<String, Value>>,
    /// `None` uses the engine's default (usually seconds).
    #[serde(default)]
    #[ts(optional)]
    pub time_units: Option<UnitRequest>,
    /// `None` uses the engine's default (usually meters).
    #[serde(default)]
    #[ts(optional)]
    pub spatial_units: Option<UnitRequest>,
    /// Defaults to binary.
    #[serde(default)]
    #[ts(optional)]
    pub output: Option<OutputFormat>,
    /// Base name for the output file, without extension. Defaults to the engine id.
    #[serde(default)]
    #[ts(optional)]
    pub output_name: Option<String>,
}

/// One input file. Deliberately not serializable: file contents travel as raw
/// bytes next to the request, never inside JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct InputFile {
    /// Which of the engine's inputs this is (see `InputFileDescription::key`).
    /// Inputs marked `multiple` accept several files with the same key.
    pub key: String,
    /// The original file name, for error messages.
    pub name: String,
    pub contents: Vec<u8>,
}

/// One output file.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputFile {
    pub name: String,
    pub contents: Vec<u8>,
}

/// What a conversion produced, apart from the bytes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConversionSummary {
    pub engine: String,
    pub format: OutputFormat,
    /// Names of the output files. More than one only when a binary
    /// trajectory is too large for a single file.
    pub file_names: Vec<String>,
    /// Total size of the output in bytes. (`f64` because JavaScript numbers
    /// cannot hold a full `u64`, and a float is exact up to 9 petabytes.)
    pub output_bytes: f64,
    pub trajectory: TrajectorySummary,
}

/// The result of [`convert`].
#[derive(Debug, Clone, PartialEq)]
pub struct ConversionOutput {
    pub summary: ConversionSummary,
    pub files: Vec<OutputFile>,
}

/// Converts a simulation engine's output files into `.simularium` file(s).
///
/// `files` is taken by value (not `&[InputFile]`): the conversion consumes
/// the bytes, so taking ownership lets them be moved into the converter
/// instead of copied. A caller that still needs them afterwards can `.clone()`.
///
/// `on_progress` is called with a fraction between 0 and 1 as the work
/// advances. `impl FnMut(f64)` accepts any closure with that shape; pass
/// `|_| {}` to ignore progress.
pub fn convert(
    request: ConversionRequest,
    files: Vec<InputFile>,
    on_progress: impl FnMut(f64),
) -> Result<ConversionOutput, CoreError> {
    let engine = Engine::from_id(&request.engine)
        .ok_or_else(|| CoreError::UnknownEngine(request.engine.clone()))?;

    // Translate our JSON-shaped request into the library's typed input.
    let mut input = EngineInput::default();
    for file in files {
        // `find` returns the first matching spec, or `None`.
        let Some(spec) = engine
            .info()
            .input_files
            .iter()
            .find(|spec| spec.key == file.key)
        else {
            return Err(CoreError::BadRequest(format!(
                "{} has no input called '{}' (file '{}')",
                engine.name(),
                file.key,
                file.name
            )));
        };
        // An input that stands for many files (one per timestep, say) keeps
        // each of them under its own map key: "<key>/<file name>".
        let map_key = if spec.multiple {
            format!("{}/{}", file.key, file.name)
        } else {
            file.key
        };
        let contents = InputFileData::new(file.contents)?.with_path(file.name.clone());
        if input.files.insert(map_key, contents).is_some() {
            return Err(CoreError::BadRequest(if spec.multiple {
                format!("two files are both called '{}'", file.name)
            } else {
                format!("'{}' takes one file, but more than one was given", spec.key)
            }));
        }
    }
    // `as_ref()` turns `&Option<Value>` into `Option<&Value>`: borrow what is
    // inside without taking it out.
    input.meta_data = MetaData::from_dict(request.meta_data.as_ref())?;
    if let Some(display_data) = request.display_data {
        for (raw_name, info) in &display_data {
            input
                .display_data
                .insert(raw_name.clone(), DisplayData::from_dict(info)?);
        }
    }
    input.time_units = to_unit(request.time_units)?;
    input.spatial_units = to_unit(request.spatial_units)?;
    input.options = request.options.unwrap_or_default();

    // Conversion is the first 90% of the progress bar, writing the last 10%.
    let mut on_progress = on_progress;
    let converter = {
        // The reporter borrows `on_progress` mutably. The braces end that
        // borrow so the closure can be called directly again afterwards.
        let mut progress = ProgressReporter::new(|fraction| on_progress(fraction * 0.9), 0.01);
        TrajectoryConverter::from_engine(engine, input, &mut progress)?
    };
    on_progress(0.9);

    let format = request.output.unwrap_or_default();
    let base_name = request
        .output_name
        .unwrap_or_else(|| engine.id().to_string());
    let files: Vec<OutputFile> = match format {
        OutputFormat::Json => vec![OutputFile {
            name: format!("{base_name}.simularium"),
            // `into_bytes` reuses the String's buffer: no copy.
            contents: converter.to_json(true)?.into_bytes(),
        }],
        OutputFormat::Binary => {
            let chunks = converter.to_binary(true)?;
            let single = chunks.len() == 1;
            chunks
                .into_iter()
                .enumerate()
                .map(|(index, contents)| OutputFile {
                    name: if single {
                        format!("{base_name}.simularium")
                    } else {
                        format!("{base_name}_{index}.simularium")
                    },
                    contents,
                })
                .collect()
        }
    };
    on_progress(1.0);

    Ok(ConversionOutput {
        summary: ConversionSummary {
            engine: engine.id().to_string(),
            format,
            file_names: files.iter().map(|file| file.name.clone()).collect(),
            output_bytes: files.iter().map(|file| file.contents.len()).sum::<usize>() as f64,
            trajectory: TrajectorySummary::of(converter.data()),
        },
        files,
    })
}

fn to_unit(unit: Option<UnitRequest>) -> Result<Option<UnitData>, CoreError> {
    // `Option<Result<..>>::transpose()` flips to `Result<Option<..>>`, which
    // is the shape `?` and our return type want.
    Ok(unit
        .map(|unit| UnitData::new(&unit.name, unit.magnitude))
        .transpose()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A tiny Smoldyn output: two frames of two molecules.
    const SMOLDYN: &str = "0 2\nS(solution) 1.0 2.0 3.0 100\nE(front) 4.0 5.0 6.0 101\n\
                           1 2\nS(solution) 1.5 2.5 3.5 100\nE(front) 4.5 5.5 6.5 101\n";

    fn smoldyn_file() -> Vec<InputFile> {
        let key = crate::list_engines()
            .into_iter()
            .find(|engine| engine.id == "smoldyn")
            .expect("smoldyn is registered")
            .input_files[0]
            .key
            .clone();
        vec![InputFile {
            key,
            name: "out.txt".to_string(),
            contents: SMOLDYN.as_bytes().to_vec(),
        }]
    }

    #[test]
    fn converts_to_binary_and_json_and_reads_them_back() {
        for format in [OutputFormat::Binary, OutputFormat::Json] {
            let request = ConversionRequest {
                engine: "smoldyn".to_string(),
                output: Some(format),
                output_name: Some("demo".to_string()),
                ..Default::default()
            };
            let mut reported = Vec::new();
            let output =
                convert(request, smoldyn_file(), |fraction| reported.push(fraction)).unwrap();

            assert_eq!(output.summary.file_names, ["demo.simularium"]);
            assert_eq!(output.summary.trajectory.frame_count, 2);
            assert_eq!(output.summary.trajectory.max_agents, 2);
            assert_eq!(reported.last(), Some(&1.0));

            // The output must be a file our own reader accepts.
            let summary = crate::describe_file(output.files[0].contents.clone()).unwrap();
            assert_eq!(summary, output.summary.trajectory);
        }
    }

    #[test]
    fn request_json_only_needs_an_engine() {
        let request: ConversionRequest =
            serde_json::from_str(r#"{ "engine": "smoldyn" }"#).unwrap();
        assert_eq!(request.output, None);
        assert!(convert(request, smoldyn_file(), |_| {}).is_ok());
    }

    #[test]
    fn bad_requests_are_errors_with_useful_messages() {
        let unknown = ConversionRequest {
            engine: "nope".to_string(),
            ..Default::default()
        };
        assert_eq!(
            convert(unknown, vec![], |_| {}).unwrap_err().to_string(),
            "unknown engine 'nope'"
        );

        let request = ConversionRequest {
            engine: "smoldyn".to_string(),
            ..Default::default()
        };
        let stray = vec![InputFile {
            key: "wrong".to_string(),
            name: "a.txt".to_string(),
            contents: vec![],
        }];
        assert!(
            convert(request.clone(), stray, |_| {})
                .unwrap_err()
                .to_string()
                .contains("no input called 'wrong'")
        );

        // No files at all: the library reports the missing input.
        assert!(matches!(
            convert(request, vec![], |_| {}),
            Err(CoreError::Conversion(_))
        ));
    }
}
