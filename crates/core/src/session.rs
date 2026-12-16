//! Sessions and snapshots: what the user was working on, captured for autocomplete context.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Redacted;

/// A stretch of focused work in one app, from first focus until the user switches away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Unique id of the session.
    pub id: Uuid,
    /// The app in focus, e.g. `"slack"` or `"firefox"`.
    pub app: String,
    /// When the session began (UTC, RFC 3339 on the wire).
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    /// When the session ended, or `None` while it is still running. A missing key means `None`.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub ended_at: Option<OffsetDateTime>,
}

/// A short capture of the focused text field at one moment.
///
/// Hard rule 6: only window titles and short text snapshots are captured. Both are user
/// content, so both are redacted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Unique id of the snapshot.
    pub id: Uuid,
    /// The [`Session`] this snapshot belongs to.
    pub session_id: Uuid,
    /// Title of the focused window.
    pub window_title: Redacted<String>,
    /// Text of the focused field around the caret.
    pub text: Redacted<String>,
    /// When the snapshot was taken (UTC, RFC 3339 on the wire).
    #[serde(with = "time::serde::rfc3339")]
    pub captured_at: OffsetDateTime,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{assert_round_trip, ts};

    #[test]
    fn open_and_closed_sessions_round_trip() {
        let open = Session {
            id: Uuid::new_v4(),
            app: "slack".into(),
            started_at: ts(),
            ended_at: None,
        };
        assert_round_trip(&open);
        let closed = Session {
            ended_at: Some(ts()),
            ..open
        };
        assert_round_trip(&closed);
    }

    #[test]
    fn snapshot_round_trips_and_hides_text() {
        let snapshot = Snapshot {
            id: Uuid::new_v4(),
            session_id: Uuid::new_v4(),
            window_title: Redacted::new("Bank statement".into()),
            text: Redacted::new("my password is hunter2".into()),
            captured_at: ts(),
        };
        assert_round_trip(&snapshot);
        let printed = format!("{snapshot:?}");
        assert!(!printed.contains("hunter2"));
        assert!(!printed.contains("Bank"));
    }

    #[test]
    fn missing_ended_at_is_none() {
        let json = format!(
            r#"{{"id":"{}","app":"x","started_at":"2026-01-01T00:00:00Z"}}"#,
            Uuid::nil()
        );
        let session: Session = serde_json::from_str(&json).unwrap();
        assert_eq!(session.ended_at, None);
    }

    #[test]
    fn bad_timestamp_is_an_error() {
        let json = format!(
            r#"{{"id":"{}","app":"x","started_at":"yesterday","ended_at":null}}"#,
            Uuid::nil()
        );
        assert!(serde_json::from_str::<Session>(&json).is_err());
    }
}
