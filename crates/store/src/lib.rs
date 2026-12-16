//! Local storage: SQLite (rusqlite) with FTS5 and sqlite-vec, plus schema migrations.
//! All user data stays on this machine.

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prism-store");
    }
}
