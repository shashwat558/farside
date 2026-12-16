//! The card pipeline: triage, then `CardBuilder`, then `ActionExecutor`, then `Verifier`.
//! Nothing runs without an explicit Tab, and a card is done only after verification.

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prism-agent");
    }
}
