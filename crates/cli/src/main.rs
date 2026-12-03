//! `simularium`: the command-line build target.
//!
//! Try it:
//!   cargo run -p simularium-cli -- engines
//!   cargo run -p simularium-cli -- convert smoldyn path/to/modelout.txt -o out.simularium
//!   cargo run -p simularium-cli -- info out.simularium
//!   cargo run -p simularium-cli -- --help
//!
//! (Everything after the bare `--` is passed to our program instead of cargo.)
//!
//! This file only does what is specific to a terminal: parse flags, read and
//! write files, print. The work happens in `simularium-core`, the same code
//! the browser and desktop targets call.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

// `anyhow` is the usual error crate for *applications*: `anyhow::Result<T>`
// can hold any error type, and `.context(...)` adds a "while doing X" note.
// Libraries (like simularium-core) define precise error enums instead.
use anyhow::{Context, Result, anyhow, bail};
use clap::{Parser, Subcommand};
use simularium_core::{
    ConversionRequest, InputFile, OutputFormat, UnitRequest, convert, describe_file, list_engines,
};

/// clap builds the whole argument parser, `--help` text included, from this
/// struct. The doc comments become the help text.
#[derive(Parser)]
#[command(
    name = "simularium",
    version,
    about = "Convert simulation output to .simularium files"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// One enum variant per subcommand, each with its own arguments.
#[derive(Subcommand)]
enum Command {
    /// List the simulation engines that can be converted, with their inputs and options
    Engines,
    /// Convert a simulation engine's output to a .simularium file
    Convert {
        /// Engine id, as shown by `simularium engines`
        engine: String,
        /// Input file. Use KEY=PATH when the engine takes several inputs;
        /// a bare PATH is assigned to the engine's first input. A directory
        /// stands for every file in it.
        #[arg(required = true)]
        files: Vec<String>,
        /// Engine option as KEY=VALUE (VALUE is JSON: true, 1.5, "text"). Repeatable.
        #[arg(long = "option", short = 'O', value_name = "KEY=VALUE")]
        options: Vec<String>,
        /// JSON file with box size, title and camera settings
        #[arg(long, value_name = "FILE")]
        meta: Option<PathBuf>,
        /// JSON file mapping raw agent type names to display settings
        #[arg(long, value_name = "FILE")]
        display: Option<PathBuf>,
        /// Time unit of the input, e.g. s, ns
        #[arg(long)]
        time_unit: Option<String>,
        /// Spatial unit of the input, e.g. m, nm, micron
        #[arg(long)]
        spatial_unit: Option<String>,
        /// Write JSON instead of the default binary format
        #[arg(long)]
        json: bool,
        /// Print how long the conversion itself took (excluding reading and
        /// writing files), as `convert_ms=<number>` on stdout
        #[arg(long)]
        timing: bool,
        /// Output file. `Option<T>` is Rust's "T or nothing" (no null/undefined).
        #[arg(short, long, default_value = "out.simularium")]
        output: PathBuf,
    },
    /// Print a summary of a .simularium file (JSON or binary)
    Info {
        /// Path to a .simularium file
        file: PathBuf,
    },
}

/// `main` may return a `Result`. On `Err`, Rust prints the error and exits
/// with a non-zero status code, which is exactly what a CLI should do.
fn main() -> Result<()> {
    let cli = Cli::parse(); // exits with a usage message on bad arguments

    // `match` is a `switch` that must cover every variant and can unpack the
    // data inside each one.
    match cli.command {
        Command::Engines => print_engines(),
        Command::Convert {
            engine,
            files,
            options,
            meta,
            display,
            time_unit,
            spatial_unit,
            json,
            timing,
            output,
        } => {
            let request = ConversionRequest {
                options: Some(parse_options(&options)?),
                meta_data: meta.as_deref().map(read_json).transpose()?,
                display_data: match display.as_deref().map(read_json).transpose()? {
                    None => None,
                    Some(serde_json::Value::Object(map)) => Some(map),
                    Some(_) => bail!("the --display file should contain a JSON object"),
                },
                time_units: time_unit.map(|name| UnitRequest {
                    name,
                    magnitude: 1.0,
                }),
                spatial_units: spatial_unit.map(|name| UnitRequest {
                    name,
                    magnitude: 1.0,
                }),
                output: Some(if json {
                    OutputFormat::Json
                } else {
                    OutputFormat::Binary
                }),
                output_name: None, // we name the file ourselves, below
                engine: engine.clone(),
            };
            let inputs = read_inputs(&engine, &files)?;

            // Draw a one-line progress indicator on stderr. `\r` returns to
            // the start of the line so each update overwrites the last.
            // `Instant` is a monotonic clock: unlike the wall clock it never
            // jumps backwards, so it is the right tool for measuring durations.
            let started = std::time::Instant::now();
            let result = convert(request, inputs, |fraction| {
                eprint!("\rConverting… {:3.0}%", fraction * 100.0);
                let _ = std::io::stderr().flush();
            });
            let elapsed = started.elapsed();
            eprintln!();
            // `?` converts the core crate's `CoreError` into an `anyhow::Error`.
            let result = result?;

            for (index, file) in result.files.iter().enumerate() {
                let path = numbered(&output, index, result.files.len());
                fs::write(&path, &file.contents)
                    .with_context(|| format!("could not write {}", path.display()))?;
                eprintln!("Wrote {} ({} bytes)", path.display(), file.contents.len());
            }
            if timing {
                println!("convert_ms={:.3}", elapsed.as_secs_f64() * 1000.0);
            }
            let trajectory = &result.summary.trajectory;
            eprintln!(
                "{} frames, up to {} agents, {} agent types",
                trajectory.frame_count,
                trajectory.max_agents,
                trajectory.agent_types.len()
            );
        }
        Command::Info { file } => {
            let contents =
                fs::read(&file).with_context(|| format!("could not read {}", file.display()))?;
            let summary = describe_file(contents)
                .with_context(|| format!("{} is not a .simularium file", file.display()))?;

            println!("File:          {}", file.display());
            if !summary.title.is_empty() {
                println!("Title:         {}", summary.title);
            }
            println!("Frames:        {}", summary.frame_count);
            println!(
                "Time:          {} to {} {}",
                summary.start_time, summary.end_time, summary.time_unit
            );
            println!("Max agents:    {}", summary.max_agents);
            println!(
                "Box size:      {} x {} x {} {}",
                summary.box_size[0], summary.box_size[1], summary.box_size[2], summary.spatial_unit
            );
            println!("Plots:         {}", summary.plot_count);
            println!("Agent types:   {}", summary.agent_types.len());
            for name in &summary.agent_types {
                println!("  {name}");
            }
        }
    }
    Ok(())
}

fn print_engines() {
    for engine in list_engines() {
        println!("{}  ({})", engine.id, engine.name);
        println!("  {}", engine.description);
        for file in &engine.input_files {
            let need = if file.required {
                "required"
            } else {
                "optional"
            };
            println!("  input  {:<18} {need}: {}", file.key, file.description);
        }
        for option in &engine.options {
            println!(
                "  option {:<18} default {}: {}",
                option.key, option.default, option.description
            );
        }
        println!();
    }
}

/// Reads the input files named on the command line.
/// `&[String]` is a borrowed view ("slice") of the Vec: read-only, no copy.
fn read_inputs(engine_id: &str, arguments: &[String]) -> Result<Vec<InputFile>> {
    let engine = list_engines()
        .into_iter()
        .find(|engine| engine.id == engine_id)
        .ok_or_else(|| {
            anyhow!("unknown engine '{engine_id}'; run `simularium engines` for the list")
        })?;
    let known_keys: Vec<&str> = engine
        .input_files
        .iter()
        .map(|file| file.key.as_str())
        .collect();

    let mut inputs = Vec::new();
    for argument in arguments {
        // `KEY=PATH` if the part before `=` is one of the engine's keys,
        // otherwise the whole argument is a path for the first input.
        let (key, path) = match argument.split_once('=') {
            Some((key, path)) if known_keys.contains(&key) => (key, path),
            _ => match known_keys.first() {
                Some(first) => (*first, argument.as_str()),
                None => bail!("{} takes no input files", engine.name),
            },
        };
        // A directory means "every file in it", which is how engines that
        // write one file per timestep (PhysiCell, NERDSS) are usually given.
        let mut paths: Vec<PathBuf> = if Path::new(path).is_dir() {
            fs::read_dir(path)
                .with_context(|| format!("could not list {path}"))?
                // Each entry is a `Result`; `filter_map(Result::ok)` keeps the
                // readable ones and unwraps them in one step.
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.is_file())
                .collect()
        } else {
            vec![PathBuf::from(path)]
        };
        paths.sort(); // directory listings come in no particular order
        for path in paths {
            let contents =
                fs::read(&path).with_context(|| format!("could not read {}", path.display()))?;
            // Converters that take many files tell them apart by file name,
            // so pass the name without its directory.
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            inputs.push(InputFile {
                key: key.to_string(),
                name,
                contents,
            });
        }
    }
    Ok(inputs)
}

/// Turns `["center=false", "scale=2"]` into a JSON object.
fn parse_options(pairs: &[String]) -> Result<serde_json::Map<String, serde_json::Value>> {
    let mut options = serde_json::Map::new();
    for pair in pairs {
        let (key, value) = pair
            .split_once('=')
            .ok_or_else(|| anyhow!("option '{pair}' should look like KEY=VALUE"))?;
        // Accept JSON (`true`, `1.5`, `"x"`); anything else is taken as text,
        // so `--option name=actin` works without shell-escaped quotes.
        let value = serde_json::from_str(value)
            .unwrap_or_else(|_| serde_json::Value::String(value.to_string()));
        options.insert(key.to_string(), value);
    }
    Ok(options)
}

fn read_json(path: &Path) -> Result<serde_json::Value> {
    let text =
        fs::read_to_string(path).with_context(|| format!("could not read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("{} is not valid JSON", path.display()))
}

/// `out.simularium` for a single file; `out_0.simularium`, `out_1.simularium`
/// when a large binary trajectory is split.
fn numbered(path: &Path, index: usize, count: usize) -> PathBuf {
    if count == 1 {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("out");
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("simularium");
    path.with_file_name(format!("{stem}_{index}.{extension}"))
}
