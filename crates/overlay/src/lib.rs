//! Caret-positioned, click-through overlay windows. Overlays are excluded from screen
//! capture where the OS allows it and never steal focus.

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prism-overlay");
    }
}
