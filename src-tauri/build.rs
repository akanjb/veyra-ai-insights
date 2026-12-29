fn main() {
    // Restrict IPC to the commands in the application catalogue. Each command gets an
    // `allow-<name>` permission that a capability must grant explicitly.
    let manifest = tauri_build::AppManifest::new().commands(veyra_app::COMMAND_NAMES);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("tauri-build failed: {error:#}");
    }
}
