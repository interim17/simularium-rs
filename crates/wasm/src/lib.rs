//! WebAssembly bindings: the seam between Rust and TypeScript in the browser.
//!
//! WASM itself can only pass numbers across the boundary. `wasm-bindgen` hides
//! that: every item marked `#[wasm_bindgen]` gets a generated JavaScript
//! wrapper (plus a `.d.ts`), and strings, arrays, objects and classes are
//! converted for us.
//!
//! Two ways of moving data are used here:
//! 1. **Structured data** (the request, engine descriptions, the summary)
//!    goes through `serde` and arrives as plain JS objects.
//! 2. **Bulk bytes** (input and output files) cross as `Uint8Array`: one
//!    memory copy, no parsing, and never through JSON.
//!
//! This crate contains no logic of its own; it adapts `simularium-core`.
//! `packages/engine` runs it inside a Web Worker so a long conversion never
//! freezes the page.

use simularium_core::{ConversionOutput, ConversionRequest, InputFile};
use wasm_bindgen::prelude::*;

/// Runs once, automatically, when the module is instantiated.
#[wasm_bindgen(start)]
pub fn start() {
    // Without this, a Rust panic in the browser only says "unreachable
    // executed". With it, the real message and location go to console.error.
    console_error_panic_hook::set_once();
}

/// Exported to JS as `coreVersion(): string`.
#[wasm_bindgen(js_name = coreVersion)]
pub fn core_version() -> String {
    simularium_core::VERSION.to_string()
}

/// `listEngines()` in JS: an array of `EngineDescription` objects.
#[wasm_bindgen(js_name = listEngines)]
pub fn list_engines() -> Result<JsValue, JsError> {
    Ok(serde_wasm_bindgen::to_value(
        &simularium_core::list_engines(),
    )?)
}

/// `describeFile(bytes)` in JS: a `TrajectorySummary` of a .simularium file.
///
/// `Vec<u8>` as a parameter means JS passes a `Uint8Array` and its contents
/// are copied into WASM memory, where Rust then owns them.
#[wasm_bindgen(js_name = describeFile)]
pub fn describe_file(contents: Vec<u8>) -> Result<JsValue, JsError> {
    let summary = simularium_core::describe_file(contents)?;
    Ok(serde_wasm_bindgen::to_value(&summary)?)
}

/// A conversion being set up, exposed to JS as a class:
///
/// ```js
/// const conversion = new Conversion({ engine: "smoldyn" });
/// conversion.addFile("file", "modelout.txt", bytes);
/// const result = conversion.run((fraction) => ...);
/// ```
///
/// JS only holds a small *handle*; the request and the file bytes live in
/// WASM memory on the Rust side.
#[wasm_bindgen]
pub struct Conversion {
    // Private fields: invisible to JS. Only the methods below are exported.
    request: ConversionRequest,
    files: Vec<InputFile>,
}

#[wasm_bindgen]
impl Conversion {
    /// `JsValue` is "any JS value". We immediately convert it into our typed
    /// `ConversionRequest`; if the object has the wrong shape the conversion
    /// fails and `?` turns the failure into a thrown JS `Error`. Returning
    /// `Result<_, JsError>` is how a Rust function "throws" to JavaScript.
    #[wasm_bindgen(constructor)]
    pub fn new(request: JsValue) -> Result<Conversion, JsError> {
        // serde-wasm-bindgen hands a JS `undefined` property to serde as a
        // missing key, so optional request fields can simply be left out.
        let request: ConversionRequest = serde_wasm_bindgen::from_value(request)?;
        Ok(Conversion {
            request,
            files: Vec::new(),
        })
    }

    /// Adds one input file. `key` says which of the engine's inputs it is.
    #[wasm_bindgen(js_name = addFile)]
    pub fn add_file(&mut self, key: String, name: String, contents: Vec<u8>) {
        self.files.push(InputFile {
            key,
            name,
            contents,
        });
    }

    /// Runs the conversion.
    ///
    /// Taking `self` by value (not `&self`) *consumes* the object: Rust moves
    /// the request and files into the conversion without copying, and the JS
    /// handle is invalidated, so there is nothing left to `free()`.
    ///
    /// `on_progress`, if given, is called with a number from 0 to 1.
    pub fn run(self, on_progress: Option<js_sys::Function>) -> Result<ConversionResult, JsError> {
        let output = simularium_core::convert(self.request, self.files, |fraction| {
            if let Some(callback) = &on_progress {
                // Calling into JS can throw; a failing progress callback
                // should not abort the conversion, so the result is ignored.
                let _ = callback.call1(&JsValue::NULL, &JsValue::from_f64(fraction));
            }
        })?;
        Ok(ConversionResult { output })
    }
}

/// The outcome of a conversion. Lives in WASM memory until JS calls `free()`.
#[wasm_bindgen]
pub struct ConversionResult {
    output: ConversionOutput,
}

#[wasm_bindgen]
impl ConversionResult {
    /// `result.summary` in JS: a `ConversionSummary` object.
    #[wasm_bindgen(getter)]
    pub fn summary(&self) -> Result<JsValue, JsError> {
        Ok(serde_wasm_bindgen::to_value(&self.output.summary)?)
    }

    /// `result.takeFile(i)` in JS: the bytes of output file `i` as a
    /// `Uint8Array`. "Take" because the bytes are moved out of this object
    /// (`std::mem::take` leaves an empty Vec behind), so WASM memory holds
    /// one copy while they are copied to JS, not two. Call it once per file.
    #[wasm_bindgen(js_name = takeFile)]
    pub fn take_file(&mut self, index: u32) -> Result<Vec<u8>, JsError> {
        // `.get_mut()` returns an Option instead of panicking on a bad index;
        // `.ok_or_else(...)` turns the None case into an error.
        let file = self
            .output
            .files
            .get_mut(index as usize)
            .ok_or_else(|| JsError::new(&format!("output file {index} does not exist")))?;
        Ok(std::mem::take(&mut file.contents))
    }
}
