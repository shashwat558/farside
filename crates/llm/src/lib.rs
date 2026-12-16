//! Language model access: the `Provider` trait, streaming, prompts (in `prompts/*.md`)
//! and latency budgets. User text is scrubbed by `privacy::scrub()` before it leaves.

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prism-llm");
    }
}
