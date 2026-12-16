//! Thin `#[tauri::command]` wrappers for the settings window. Each one fetches app state
//! and calls the plain function in `settings.rs`, where the logic and its tests live.
//!
//! Which window may call which command is set in `capabilities/` (see `build.rs`).

use std::sync::Arc;

use prism_llm::ModelChoice;
use prism_store::secrets::{SecretStore, SecretValue};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Runtime, State};
use tauri_plugin_store::StoreExt;

use crate::settings::{self, ConnectionTests, ErrorKind, Settings, SettingsError, TestOutcome};

/// Event sent to every window after a save, with the saved theme as payload, so windows that
/// are already open switch theme live. Must match `THEME_CHANGED_EVENT` in `src/lib/ipc.ts`.
pub const THEME_CHANGED_EVENT: &str = "theme-changed";

/// File (in the app data dir) the Tauri store plugin keeps non-secret settings in.
const STORE_FILE: &str = "settings.json";
/// Key inside that file.
const STORE_KEY: &str = "settings";

/// The keychain-backed secret store, managed as Tauri state.
pub struct Secrets(pub Arc<dyn SecretStore>);

fn store_error(_: tauri_plugin_store::Error) -> SettingsError {
    SettingsError::new(
        ErrorKind::Store,
        "Could not read or write the settings file.",
    )
}

/// Loads the non-secret settings, or the defaults if none are saved yet.
#[tauri::command]
pub fn get_settings<R: Runtime>(app: AppHandle<R>) -> Result<Settings, SettingsError> {
    let store = app.store(STORE_FILE).map_err(store_error)?;
    Ok(Settings::from_stored(store.get(STORE_KEY)))
}

/// Validates and saves the non-secret settings to disk.
#[tauri::command]
pub fn save_settings<R: Runtime>(
    app: AppHandle<R>,
    settings: Settings,
) -> Result<(), SettingsError> {
    settings.validate()?;
    let value = serde_json::to_value(&settings)
        .map_err(|_| SettingsError::new(ErrorKind::Store, "Could not encode the settings."))?;
    let store = app.store(STORE_FILE).map_err(store_error)?;
    store.set(STORE_KEY, value);
    store.save().map_err(store_error)?;
    tracing::info!("settings saved");
    // The save itself succeeded, so a failed broadcast is only logged.
    if let Err(err) = app.emit(THEME_CHANGED_EVENT, settings.theme) {
        tracing::warn!(%err, "could not broadcast the theme change");
    }
    Ok(())
}

/// Saves an API key to the keychain. `async` so the keychain call runs off the main thread.
#[tauri::command(async)]
pub fn save_api_key(
    secrets: State<'_, Secrets>,
    name: String,
    value: String,
) -> Result<(), SettingsError> {
    // Wrap right away so the raw key cannot end up in a log or error by accident.
    let value = SecretValue::new(value);
    settings::save_api_key(secrets.0.as_ref(), &name, &value)
}

/// Whether a key is stored under `name`. Never returns the key itself.
#[tauri::command(async)]
pub fn has_api_key(secrets: State<'_, Secrets>, name: String) -> Result<bool, SettingsError> {
    settings::has_api_key(secrets.0.as_ref(), &name)
}

/// Messages streamed to the UI while a connection test runs.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "event", content = "data")]
pub enum TestEvent {
    /// A piece of the reply. Shown in the settings window only, never logged.
    Delta { text: String },
}

/// Streams a short reply from `choice` to `on_event`, with a timeout. Hiding or closing the
/// settings window cancels it (see `windows::on_window_event`).
#[tauri::command]
pub async fn test_connection(
    secrets: State<'_, Secrets>,
    tests: State<'_, ConnectionTests>,
    choice: ModelChoice,
    on_event: Channel<TestEvent>,
) -> Result<TestOutcome, SettingsError> {
    let provider = settings::build_provider(choice.provider, secrets.0.clone())?;
    settings::test_connection(
        choice.provider,
        provider.as_ref(),
        &choice.model,
        settings::TEST_TIMEOUT,
        tests.start(),
        |text| {
            // Ignore send errors: the window may have gone away just before the cancel landed.
            let _ = on_event.send(TestEvent::Delta {
                text: text.to_owned(),
            });
        },
    )
    .await
}
