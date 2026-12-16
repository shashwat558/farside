//! Prism desktop app: the Tauri 2 shell that hosts every UI window, the tray icon
//! and the plugins the later phases build on.
//!
//! Privacy: nothing here talks to the network on startup. The updater plugin is
//! registered but never asked to check (see `docs/PLAN.md`, P11-3).

mod commands;
mod settings;
mod state;
mod tray;
mod windows;

use std::sync::Arc;

use commands::Secrets;
use prism_store::secrets::KeyringSecretStore;
use settings::ConnectionTests;
use state::AppState;

/// Return the app version from the package metadata. The example typed IPC command.
#[tauri::command]
fn app_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Build and run the app. Called from `main`.
pub fn run() {
    init_tracing();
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
        .manage(Secrets(Arc::new(KeyringSecretStore::new())))
        .manage(ConnectionTests::default())
        // Closing a window hides it so the tray can reopen it; see `windows::close_action`.
        .on_window_event(windows::on_window_event)
        .setup(|app| {
            tray::create(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_version,
            commands::get_settings,
            commands::save_settings,
            commands::save_api_key,
            commands::has_api_key,
            commands::test_connection,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Tauri application");
}

/// Prints `tracing` logs to stderr. The level comes from `RUST_LOG` (default `info`).
/// Log lines carry ids, counts and timings only (hard rule 4).
fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    // `try_init` fails only if a subscriber is already set, which is fine to ignore.
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}
