//! Secret storage: API keys and OAuth tokens live in the OS keychain, never on disk.
//!
//! [`SecretStore`] is the trait the rest of the app talks to. Two implementations:
//!
//! - [`KeyringSecretStore`]: the real one, backed by the `keyring` crate. It uses the macOS
//!   Keychain (Security framework generic passwords), the Windows Credential Manager
//!   (`CredWriteW` / `CredReadW`) and the Linux Secret Service D-Bus API (GNOME Keyring,
//!   KWallet). All entries are stored under the service name [`SERVICE_NAME`].
//! - [`MemorySecretStore`]: an in-memory mock for tests. It never touches the OS keychain.
//!
//! Values come back wrapped in [`SecretValue`], whose `Debug` and `Display` print
//! `[redacted]`, so a secret cannot leak into a log line or panic message by accident.
//! Error messages carry the key name only, never the secret value.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, PoisonError};

/// Service name every keychain entry is stored under.
pub const SERVICE_NAME: &str = "prism";

/// A secret string (API key, OAuth token) that never prints its content.
///
/// Call [`SecretValue::expose`] only at the point where the raw value is really needed,
/// such as building an HTTP auth header.
// TODO(FAR-4): switch to prism_core::Redacted
#[derive(Clone, PartialEq, Eq)]
pub struct SecretValue(String);

impl SecretValue {
    /// Wraps a raw secret.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Returns the raw secret. Never log or display the result.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl fmt::Display for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// Errors from a [`SecretStore`]. Messages name the key, never the secret value.
#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    /// No secret is stored under this key.
    #[error("no secret stored for key `{key}`")]
    NotFound { key: String },
    /// The OS keychain could not be reached or refused the request.
    #[error("keychain error for key `{key}`: {reason}")]
    Backend { key: String, reason: String },
}

/// Get, set and delete secrets by key name (for example `openai_api_key`).
pub trait SecretStore: Send + Sync {
    /// Returns the secret for `key`, or [`SecretError::NotFound`] if there is none.
    fn get(&self, key: &str) -> Result<SecretValue, SecretError>;
    /// Stores `value` under `key`, replacing any previous value.
    fn set(&self, key: &str, value: &SecretValue) -> Result<(), SecretError>;
    /// Removes the secret for `key`, or returns [`SecretError::NotFound`] if there is none.
    fn delete(&self, key: &str) -> Result<(), SecretError>;
}

/// [`SecretStore`] backed by the OS keychain through the `keyring` crate.
#[derive(Debug, Default, Clone, Copy)]
pub struct KeyringSecretStore;

impl KeyringSecretStore {
    pub fn new() -> Self {
        Self
    }

    fn entry(key: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(SERVICE_NAME, key).map_err(|e| map_keyring_error(key, e))
    }
}

/// Converts a `keyring` error into a [`SecretError`] without carrying any secret data.
///
/// `keyring::Error::BadEncoding` holds the raw bytes read from the store, so it must not be
/// formatted. We only keep a fixed description per variant.
fn map_keyring_error(key: &str, err: keyring::Error) -> SecretError {
    let reason = match err {
        keyring::Error::NoEntry => {
            return SecretError::NotFound {
                key: key.to_owned(),
            }
        }
        keyring::Error::PlatformFailure(_) => "platform failure",
        keyring::Error::NoStorageAccess(_) => "keychain is locked or not reachable",
        keyring::Error::BadEncoding(_) => "stored value is not valid UTF-8",
        keyring::Error::TooLong(_, _) => "an attribute is too long for the platform",
        keyring::Error::Invalid(_, _) => "an attribute is invalid",
        keyring::Error::Ambiguous(_) => "more than one matching entry",
        _ => "unknown keychain error",
    };
    SecretError::Backend {
        key: key.to_owned(),
        reason: reason.to_owned(),
    }
}

impl SecretStore for KeyringSecretStore {
    fn get(&self, key: &str) -> Result<SecretValue, SecretError> {
        Self::entry(key)?
            .get_password()
            .map(SecretValue::new)
            .map_err(|e| map_keyring_error(key, e))
    }

    fn set(&self, key: &str, value: &SecretValue) -> Result<(), SecretError> {
        Self::entry(key)?
            .set_password(value.expose())
            .map_err(|e| map_keyring_error(key, e))
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        Self::entry(key)?
            .delete_credential()
            .map_err(|e| map_keyring_error(key, e))
    }
}

/// In-memory [`SecretStore`] for tests. Nothing is written to disk or the OS keychain.
#[derive(Default)]
pub struct MemorySecretStore {
    secrets: Mutex<HashMap<String, SecretValue>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl fmt::Debug for MemorySecretStore {
    // Only show how many secrets are held, never the values.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self
            .secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        f.debug_struct("MemorySecretStore")
            .field("count", &count)
            .finish()
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, key: &str) -> Result<SecretValue, SecretError> {
        self.secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
            .ok_or_else(|| SecretError::NotFound {
                key: key.to_owned(),
            })
    }

    fn set(&self, key: &str, value: &SecretValue) -> Result<(), SecretError> {
        self.secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.to_owned(), value.clone());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        self.secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key)
            .map(|_| ())
            .ok_or_else(|| SecretError::NotFound {
                key: key.to_owned(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE: &str = "sk-test-not-a-real-key";

    #[test]
    fn memory_store_set_get_delete() {
        let store = MemorySecretStore::new();
        store.set("api_key", &SecretValue::new(FAKE)).unwrap();
        assert_eq!(store.get("api_key").unwrap().expose(), FAKE);

        store.set("api_key", &SecretValue::new("replaced")).unwrap();
        assert_eq!(store.get("api_key").unwrap().expose(), "replaced");

        store.delete("api_key").unwrap();
        assert!(matches!(
            store.get("api_key"),
            Err(SecretError::NotFound { .. })
        ));
    }

    #[test]
    fn missing_key_returns_not_found() {
        let store = MemorySecretStore::new();
        match store.get("missing") {
            Err(SecretError::NotFound { key }) => assert_eq!(key, "missing"),
            other => panic!("expected NotFound, got {other:?}"),
        }
        assert!(matches!(
            store.delete("missing"),
            Err(SecretError::NotFound { .. })
        ));
    }

    #[test]
    fn secret_value_never_prints() {
        let secret = SecretValue::new(FAKE);
        assert_eq!(format!("{secret:?}"), "[redacted]");
        assert_eq!(format!("{secret}"), "[redacted]");
        assert!(!format!("{:?}", Some(&secret)).contains(FAKE));

        let store = MemorySecretStore::new();
        store.set("api_key", &secret).unwrap();
        assert!(!format!("{store:?}").contains(FAKE));
        assert!(!format!("{:?}", store.get("api_key")).contains(FAKE));
    }

    #[test]
    fn keyring_errors_do_not_carry_secret_bytes() {
        let err = map_keyring_error("api_key", keyring::Error::BadEncoding(FAKE.into()));
        assert!(!err.to_string().contains(FAKE));
        assert!(!format!("{err:?}").contains(FAKE));
        assert!(matches!(
            map_keyring_error("api_key", keyring::Error::NoEntry),
            SecretError::NotFound { .. }
        ));
    }

    /// Hits the real OS keychain. Run by hand with `cargo test -p prism-store -- --ignored`.
    #[test]
    #[ignore = "uses the real OS keychain; not for CI"]
    fn keyring_store_round_trip() {
        let store = KeyringSecretStore::new();
        let key = "prism-test-round-trip";
        store.set(key, &SecretValue::new(FAKE)).unwrap();
        assert_eq!(store.get(key).unwrap().expose(), FAKE);
        store.delete(key).unwrap();
        assert!(matches!(store.get(key), Err(SecretError::NotFound { .. })));
    }
}
