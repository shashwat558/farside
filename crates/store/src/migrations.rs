//! Versioned schema migrations, tracked with SQLite's `PRAGMA user_version`.
//!
//! [`MIGRATIONS`] is an append-only list: entry `i` upgrades the schema from version `i` to
//! version `i + 1`. Never edit or reorder a migration that has shipped; add a new one.
//!
//! Each migration runs in its own transaction together with the `user_version` bump, so a
//! failing migration leaves the database exactly as it was before that step.

use rusqlite::{Connection, TransactionBehavior};

use crate::error::{Result, StoreError};

/// Every migration, oldest first. The schema version equals the number applied.
pub const MIGRATIONS: &[&str] = &[
    // v1: the Phase 0 schema.
    r#"
    -- Actionable cards. `options` and `sources` are JSON arrays of prism_core::CardOption
    -- and prism_core::SourceRef. Timestamps are UTC unix nanoseconds.
    CREATE TABLE cards (
        id          TEXT PRIMARY KEY NOT NULL,
        kind        TEXT NOT NULL,
        title       TEXT NOT NULL,
        options     TEXT NOT NULL,
        sources     TEXT NOT NULL,
        created_at  INTEGER NOT NULL
    );
    CREATE INDEX cards_created_at ON cards (created_at);

    -- Actions the user approved with Tab. The idempotency key is unique so a retry can
    -- never create a second row for the same approval.
    CREATE TABLE actions (
        id               TEXT PRIMARY KEY NOT NULL,
        card_id          TEXT NOT NULL REFERENCES cards (id),
        option_id        TEXT NOT NULL,
        idempotency_key  TEXT NOT NULL UNIQUE,
        state            TEXT NOT NULL,
        created_at       INTEGER NOT NULL,
        updated_at       INTEGER NOT NULL
    );
    CREATE INDEX actions_card_id ON actions (card_id);

    -- Append-only record of everything the app did (hard rule 12). The triggers below
    -- refuse updates and deletes so entries cannot be rewritten after the fact.
    CREATE TABLE audit_log (
        id         INTEGER PRIMARY KEY AUTOINCREMENT,
        at         INTEGER NOT NULL,
        event      TEXT NOT NULL,
        card_id    TEXT,
        action_id  TEXT,
        detail     TEXT NOT NULL
    );
    CREATE TRIGGER audit_log_no_update BEFORE UPDATE ON audit_log
    BEGIN
        SELECT RAISE(ABORT, 'audit_log is append-only');
    END;
    CREATE TRIGGER audit_log_no_delete BEFORE DELETE ON audit_log
    BEGIN
        SELECT RAISE(ABORT, 'audit_log is append-only');
    END;

    -- Focused-work sessions; `ended_at` is NULL while the session is open.
    CREATE TABLE sessions (
        id          TEXT PRIMARY KEY NOT NULL,
        app         TEXT NOT NULL,
        started_at  INTEGER NOT NULL,
        ended_at    INTEGER
    );

    -- Short text captures of the focused field (hard rule 6).
    -- `rowid` is declared explicitly as INTEGER PRIMARY KEY so it is stable: the FTS index
    -- below is keyed on it, and VACUUM may renumber an implicit rowid (which a TEXT primary
    -- key would leave us with) and desync the index.
    CREATE TABLE snapshots (
        rowid         INTEGER PRIMARY KEY,
        id            TEXT UNIQUE NOT NULL,
        session_id    TEXT NOT NULL REFERENCES sessions (id),
        window_title  TEXT NOT NULL,
        text          TEXT NOT NULL,
        captured_at   INTEGER NOT NULL
    );
    CREATE INDEX snapshots_session_id ON snapshots (session_id);

    -- Full-text index over snapshot text. External-content table: the text lives once, in
    -- `snapshots`, and the triggers keep the index in sync. Session text is searched through
    -- its snapshots (join on `snapshots.session_id`).
    CREATE VIRTUAL TABLE snapshots_fts USING fts5 (
        window_title,
        text,
        content = 'snapshots',
        content_rowid = 'rowid'
    );
    CREATE TRIGGER snapshots_fts_insert AFTER INSERT ON snapshots
    BEGIN
        INSERT INTO snapshots_fts (rowid, window_title, text)
        VALUES (new.rowid, new.window_title, new.text);
    END;
    CREATE TRIGGER snapshots_fts_delete AFTER DELETE ON snapshots
    BEGIN
        INSERT INTO snapshots_fts (snapshots_fts, rowid, window_title, text)
        VALUES ('delete', old.rowid, old.window_title, old.text);
    END;
    CREATE TRIGGER snapshots_fts_update AFTER UPDATE ON snapshots
    BEGIN
        INSERT INTO snapshots_fts (snapshots_fts, rowid, window_title, text)
        VALUES ('delete', old.rowid, old.window_title, old.text);
        INSERT INTO snapshots_fts (rowid, window_title, text)
        VALUES (new.rowid, new.window_title, new.text);
    END;

    -- App preferences as key/value pairs. Never secrets: API keys and OAuth tokens go to
    -- the OS keychain via crate::secrets (hard rule 9).
    CREATE TABLE settings (
        key    TEXT PRIMARY KEY NOT NULL,
        value  TEXT NOT NULL
    );
    "#,
];

/// Reads the schema version stored in the database header.
pub fn schema_version(conn: &Connection) -> Result<usize> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    // user_version is a 32-bit signed int; we only ever write small positive values.
    usize::try_from(version).map_err(|_| StoreError::Corrupt {
        table: "pragma",
        column: "user_version",
    })
}

/// Applies every migration in [`MIGRATIONS`] that the database has not seen yet.
///
/// Running it again on an up-to-date database does nothing.
pub fn migrate(conn: &mut Connection) -> Result<()> {
    run(conn, MIGRATIONS)
}

/// The migration runner, taking the list as a parameter so tests can feed it a broken one.
pub(crate) fn run(conn: &mut Connection, migrations: &[&str]) -> Result<()> {
    let current = schema_version(conn)?;
    if current > migrations.len() {
        return Err(StoreError::SchemaTooNew {
            found: current,
            supported: migrations.len(),
        });
    }

    for (index, sql) in migrations.iter().enumerate().skip(current) {
        let version = index + 1;
        // IMMEDIATE takes the write lock up front, so two app instances cannot both
        // decide to run the same migration.
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|source| StoreError::Migration { version, source })?;
        let applied = tx
            .execute_batch(sql)
            .and_then(|()| tx.pragma_update(None, "user_version", version as i64));
        match applied {
            Ok(()) => tx
                .commit()
                .map_err(|source| StoreError::Migration { version, source })?,
            // Dropping `tx` without commit rolls the whole step back, including any
            // statements in `sql` that did succeed.
            Err(source) => return Err(StoreError::Migration { version, source }),
        }
        tracing::info!(version, "applied schema migration");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table_names(conn: &Connection) -> Vec<String> {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap();
        stmt.query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn migrations_apply_from_zero() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(schema_version(&conn).unwrap(), 0);

        migrate(&mut conn).unwrap();

        assert_eq!(schema_version(&conn).unwrap(), MIGRATIONS.len());
        let tables = table_names(&conn);
        for expected in [
            "actions",
            "audit_log",
            "cards",
            "sessions",
            "settings",
            "snapshots",
            "snapshots_fts",
        ] {
            assert!(tables.iter().any(|t| t == expected), "missing {expected}");
        }
    }

    #[test]
    fn rerunning_migrations_is_a_no_op() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        let before = table_names(&conn);

        // A second run must not try to re-create tables (which would fail) or bump the
        // version.
        migrate(&mut conn).unwrap();

        assert_eq!(schema_version(&conn).unwrap(), MIGRATIONS.len());
        assert_eq!(table_names(&conn), before);
    }

    #[test]
    fn broken_migration_rolls_back_and_errors() {
        let mut conn = Connection::open_in_memory().unwrap();
        let broken: &[&str] = &[
            "CREATE TABLE first (id INTEGER PRIMARY KEY);",
            // The first statement succeeds, the second is invalid SQL. Both must be undone.
            "CREATE TABLE second (id INTEGER PRIMARY KEY); THIS IS NOT SQL;",
        ];

        let err = run(&mut conn, broken).unwrap_err();

        assert!(
            matches!(err, StoreError::Migration { version: 2, .. }),
            "unexpected error: {err}"
        );
        // Version 1 committed, version 2 rolled back completely.
        assert_eq!(schema_version(&conn).unwrap(), 1);
        let tables = table_names(&conn);
        assert!(tables.iter().any(|t| t == "first"));
        assert!(!tables.iter().any(|t| t == "second"));
    }

    #[test]
    fn newer_schema_is_refused() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", 999).unwrap();

        let err = migrate(&mut conn).unwrap_err();

        assert!(matches!(err, StoreError::SchemaTooNew { found: 999, .. }));
    }
}
