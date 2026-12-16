//! Window labels and window lifecycle. The windows themselves are declared in
//! `tauri.conf.json`; these constants must match the labels there and in `src/lib/windows.ts`.

use tauri::{AppHandle, Emitter, Manager, Runtime, Window, WindowEvent};

use crate::settings::ConnectionTests;

pub const MAIN: &str = "main";
pub const COMMAND_BAR: &str = "command-bar";
pub const NOTCH: &str = "notch";
pub const OVERLAY: &str = "overlay";
pub const SETTINGS: &str = "settings";
pub const ONBOARDING: &str = "onboarding";

/// Every window declared in `tauri.conf.json`.
pub const ALL: [&str; 6] = [MAIN, COMMAND_BAR, NOTCH, OVERLAY, SETTINGS, ONBOARDING];

/// Event sent to a window right after it was hidden instead of closed, so its page can drop
/// unsaved state (the settings page reverts a theme preview). Must match `WINDOW_HIDDEN_EVENT`
/// in `src/lib/ipc.ts`.
pub const WINDOW_HIDDEN_EVENT: &str = "window-hidden";

/// What to do when the user closes a window (title bar button, Alt+F4, Cmd+W).
#[derive(Debug, PartialEq, Eq)]
pub enum CloseAction {
    /// Keep the window alive but hidden, so the tray can show it again.
    Hide,
    /// Let the window close and be destroyed.
    Close,
}

/// Decide hide-vs-close for a window label.
///
/// Every window we declare is hidden, the main window included: Prism lives in the tray, and
/// the tray's "Open" item can only show a window that still exists. A destroyed window would
/// need to be rebuilt from config, so hiding is simpler. Quit from the tray (`app.exit`) exits
/// without going through `CloseRequested`, so it still works. Unknown windows close normally.
pub fn close_action(label: &str) -> CloseAction {
    if ALL.contains(&label) {
        CloseAction::Hide
    } else {
        CloseAction::Close
    }
}

/// Whether hiding or closing this window should cancel running connection tests. Only the
/// settings window starts them, and nobody sees the result once it is gone.
pub fn cancels_connection_tests(label: &str) -> bool {
    label == SETTINGS
}

/// Handler for `Builder::on_window_event`: hides windows instead of closing them and stops
/// the settings window's connection tests when it goes away.
pub fn on_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    let label = window.label();
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            if close_action(label) == CloseAction::Hide {
                api.prevent_close();
                if let Err(err) = window.hide() {
                    tracing::warn!(label, %err, "could not hide window");
                }
                if let Err(err) = window.emit_to(label, WINDOW_HIDDEN_EVENT, ()) {
                    tracing::warn!(label, %err, "could not send window-hidden event");
                }
            }
            if cancels_connection_tests(label) {
                window.state::<ConnectionTests>().cancel_all();
            }
        }
        WindowEvent::Destroyed if cancels_connection_tests(label) => {
            window.state::<ConnectionTests>().cancel_all();
        }
        _ => {}
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_declared_window_is_hidden_on_close() {
        for label in ALL {
            assert_eq!(close_action(label), CloseAction::Hide, "{label}");
        }
    }

    #[test]
    fn unknown_window_closes_normally() {
        assert_eq!(close_action("some-popup"), CloseAction::Close);
    }

    #[test]
    fn labels_match_tauri_conf() {
        // Guards against a window added to the config but not here (it would be destroyed on
        // close and the tray could not reopen it).
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let mut declared: Vec<&str> = conf["app"]["windows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w["label"].as_str().unwrap())
            .collect();
        declared.sort_unstable();
        let mut ours = ALL.to_vec();
        ours.sort_unstable();
        assert_eq!(declared, ours);
    }

    #[test]
    fn only_settings_window_cancels_connection_tests() {
        assert!(cancels_connection_tests(SETTINGS));
        for label in ALL.iter().filter(|l| **l != SETTINGS) {
            assert!(!cancels_connection_tests(label), "{label}");
        }
    }
}
