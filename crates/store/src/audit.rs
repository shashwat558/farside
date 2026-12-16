//! Audit log repository (hard rule 12: every action is written to a log the user can see).
//!
//! The table is append-only: SQL triggers reject `UPDATE` and `DELETE`.

use prism_core::Redacted;
use rusqlite::{params, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::db::{from_nanos, parse_uuid, to_nanos, Store};
use crate::error::Result;

const TABLE: &str = "audit_log";

/// An entry to append to the audit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAuditEntry {
    /// When it happened.
    pub at: OffsetDateTime,
    /// A short machine-readable event name, e.g. `"action.approved"` or `"action.verified"`.
    /// Not user text.
    pub event: String,
    /// The card involved, if any.
    pub card_id: Option<Uuid>,
    /// The action involved, if any.
    pub action_id: Option<Uuid>,
    /// Human-readable detail shown in the audit view. May quote user text, so redacted.
    pub detail: Redacted<String>,
}

/// An entry read back from the audit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry {
    /// Position in the log; increases with every append.
    pub id: i64,
    /// The appended fields.
    pub entry: NewAuditEntry,
}

impl Store {
    /// Appends an entry and returns its id.
    pub fn append_audit(&self, entry: &NewAuditEntry) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO audit_log (at, event, card_id, action_id, detail)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                to_nanos(entry.at, TABLE, "at")?,
                entry.event,
                entry.card_id.map(|id| id.to_string()),
                entry.action_id.map(|id| id.to_string()),
                entry.detail.expose(),
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        tracing::debug!(audit_id = id, "appended audit entry");
        Ok(id)
    }

    /// Lists the most recent `limit` entries, oldest first.
    pub fn list_audit(&self, limit: usize) -> Result<Vec<AuditEntry>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = self.conn.prepare(
            "SELECT id, at, event, card_id, action_id, detail FROM (
                 SELECT * FROM audit_log ORDER BY id DESC LIMIT ?1
             ) ORDER BY id ASC",
        )?;
        let raws = stmt
            .query_map([limit], RawAudit::from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        raws.into_iter().map(RawAudit::decode).collect()
    }
}

/// An audit row before decoding; see `RawCard` in `cards.rs` for why this is separate.
struct RawAudit {
    id: i64,
    at: i64,
    event: String,
    card_id: Option<String>,
    action_id: Option<String>,
    detail: String,
}

impl RawAudit {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            at: row.get(1)?,
            event: row.get(2)?,
            card_id: row.get(3)?,
            action_id: row.get(4)?,
            detail: row.get(5)?,
        })
    }

    fn decode(self) -> Result<AuditEntry> {
        Ok(AuditEntry {
            id: self.id,
            entry: NewAuditEntry {
                at: from_nanos(self.at, TABLE, "at")?,
                event: self.event,
                card_id: self
                    .card_id
                    .map(|id| parse_uuid(&id, TABLE, "card_id"))
                    .transpose()?,
                action_id: self
                    .action_id
                    .map(|id| parse_uuid(&id, TABLE, "action_id"))
                    .transpose()?,
                detail: self.detail.into(),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StoreError;

    fn entry(event: &str) -> NewAuditEntry {
        NewAuditEntry {
            at: OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap(),
            event: event.into(),
            card_id: Some(Uuid::new_v4()),
            action_id: None,
            detail: Redacted::new("Sent reply to Alice".into()),
        }
    }

    #[test]
    fn append_then_list_in_order() {
        let store = Store::open_in_memory().unwrap();
        let first = entry("action.approved");
        let second = entry("action.verified");

        let id1 = store.append_audit(&first).unwrap();
        let id2 = store.append_audit(&second).unwrap();
        assert!(id2 > id1);

        let listed = store.list_audit(10).unwrap();
        assert_eq!(
            listed,
            vec![
                AuditEntry {
                    id: id1,
                    entry: first
                },
                AuditEntry {
                    id: id2,
                    entry: second
                },
            ]
        );
    }

    #[test]
    fn list_limit_keeps_the_newest() {
        let store = Store::open_in_memory().unwrap();
        for event in ["a", "b", "c"] {
            store.append_audit(&entry(event)).unwrap();
        }

        let events: Vec<String> = store
            .list_audit(2)
            .unwrap()
            .into_iter()
            .map(|e| e.entry.event)
            .collect();
        assert_eq!(events, ["b", "c"]);
    }

    #[test]
    fn audit_log_rejects_update_and_delete() {
        let store = Store::open_in_memory().unwrap();
        store.append_audit(&entry("action.approved")).unwrap();

        let update = store
            .conn
            .execute("UPDATE audit_log SET event = 'rewritten'", []);
        let delete = store.conn.execute("DELETE FROM audit_log", []);

        assert!(update.is_err());
        assert!(delete.is_err());
        assert_eq!(
            store.list_audit(10).unwrap()[0].entry.event,
            "action.approved"
        );
    }

    #[test]
    fn corrupt_card_id_is_reported_without_value() {
        let store = Store::open_in_memory().unwrap();
        // Write a malformed row directly, as a damaged file might contain.
        store
            .conn
            .execute(
                "INSERT INTO audit_log (at, event, card_id, detail)
                 VALUES (0, 'x', 'private-text', 'd')",
                [],
            )
            .unwrap();

        let err = store.list_audit(10).unwrap_err();
        assert!(matches!(
            err,
            StoreError::Corrupt {
                column: "card_id",
                ..
            }
        ));
        assert!(!err.to_string().contains("private"));
    }
}
