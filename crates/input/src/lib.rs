//! Keyboard hooks and text injection. Defines the `KeyHook` and `TextInjector` traits,
//! per-OS implementations and mocks. Hooks consume keys only while a suggestion is visible.

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prism-input");
    }
}
