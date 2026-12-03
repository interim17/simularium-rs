//! The desktop build target: native Rust behind a web view.
//!
//! Compare with crates/wasm/src/lib.rs. Both files expose the same operations
//! from simularium-core; only the transport differs:
//!   browser:  JS  -> WASM function call  (inside the page's sandbox)
//!   desktop:  JS  -> IPC message         -> this native process
//! packages/engine hides that difference from the React code.
//!
//! A conversion takes three kinds of call, mirroring the WASM `Conversion` class:
//!   1. `conversion_add_file`  once per input file (raw bytes, not JSON)
//!   2. `conversion_run`       the request as JSON; progress streams back
//!   3. `conversion_take_output` once per output file (raw bytes)
//!
//! Between calls, the files are kept in this process in a `Session`.

// On Windows release builds, do not also open a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Mutex;

use percent_encoding::percent_decode_str;
use simularium_core::{
    ConversionRequest, ConversionSummary, EngineDescription, InputFile, OutputFile,
    TrajectorySummary,
};
use tauri::State;
use tauri::ipc::{Channel, InvokeBody, Request, Response};

/// What this process remembers between the calls of one conversion.
#[derive(Default)]
struct Session {
    inputs: Vec<InputFile>,
    outputs: Vec<OutputFile>,
}

/// Tauri hands every command a reference to shared "managed state". Commands
/// can run on different threads at the same time, and Rust refuses to compile
/// code where two threads could modify the same data unguarded. A `Mutex`
/// ("mutual exclusion") is the guard: `.lock()` waits until no one else holds
/// it and returns exclusive access, released automatically when that value
/// goes out of scope.
type SessionState = Mutex<Session>;

/// Locks the session. Locking only fails if another thread panicked while
/// holding the lock ("poisoning"); we turn that into an error message
/// instead of panicking too.
fn lock(session: &SessionState) -> Result<std::sync::MutexGuard<'_, Session>, String> {
    session
        .lock()
        .map_err(|_| "the conversion session is unusable; restart the app".to_string())
}

/// `#[tauri::command]` makes a function callable from the front end as
/// `invoke("core_version")`. Arguments and return values are converted with
/// serde, so any `Serialize`/`Deserialize` type just works.
#[tauri::command]
fn core_version() -> String {
    simularium_core::VERSION.to_string()
}

#[tauri::command]
fn list_engines() -> Vec<EngineDescription> {
    simularium_core::list_engines()
}

/// Called as `invoke("conversion_add_file", bytes, { headers: { key, name } })`.
///
/// Normally Tauri encodes arguments as JSON, which would turn a 100 MB file
/// into a 400 MB array of numbers. Passing a `Uint8Array` as the whole
/// payload sends it as raw bytes instead; the small text arguments ride
/// along as headers (percent-encoded, since headers must be plain ASCII).
///
/// An `Err` becomes a rejected promise on the JS side. Tauri needs the error
/// to be serializable, so errors are plain message strings here.
#[tauri::command]
fn conversion_add_file(
    request: Request<'_>,
    session: State<'_, SessionState>,
) -> Result<(), String> {
    let header = |name: &str| -> Result<String, String> {
        let value = request
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .ok_or_else(|| format!("missing '{name}' header"))?;
        Ok(percent_decode_str(value).decode_utf8_lossy().into_owned())
    };
    // `InvokeBody` is an enum: the payload is either JSON or raw bytes.
    let InvokeBody::Raw(contents) = request.body() else {
        return Err("file contents should be sent as raw bytes".to_string());
    };
    lock(&session)?.inputs.push(InputFile {
        key: header("key")?,
        name: header("name")?,
        contents: contents.clone(),
    });
    Ok(())
}

/// Forgets any files from an earlier, abandoned conversion.
#[tauri::command]
fn conversion_reset(session: State<'_, SessionState>) -> Result<(), String> {
    *lock(&session)? = Session::default();
    Ok(())
}

/// Called as `invoke("conversion_run", { request, onProgress })`.
///
/// `(async)` runs this command on a background thread, so a long conversion
/// does not freeze the window. `Channel` is a one-way stream back to the
/// front end: each `send` arrives in JS as a call to `onProgress.onmessage`.
#[tauri::command(async)]
fn conversion_run(
    request: ConversionRequest,
    on_progress: Channel<f64>,
    session: State<'_, SessionState>,
) -> Result<ConversionSummary, String> {
    // Take the inputs out of the session (leaving an empty list) and release
    // the lock right away: the conversion itself must not hold it.
    let inputs = std::mem::take(&mut lock(&session)?.inputs);

    let output = simularium_core::convert(request, inputs, |fraction| {
        // If the window closed mid-conversion there is no one to tell.
        let _ = on_progress.send(fraction);
    })
    .map_err(|error| error.to_string())?;

    lock(&session)?.outputs = output.files;
    Ok(output.summary)
}

/// Called as `invoke("conversion_take_output", { index })`. Resolves to an
/// `ArrayBuffer`: `Response` sends raw bytes back, again skipping JSON.
#[tauri::command]
fn conversion_take_output(
    index: usize,
    session: State<'_, SessionState>,
) -> Result<Response, String> {
    let mut session = lock(&session)?;
    let file = session
        .outputs
        .get_mut(index)
        .ok_or_else(|| format!("output file {index} does not exist"))?;
    // Move the bytes out so they are not kept in memory twice.
    Ok(Response::new(std::mem::take(&mut file.contents)))
}

/// Called as `invoke("describe_file", bytes)`.
#[tauri::command(async)]
fn describe_file(request: Request<'_>) -> Result<TrajectorySummary, String> {
    let InvokeBody::Raw(contents) = request.body() else {
        return Err("file contents should be sent as raw bytes".to_string());
    };
    simularium_core::describe_file(contents.clone()).map_err(|error| error.to_string())
}

fn main() {
    tauri::Builder::default()
        // Create the shared state every command can ask for.
        .manage(SessionState::default())
        // Register which functions the web view is allowed to call.
        .invoke_handler(tauri::generate_handler![
            core_version,
            list_engines,
            conversion_add_file,
            conversion_reset,
            conversion_run,
            conversion_take_output,
            describe_file,
        ])
        // `generate_context!` embeds tauri.conf.json and the icons at compile time.
        .run(tauri::generate_context!())
        // `.expect` = unwrap with a custom panic message. If the window system
        // cannot start there is nothing sensible left to do but crash.
        .expect("error while running the Tauri application");
}
