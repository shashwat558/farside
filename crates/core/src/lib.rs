//! Domain types shared by every other crate: `Card`, `CardKind`, `Session`,
//! `Snapshot`, `Action`, `Verification` and `InboxItem`. No I/O lives here.
//!
//! User text (drafts, snippets, snapshot text) is held in [`Redacted`] so it never shows
//! up in `Debug` or `Display` output.

mod action;
mod card;
mod inbox;
mod redacted;
mod session;

pub use action::{Action, ActionState, IdempotencyKey, Verification};
pub use card::{Card, CardKind, CardOption, SourceRef};
pub use inbox::InboxItem;
pub use redacted::Redacted;
pub use session::{Session, Snapshot};

/// Helpers shared by the unit tests in this crate.
#[cfg(test)]
mod test_support {
    use std::fmt::Debug;

    use serde::{de::DeserializeOwned, Serialize};
    use time::OffsetDateTime;

    /// A fixed timestamp (2026-01-01T00:00:00Z) so tests are deterministic.
    pub fn ts() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap()
    }

    /// Serializes `value` to JSON and back, and checks nothing was lost.
    pub fn assert_round_trip<T>(value: &T)
    where
        T: Serialize + DeserializeOwned + PartialEq + Debug,
    {
        let json = serde_json::to_string(value).unwrap();
        let back: T = serde_json::from_str(&json).unwrap();
        assert_eq!(&back, value);
    }
}
