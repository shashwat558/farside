//! Cards: the actionable items shown to the user, and where they came from.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Redacted;

/// What kind of decision a card asks the user to make.
///
/// Serialized in `snake_case` (`"reply"`, `"schedule"`, ...). An unknown value fails to
/// deserialize with an error rather than falling back to a default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    /// Answer a message (email, chat, comment) with a drafted reply.
    Reply,
    /// Accept, decline or propose a time for a meeting.
    Schedule,
    /// Pick between alternatives the assistant laid side by side.
    Compare,
    /// Approve a change somewhere else, e.g. merge a pull request or update a ticket.
    Change,
    /// For your information only: nothing to send, just acknowledge.
    Fyi,
}

/// A pointer back to the item a card was built from, so the user can check the source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRef {
    /// The connected app the item lives in, e.g. `"gmail"` or `"github"`.
    pub app: String,
    /// Link that opens the item in that app.
    pub url: String,
    /// A short excerpt of the item. User content, so it is redacted in logs.
    pub snippet: Redacted<String>,
}

/// One choice offered on a card. Pressing Tab on it is what triggers an [`crate::Action`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardOption {
    /// Stable id of this option within its card.
    pub id: Uuid,
    /// Short label shown on the card, e.g. "Accept" or "Reply: sounds good". May quote
    /// draft text, so it is redacted.
    pub label: Redacted<String>,
    /// The draft that would be sent if chosen (reply text, comment body). User content.
    pub body: Redacted<String>,
}

/// An actionable card in the user's queue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// Unique id of the card.
    pub id: Uuid,
    /// What kind of decision this card asks for.
    pub kind: CardKind,
    /// Headline shown on the card. Usually derived from a subject line, so it is redacted.
    pub title: Redacted<String>,
    /// The choices the user can Tab through. May be empty for [`CardKind::Fyi`].
    pub options: Vec<CardOption>,
    /// The items this card was built from.
    pub sources: Vec<SourceRef>,
    /// When the card was created (UTC, RFC 3339 on the wire).
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{assert_round_trip, ts};

    fn sample_source() -> SourceRef {
        SourceRef {
            app: "gmail".into(),
            url: "https://mail.example.com/m/1".into(),
            snippet: Redacted::new("lunch on friday?".into()),
        }
    }

    fn sample_card() -> Card {
        Card {
            id: Uuid::new_v4(),
            kind: CardKind::Reply,
            title: Redacted::new("Re: lunch".into()),
            options: vec![CardOption {
                id: Uuid::new_v4(),
                label: Redacted::new("Say yes".into()),
                body: Redacted::new("Friday works, see you at noon.".into()),
            }],
            sources: vec![sample_source()],
            created_at: ts(),
        }
    }

    #[test]
    fn card_kind_round_trips_every_variant() {
        for kind in [
            CardKind::Reply,
            CardKind::Schedule,
            CardKind::Compare,
            CardKind::Change,
            CardKind::Fyi,
        ] {
            assert_round_trip(&kind);
        }
        assert_eq!(serde_json::to_string(&CardKind::Fyi).unwrap(), "\"fyi\"");
    }

    #[test]
    fn unknown_card_kind_is_an_error() {
        let result = serde_json::from_str::<CardKind>("\"delete_everything\"");
        assert!(result.is_err());
    }

    #[test]
    fn card_with_unknown_kind_is_an_error() {
        let mut json = serde_json::to_value(sample_card()).unwrap();
        json["kind"] = "teleport".into();
        assert!(serde_json::from_value::<Card>(json).is_err());
    }

    #[test]
    fn source_ref_round_trips() {
        assert_round_trip(&sample_source());
    }

    #[test]
    fn card_option_round_trips() {
        assert_round_trip(&sample_card().options[0]);
    }

    #[test]
    fn card_round_trips() {
        assert_round_trip(&sample_card());
    }

    #[test]
    fn card_debug_hides_user_text() {
        let printed = format!("{:?}", sample_card());
        assert!(!printed.contains("lunch"));
        assert!(!printed.contains("noon"));
        assert!(!printed.contains("Say yes"));
        assert!(printed.contains("[redacted]"));
    }
}
