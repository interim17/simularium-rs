// A build script: cargo compiles and runs this *before* compiling the crate.
// Tauri uses it to read tauri.conf.json and generate platform glue.
fn main() {
    tauri_build::build()
}
