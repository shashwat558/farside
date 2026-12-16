//! Actions: side effects the user approved with Tab, and how they are verified.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// A unique key attached to every action so a retry never performs it twice.
///
/// The executor persists it before acting; connectors pass it to the source app where
/// the API supports idempotency, and check for it otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IdempotencyKey(Uuid);

impl IdempotencyKey {
    /// Creates a new random key.
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    /// Returns the key as a UUID.
    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl Default for IdempotencyKey {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for IdempotencyKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Where an action is in its life cycle. Serialized in `snake_case`.
///
/// `Pending -> Executing -> Verifying -> Done`, or `Failed` from any step. Hard rule 2:
/// an action only reaches `Done` after the verifier confirms it at the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionState {
    /// Approved with Tab, not started yet.
    Pending,
    /// The side effect is being performed.
    Executing,
    /// Performed; waiting for the verifier to confirm it at the source.
    Verifying,
    /// Confirmed at the source.
    Done,
    /// Execution or verification failed; the card stays open.
    Failed,
}

/// A side effect the user approved by pressing Tab on a card option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    /// Unique id of the action.
    pub id: Uuid,
    /// The card the action came from.
    pub card_id: Uuid,
    /// The [`crate::CardOption`] the user chose.
    pub option_id: Uuid,
    /// Guards against performing the action twice on retry.
    pub idempotency_key: IdempotencyKey,
    /// Current step in the life cycle.
    pub state: ActionState,
    /// When the user approved it (UTC, RFC 3339 on the wire).
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// When `state` last changed.
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// The verifier's verdict on one action, checked at the source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verification {
    /// The action that was checked.
    pub action_id: Uuid,
    /// `true` if the result was found at the source (e.g. the sent email exists).
    pub confirmed: bool,
    /// Link to the result at the source, when there is one.
    pub url: Option<String>,
    /// When the check ran (UTC, RFC 3339 on the wire).
    #[serde(with = "time::serde::rfc3339")]
    pub checked_at: OffsetDateTime,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{assert_round_trip, ts};

    #[test]
    fn idempotency_keys_are_unique_and_round_trip() {
        let a = IdempotencyKey::new();
        assert_ne!(a, IdempotencyKey::new());
        assert_round_trip(&a);
        assert_eq!(a.to_string(), a.as_uuid().to_string());
    }

    #[test]
    fn action_state_round_trips_every_variant() {
        for state in [
            ActionState::Pending,
            ActionState::Executing,
            ActionState::Verifying,
            ActionState::Done,
            ActionState::Failed,
        ] {
            assert_round_trip(&state);
        }
    }

    #[test]
    fn unknown_action_state_is_an_error() {
        assert!(serde_json::from_str::<ActionState>("\"maybe\"").is_err());
    }

    #[test]
    fn action_round_trips() {
        assert_round_trip(&Action {
            id: Uuid::new_v4(),
            card_id: Uuid::new_v4(),
            option_id: Uuid::new_v4(),
            idempotency_key: IdempotencyKey::new(),
            state: ActionState::Verifying,
            created_at: ts(),
            updated_at: ts(),
        });
    }

    #[test]
    fn verification_round_trips() {
        assert_round_trip(&Verification {
            action_id: Uuid::new_v4(),
            confirmed: true,
            url: Some("https://mail.example.com/sent/1".into()),
            checked_at: ts(),
        });
    }
}
