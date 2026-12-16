//! Process-wide app state shared between the tray, commands and (later) the capture loop.

use std::sync::atomic::{AtomicBool, Ordering};

/// App state managed by Tauri (`app.manage(AppState::default())`).
#[derive(Debug, Default)]
pub struct AppState {
    /// When true, capture is paused. For now this is only a flag: nothing reads it yet.
    capture_paused: AtomicBool,
}

impl AppState {
    /// Whether capture is currently paused.
    pub fn is_capture_paused(&self) -> bool {
        self.capture_paused.load(Ordering::SeqCst)
    }

    /// Flip the pause flag and return the new value.
    pub fn toggle_capture_paused(&self) -> bool {
        // `fetch_xor(true)` flips the bool atomically and returns the old value.
        !self.capture_paused.fetch_xor(true, Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_starts_unpaused() {
        assert!(!AppState::default().is_capture_paused());
    }

    #[test]
    fn toggle_flips_and_returns_new_value() {
        let state = AppState::default();
        assert!(state.toggle_capture_paused());
        assert!(state.is_capture_paused());
        assert!(!state.toggle_capture_paused());
        assert!(!state.is_capture_paused());
    }
}
