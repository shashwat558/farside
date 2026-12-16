fn main() {
    // Declaring the app's own commands makes Tauri generate an `allow-<command>` permission
    // for each, and makes every command opt-in per window in `capabilities/`. Without this,
    // every window could call every app command (for example `save_api_key`).
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "app_version",
            "get_settings",
            "save_settings",
            "save_api_key",
            "has_api_key",
            "test_connection",
        ]),
    ))
    .expect("failed to run tauri-build");
}
