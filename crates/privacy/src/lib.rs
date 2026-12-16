//! Privacy guards: app and site denylists, secure-field detection, `scrub()` for secrets
//! in outgoing text, and capture levels.

/// Removes secrets (API keys, tokens, passwords) from text before it leaves the machine.
///
/// Hard rule 5 in `CLAUDE.md`: every network call that carries user text passes its text
/// through this function first. Callers (for example the LLM providers in `prism-llm`) are
/// already wired to call it, so the real implementation can land without touching them.
///
/// Phase 0 stub: this returns the input unchanged.
// TODO(Phase 3): implement the regex + entropy scrubber (keys, tokens, passwords) with a unit
// test per secret pattern.
pub fn scrub(text: &str) -> String {
    text.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prism-privacy");
    }

    #[test]
    fn stub_scrub_returns_input_unchanged() {
        assert_eq!(scrub("hello world"), "hello world");
        assert_eq!(scrub(""), "");
    }
}
