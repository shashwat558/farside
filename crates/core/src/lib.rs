//! Domain types shared by every other crate: `Card`, `CardKind`, `Session`,
//! `Snapshot`, `Action`, `Verification` and `InboxItem`. No I/O lives here.

/// The version of this crate, taken from `Cargo.toml` at build time.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_matches_manifest() {
        assert_eq!(VERSION, "0.1.0");
    }

    #[test]
    fn version_is_three_numeric_parts() {
        let parts: Vec<&str> = VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "expected MAJOR.MINOR.PATCH");
        assert!(parts.iter().all(|p| p.parse::<u32>().is_ok()));
    }

    #[test]
    fn version_rejects_other_values() {
        assert_ne!(VERSION, "0.0.0");
        assert_ne!(VERSION, "");
    }
}
