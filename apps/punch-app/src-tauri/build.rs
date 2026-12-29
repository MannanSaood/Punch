/// Every command of the app. One that is missing here could be called by any
/// page, so `commands.rs` has a test that compares the two lists.
const COMMANDS: &[&str] = &include!("src/commands.in");

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    tauri_build::try_build(attributes).expect("the app could not be prepared");
}
