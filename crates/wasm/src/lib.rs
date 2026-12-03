//! WebAssembly bindings: the seam between Rust and TypeScript in the browser.
//!
//! WASM itself can only pass numbers across the boundary. `wasm-bindgen` hides
//! that: every item marked `#[wasm_bindgen]` gets a generated JavaScript
//! wrapper (plus a `.d.ts`), and strings, arrays, objects and classes are
//! converted for us.
//!
//! Two ways of moving data are shown here, because the real port needs both:
//! 1. **Structured data** (parameters, metadata) goes through `serde`, the
//!    same as JSON would, and arrives as plain JS objects.
//! 2. **Bulk numbers** (agent positions) are returned as `Vec<f32>`, which
//!    arrives in JS as a `Float32Array`: one memory copy, no parsing.

use simularium_core::{SimParams, Trajectory, generate};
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

/// A trajectory that lives in WASM memory, exposed to JS as a class.
///
/// JS only holds a small *handle* (a pointer); the data stays on the Rust
/// side. Rust has no garbage collector, so JS must call `.free()` when it is
/// done, or the memory is never returned. (The generated class also supports
/// `using` / `Symbol.dispose` for that.)
#[wasm_bindgen]
pub struct WasmTrajectory {
    // Private field: invisible to JS. Only the methods below are exported.
    inner: Trajectory,
}

#[wasm_bindgen]
impl WasmTrajectory {
    /// `new WasmTrajectory(params)` in JS.
    ///
    /// `JsValue` is "any JS value". We immediately convert it into our typed
    /// `SimParams`; if the object has the wrong shape the conversion fails and
    /// `?` turns the failure into a thrown JS `Error`. Returning
    /// `Result<_, JsError>` is how a Rust function "throws" to JavaScript.
    #[wasm_bindgen(constructor)]
    pub fn new(params: JsValue) -> Result<WasmTrajectory, JsError> {
        let params: SimParams = serde_wasm_bindgen::from_value(params)?;
        let inner = generate(&params)?;
        Ok(WasmTrajectory { inner })
    }

    /// `trajectory.info` in JS: a plain object matching the `TrajectoryInfo`
    /// TypeScript type that ts-rs generates from the same Rust struct.
    #[wasm_bindgen(getter)]
    pub fn info(&self) -> Result<JsValue, JsError> {
        Ok(serde_wasm_bindgen::to_value(&self.inner.info)?)
    }

    /// `trajectory.frameCount` in JS.
    #[wasm_bindgen(getter, js_name = frameCount)]
    pub fn frame_count(&self) -> u32 {
        self.inner.frames.len() as u32
    }

    /// `trajectory.frame(i)` in JS: one frame as a `Float32Array` laid out as
    /// `[id, typeId, x, y, z, radius, ...]`.
    pub fn frame(&self, index: u32) -> Result<Vec<f32>, JsError> {
        // `.get()` returns an Option instead of panicking on a bad index;
        // `.ok_or_else(...)` turns the None case into an error.
        let frame = self
            .inner
            .frames
            .get(index as usize)
            .ok_or_else(|| JsError::new(&format!("frame {index} does not exist")))?;
        Ok(frame.to_packed())
    }
}
