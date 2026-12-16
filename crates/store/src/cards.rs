//! Card repository: insert, get and list [`prism_core::Card`]s.
//!
//! Redacted fields (title, option labels and bodies, source snippets) are stored as plain
//! text: the database is local-only and the user's own. They are never logged.

use prism_core::{Card, CardKind, CardOption, SourceRef};
use rusqlite::{params, OptionalExtension, Row};
use serde::{de::DeserializeOwned, Serialize};
use uuid::Uuid;

use crate::db::{from_nanos, parse_uuid, to_nanos, Store};
use crate::error::{Result, StoreError};

const TABLE: &str = "cards";

impl Store {
    /// Saves a new card. Fails if a card with the same id already exists.
    pub fn insert_card(&self, card: &Card) -> Result<()> {
        self.conn.execute(
            "INSERT INTO cards (id, kind, title, options, sources, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                card.id.to_string(),
                enum_to_text(&card.kind, TABLE, "kind")?,
                card.title.expose(),
                to_json(&card.options, TABLE, "options")?,
                to_json(&card.sources, TABLE, "sources")?,
                to_nanos(card.created_at, TABLE, "created_at")?,
            ],
        )?;
        tracing::debug!(card_id = %card.id, "inserted card");
        Ok(())
    }

    /// Loads one card by id, or `None` if there is no such card.
    pub fn get_card(&self, id: Uuid) -> Result<Option<Card>> {
        let raw = self
            .conn
            .query_row(
                "SELECT id, kind, title, options, sources, created_at FROM cards WHERE id = ?1",
                [id.to_string()],
                RawCard::from_row,
            )
            .optional()?;
        raw.map(RawCard::decode).transpose()
    }

    /// Lists every card, newest first.
    pub fn list_cards(&self) -> Result<Vec<Card>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, title, options, sources, created_at FROM cards
             ORDER BY created_at DESC, id",
        )?;
        let raws = stmt
            .query_map([], RawCard::from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        raws.into_iter().map(RawCard::decode).collect()
    }
}

/// A card row as SQLite returns it, before decoding. Decoding is separate so that decode
/// errors become [`StoreError::Corrupt`] (no value in the message) and not rusqlite errors.
struct RawCard {
    id: String,
    kind: String,
    title: String,
    options: String,
    sources: String,
    created_at: i64,
}

impl RawCard {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            kind: row.get(1)?,
            title: row.get(2)?,
            options: row.get(3)?,
            sources: row.get(4)?,
            created_at: row.get(5)?,
        })
    }

    fn decode(self) -> Result<Card> {
        Ok(Card {
            id: parse_uuid(&self.id, TABLE, "id")?,
            kind: enum_from_text::<CardKind>(self.kind, TABLE, "kind")?,
            title: self.title.into(),
            options: from_json::<Vec<CardOption>>(&self.options, TABLE, "options")?,
            sources: from_json::<Vec<SourceRef>>(&self.sources, TABLE, "sources")?,
            created_at: from_nanos(self.created_at, TABLE, "created_at")?,
        })
    }
}

/// Encodes a value as JSON. serde_json errors can quote input, so they are dropped.
fn to_json<T: Serialize>(value: &T, table: &'static str, column: &'static str) -> Result<String> {
    serde_json::to_string(value).map_err(|_| StoreError::Unstorable { table, column })
}

/// Decodes a JSON column. serde_json errors can quote input, so they are dropped.
fn from_json<T: DeserializeOwned>(
    text: &str,
    table: &'static str,
    column: &'static str,
) -> Result<T> {
    serde_json::from_str(text).map_err(|_| StoreError::Corrupt { table, column })
}

/// Stores a unit enum by its serde name (e.g. `CardKind::Fyi` -> `"fyi"`), so the database
/// uses the same spelling as the JSON IPC layer.
fn enum_to_text<T: Serialize>(
    value: &T,
    table: &'static str,
    column: &'static str,
) -> Result<String> {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(text)) => Ok(text),
        _ => Err(StoreError::Unstorable { table, column }),
    }
}

/// Reverse of [`enum_to_text`]. Unknown names are an error, not a default.
fn enum_from_text<T: DeserializeOwned>(
    text: String,
    table: &'static str,
    column: &'static str,
) -> Result<T> {
    serde_json::from_value(serde_json::Value::String(text))
        .map_err(|_| StoreError::Corrupt { table, column })
}

#[cfg(test)]
mod tests {
    use prism_core::Redacted;
    use time::OffsetDateTime;

    use super::*;

    fn card_at(unix: i64, title: &str) -> Card {
        Card {
            id: Uuid::new_v4(),
            kind: CardKind::Reply,
            title: Redacted::new(title.into()),
            options: vec![CardOption {
                id: Uuid::new_v4(),
                label: Redacted::new("Say yes".into()),
                body: Redacted::new("Friday works.".into()),
            }],
            sources: vec![SourceRef {
                app: "gmail".into(),
                url: "https://mail.example.com/m/1".into(),
                snippet: Redacted::new("lunch on friday?".into()),
            }],
            created_at: OffsetDateTime::from_unix_timestamp(unix).unwrap(),
        }
    }

    #[test]
    fn insert_then_get_round_trips() {
        let store = Store::open_in_memory().unwrap();
        let card = card_at(1_767_225_600, "Re: lunch");

        store.insert_card(&card).unwrap();

        assert_eq!(store.get_card(card.id).unwrap(), Some(card));
    }

    #[test]
    fn get_missing_card_is_none() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.get_card(Uuid::new_v4()).unwrap(), None);
    }

    #[test]
    fn list_is_newest_first() {
        let store = Store::open_in_memory().unwrap();
        let old = card_at(1_000, "old");
        let new = card_at(2_000, "new");
        store.insert_card(&old).unwrap();
        store.insert_card(&new).unwrap();

        assert_eq!(store.list_cards().unwrap(), vec![new, old]);
    }

    #[test]
    fn redacted_text_is_stored_as_plain_text() {
        let store = Store::open_in_memory().unwrap();
        let card = card_at(1_000, "Re: lunch");
        store.insert_card(&card).unwrap();

        let title: String = store
            .conn
            .query_row("SELECT title FROM cards", [], |row| row.get(0))
            .unwrap();
        assert_eq!(title, "Re: lunch");
    }

    #[test]
    fn duplicate_id_is_an_error_without_user_text() {
        let store = Store::open_in_memory().unwrap();
        let card = card_at(1_000, "very private subject");
        store.insert_card(&card).unwrap();

        let err = store.insert_card(&card).unwrap_err();

        assert!(matches!(err, StoreError::Sqlite(_)));
        assert!(!err.to_string().contains("private"));
    }

    #[test]
    fn corrupt_row_errors_without_user_text() {
        let store = Store::open_in_memory().unwrap();
        let card = card_at(1_000, "t");
        store.insert_card(&card).unwrap();
        store
            .conn
            .execute("UPDATE cards SET options = '{\"secret draft' ", [])
            .unwrap();

        let err = store.get_card(card.id).unwrap_err();

        assert_eq!(err.to_string(), "corrupt value in cards.options");
    }

    #[test]
    fn unknown_kind_is_corrupt() {
        let store = Store::open_in_memory().unwrap();
        let card = card_at(1_000, "t");
        store.insert_card(&card).unwrap();
        store
            .conn
            .execute("UPDATE cards SET kind = 'teleport'", [])
            .unwrap();

        assert!(matches!(
            store.list_cards().unwrap_err(),
            StoreError::Corrupt { column: "kind", .. }
        ));
    }
}
