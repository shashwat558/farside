//! Privacy guards: app and site denylists, secure-field detection, `scrub()` for secrets
//! in outgoing text, and capture levels.

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prism-privacy");
    }
}
