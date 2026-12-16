//! The system tray icon and its menu: Open, Settings, Pause capture, Quit.
//!
//! Uses Tauri's `TrayIconBuilder` (feature `tray-icon`). On Linux this goes through
//! libayatana-appindicator, which only shows a menu (left clicks open the menu too).

use tauri::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Runtime};

use crate::state::AppState;
use crate::windows;

/// Menu item ids. Kept as constants so the event handler and the builder agree.
pub const MENU_OPEN: &str = "open";
pub const MENU_SETTINGS: &str = "settings";
pub const MENU_PAUSE: &str = "pause-capture";
pub const MENU_QUIT: &str = "quit";

/// Label of the pause item for a given pause state.
pub fn pause_label(paused: bool) -> &'static str {
    if paused {
        "Resume capture"
    } else {
        "Pause capture"
    }
}

/// What a tray menu click should do. Split out from the handler so it can be unit tested.
#[derive(Debug, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow(&'static str),
    TogglePause,
    Quit,
    Ignore,
}

/// Map a menu item id to the action it triggers.
pub fn action_for(id: &str) -> TrayAction {
    match id {
        MENU_OPEN => TrayAction::ShowWindow(windows::MAIN),
        MENU_SETTINGS => TrayAction::ShowWindow(windows::SETTINGS),
        MENU_PAUSE => TrayAction::TogglePause,
        MENU_QUIT => TrayAction::Quit,
        _ => TrayAction::Ignore,
    }
}

/// Build the tray icon and wire up its menu.
pub fn create<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, MENU_OPEN, "Open", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, MENU_SETTINGS, "Settings", true, None::<&str>)?;
    let paused = app.state::<AppState>().is_capture_paused();
    let pause = MenuItem::with_id(app, MENU_PAUSE, pause_label(paused), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Quit", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &settings, &pause, &separator, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Prism")
        .menu(&menu)
        .on_menu_event(move |app, event: MenuEvent| {
            handle_menu_event(app, event.id().as_ref(), &pause);
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, id: &str, pause_item: &MenuItem<R>) {
    match action_for(id) {
        TrayAction::ShowWindow(label) => windows::show_and_focus(app, label),
        TrayAction::TogglePause => {
            let paused = app.state::<AppState>().toggle_capture_paused();
            tracing::info!(paused, "capture pause toggled from tray");
            if let Err(err) = pause_item.set_text(pause_label(paused)) {
                tracing::warn!(%err, "could not update pause menu label");
            }
        }
        TrayAction::Quit => app.exit(0),
        TrayAction::Ignore => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_map_to_actions() {
        assert_eq!(action_for(MENU_OPEN), TrayAction::ShowWindow(windows::MAIN));
        assert_eq!(
            action_for(MENU_SETTINGS),
            TrayAction::ShowWindow(windows::SETTINGS)
        );
        assert_eq!(action_for(MENU_PAUSE), TrayAction::TogglePause);
        assert_eq!(action_for(MENU_QUIT), TrayAction::Quit);
    }

    #[test]
    fn unknown_menu_id_is_ignored() {
        assert_eq!(action_for("not-a-menu-item"), TrayAction::Ignore);
    }

    #[test]
    fn pause_label_reflects_state() {
        assert_eq!(pause_label(false), "Pause capture");
        assert_eq!(pause_label(true), "Resume capture");
    }
}
