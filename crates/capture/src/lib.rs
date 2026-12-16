//! Reads the focused window and text field. Defines the `FocusReader` trait, one
//! implementation per OS, and a `MockFocusReader` for tests. Capture is limited to window
//! titles, short text snapshots of the focused field and activity counts.

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prism-capture");
    }
}
