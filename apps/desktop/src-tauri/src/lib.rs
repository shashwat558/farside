//! Prism desktop app: the Tauri 2 shell that hosts every UI window, the tray icon
//! and the plugins the later phases build on.
//!
//! Privacy: nothing here talks to the network on startup. The updater plugin is
//! registered but never asked to check (see `docs/PLAN.md`, P11-3).

mod state;
mod tray;
mod windows;

use state::AppState;

/// Return the app version from the package metadata. The example typed IPC command.
#[tauri::command]
fn app_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Build and run the app. Called from `main`.
pub fn run() {
    tauri::Builder::default()
        // Must be registered first so a second launch exits before anything else starts.
        // The callback runs in the first instance and brings its main window forward.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            windows::show_and_focus(app, windows::MAIN);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        // Registered but inactive until Phase 11: nothing calls `check()`, so no update
        // endpoint is contacted, and `tauri.conf.json` lists no endpoints.
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Registering autostart does not enable it; the user opts in later from Settings.
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_shell::init())
        .manage(AppState::default())
        .setup(|app| {
            tray::create(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![app_version])
        .run(tauri::generate_context!())
        .expect("error while running the Tauri application");
}
