//! The desktop build target: native Rust behind a web view.
//!
//! Compare with crates/wasm/src/lib.rs. Both files expose the same two
//! operations from simularium-core; only the transport differs:
//!   browser:  JS  -> WASM function call   (same thread, shared memory)
//!   desktop:  JS  -> IPC message as JSON  -> this native process
//! packages/engine hides that difference from the React code.

// On Windows release builds, do not also open a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use simularium_core::{PackedTrajectory, SimParams, generate};

/// `#[tauri::command]` makes a function callable from the front end as
/// `invoke("core_version")`. Arguments and return values are converted with
/// serde, so any `Serialize`/`Deserialize` type just works.
#[tauri::command]
fn core_version() -> String {
    simularium_core::VERSION.to_string()
}

/// Called as `invoke("generate_trajectory", { params })`.
///
/// An `Err` becomes a rejected promise on the JS side. Tauri needs the error
/// to be serializable, so we convert our `SimError` to its message string.
#[tauri::command]
fn generate_trajectory(params: SimParams) -> Result<PackedTrajectory, String> {
    generate(&params)
        .map(|trajectory| trajectory.to_packed()) // transform the Ok value
        .map_err(|error| error.to_string()) //        transform the Err value
}

fn main() {
    tauri::Builder::default()
        // Register which functions the web view is allowed to call.
        .invoke_handler(tauri::generate_handler![core_version, generate_trajectory])
        // `generate_context!` embeds tauri.conf.json and the icons at compile time.
        .run(tauri::generate_context!())
        // `.expect` = unwrap with a custom panic message. If the window system
        // cannot start there is nothing sensible left to do but crash.
        .expect("error while running the Tauri application");
}
