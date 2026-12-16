//! `Redacted<T>`: a wrapper that keeps user content out of logs.
//!
//! Hard rule 4 in `CLAUDE.md` says user content (drafts, snippets, window text, tokens)
//! must never reach logs, panics or error messages. Wrapping such a value in `Redacted`
//! makes `{:?}` and `{}` print `[redacted]`, so an accidental `tracing::debug!("{card:?}")`
//! leaks nothing. Code that really needs the value calls [`Redacted::expose`], which makes
//! each use easy to find in review.
//!
//! Serializing writes the real value, so serialize only for storage and IPC, never for logs.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The text printed in place of a redacted value.
const REDACTED: &str = "[redacted]";

/// Holds a value that must never be printed.
///
/// Serde sees straight through the wrapper (`#[serde(transparent)]`), so a
/// `Redacted<String>` is stored and sent as a plain JSON string. Only formatting is hidden.
///
/// Serializing writes the real value: never serialize a `Redacted` into logs, error messages
/// or telemetry. Serialization is only for storage and IPC.
#[derive(Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Redacted<T>(T);

impl<T> Redacted<T> {
    /// Wraps a value so it cannot be printed by accident.
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// Returns a reference to the inner value. Use only where the real value is needed,
    /// never to log it.
    pub fn expose(&self) -> &T {
        &self.0
    }

    /// Consumes the wrapper and returns the inner value.
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> From<T> for Redacted<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "sk-live-hunter2-do-not-print";

    #[test]
    fn debug_and_display_hide_the_value() {
        let secret = Redacted::new(SECRET.to_string());
        assert_eq!(format!("{secret:?}"), "[redacted]");
        assert_eq!(format!("{secret:#?}"), "[redacted]");
        assert_eq!(format!("{secret}"), "[redacted]");
    }

    #[test]
    fn secret_never_appears_in_debug_of_containing_struct() {
        #[derive(Debug)]
        #[allow(dead_code)] // fields are read only through Debug
        struct Holder {
            id: u32,
            body: Redacted<String>,
        }
        let holder = Holder {
            id: 7,
            body: SECRET.to_string().into(),
        };
        let printed = format!("{holder:?} {holder:#?}");
        assert!(!printed.contains(SECRET));
        assert!(printed.contains("[redacted]"));
    }

    #[test]
    fn expose_and_into_inner_return_the_value() {
        let secret = Redacted::new(SECRET.to_string());
        assert_eq!(secret.expose(), SECRET);
        assert_eq!(secret.into_inner(), SECRET);
    }

    #[test]
    fn serde_is_transparent() {
        let secret = Redacted::new(SECRET.to_string());
        let json = serde_json::to_string(&secret).unwrap();
        assert_eq!(json, format!("\"{SECRET}\""));
        let back: Redacted<String> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, secret);
    }
}
