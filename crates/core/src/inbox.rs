//! Inbox items: raw work items pulled from connected accounts before triage.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::SourceRef;

/// One work item fetched from a connector (an email, a PR review request, a mention).
///
/// Triage turns inbox items into [`crate::Card`]s. Several items may feed one card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxItem {
    /// Local id of the item.
    pub id: Uuid,
    /// The item's id in the source app, used to avoid fetching it twice.
    pub external_id: String,
    /// Where the item lives, with a redacted snippet.
    pub source: SourceRef,
    /// When the source app says the item arrived (UTC, RFC 3339 on the wire).
    #[serde(with = "time::serde::rfc3339")]
    pub received_at: OffsetDateTime,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{assert_round_trip, ts};
    use crate::Redacted;

    #[test]
    fn inbox_item_round_trips() {
        let item = InboxItem {
            id: Uuid::new_v4(),
            external_id: "msg-123".into(),
            source: SourceRef {
                app: "github".into(),
                url: "https://github.example.com/pr/1".into(),
                snippet: Redacted::new("please review my secret plan".into()),
            },
            received_at: ts(),
        };
        assert_round_trip(&item);
        assert!(!format!("{item:?}").contains("secret plan"));
    }

    #[test]
    fn inbox_item_missing_field_is_an_error() {
        let json = r#"{"id":"00000000-0000-0000-0000-000000000000","external_id":"x"}"#;
        assert!(serde_json::from_str::<InboxItem>(json).is_err());
    }
}
