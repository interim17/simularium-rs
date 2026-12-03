//! `simularium`: the command-line build target.
//!
//! Try it:
//!   cargo run -p simularium-cli -- generate --agents 20 --frames 50 -o demo.simularium.json
//!   cargo run -p simularium-cli -- info demo.simularium.json
//!   cargo run -p simularium-cli -- --help
//!
//! (Everything after the bare `--` is passed to our program instead of cargo.)

use std::fs;
use std::path::PathBuf;

// `anyhow` is the usual error crate for *applications*: `anyhow::Result<T>`
// can hold any error type, and `.context(...)` adds a "while doing X" note.
// Libraries (like simularium-core) define precise error enums instead.
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use simularium_core::{PackedTrajectory, SimParams, generate};

/// clap builds the whole argument parser, `--help` text included, from this
/// struct. The doc comments become the help text.
#[derive(Parser)]
#[command(
    name = "simularium",
    version,
    about = "Generate and inspect toy Simularium trajectories"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// One enum variant per subcommand, each with its own arguments.
#[derive(Subcommand)]
enum Command {
    /// Run the random-walk simulation and write it as JSON
    Generate {
        /// Number of agents
        #[arg(long, default_value_t = SimParams::default().agent_count)]
        agents: u32,
        /// Number of frames
        #[arg(long, default_value_t = SimParams::default().frame_count)]
        frames: u32,
        /// Simulated seconds per frame
        #[arg(long, default_value_t = SimParams::default().time_step)]
        time_step: f32,
        /// Edge length of the bounding box
        #[arg(long, default_value_t = SimParams::default().box_size)]
        box_size: f32,
        /// Random seed (same seed, same output)
        #[arg(long, default_value_t = SimParams::default().seed)]
        seed: u32,
        /// Output file. Prints to the terminal when omitted.
        /// `Option<T>` is Rust's "T or nothing" (there is no null/undefined).
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Print a summary of a trajectory file
    Info {
        /// Path to a JSON file written by `generate`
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
        Command::Generate {
            agents,
            frames,
            time_step,
            box_size,
            seed,
            output,
        } => {
            let params = SimParams {
                agent_count: agents,
                frame_count: frames,
                time_step,
                box_size,
                seed,
            };
            // `?` converts the core crate's `SimError` into an `anyhow::Error`
            // automatically and returns early if there is one.
            let trajectory = generate(&params)?;
            let json = serde_json::to_string(&trajectory.to_packed())?;

            // `match` on an Option: the "is it there?" check cannot be skipped.
            match output {
                Some(path) => {
                    fs::write(&path, &json)
                        .with_context(|| format!("could not write {}", path.display()))?;
                    // eprintln! writes to stderr, keeping stdout clean for data.
                    eprintln!(
                        "Wrote {} frames of {} agents to {} ({} bytes)",
                        frames,
                        agents,
                        path.display(),
                        json.len()
                    );
                }
                None => println!("{json}"),
            }
        }
        Command::Info { file } => {
            let json = fs::read_to_string(&file)
                .with_context(|| format!("could not read {}", file.display()))?;
            // The type annotation tells serde what to parse the JSON *into*.
            let trajectory: PackedTrajectory = serde_json::from_str(&json)
                .with_context(|| format!("{} is not a trajectory file", file.display()))?;
            let info = &trajectory.info;

            println!("File:        {}", file.display());
            println!("Core:        simularium-core {}", info.core_version);
            println!("Agents:      {}", info.agent_count);
            println!("Frames:      {}", info.frame_count);
            println!(
                "Duration:    {:.1} s",
                info.frame_count as f32 * info.time_step
            );
            println!("Box size:    {}", info.box_size);
            println!("Agent types:");
            for agent_type in &info.agent_types {
                println!(
                    "  {} {:<8} radius {:<4} color {}",
                    agent_type.id, agent_type.name, agent_type.radius, agent_type.color
                );
            }
        }
    }
    Ok(())
}
