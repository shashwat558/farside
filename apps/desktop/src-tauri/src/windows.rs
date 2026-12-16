//! Window labels. The windows themselves are declared in `tauri.conf.json`; these
//! constants must match the labels there and in `src/lib/windows.ts`.

use tauri::{AppHandle, Manager, Runtime};

pub const MAIN: &str = "main";
pub const SETTINGS: &str = "settings";

/// Show, unminimize and focus a window by label. Logs (without user content) if it is missing.
pub fn show_and_focus<R: Runtime>(app: &AppHandle<R>, label: &str) {
    let Some(window) = app.get_webview_window(label) else {
        tracing::warn!(label, "window not found");
        return;
    };
    // Each step is best effort: a failure to unminimize should not stop the focus attempt.
    for result in [window.show(), window.unminimize(), window.set_focus()] {
        if let Err(err) = result {
            tracing::warn!(label, %err, "could not bring window to front");
        }
    }
}
