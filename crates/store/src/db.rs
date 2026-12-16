//! Opening the database: SQLite connection setup, sqlite-vec registration and migrations.

use std::path::Path;
use std::sync::Once;

use rusqlite::{Connection, OpenFlags};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::{Result, StoreError};
use crate::migrations;

/// Suggested file name for the database inside the app-data directory.
///
/// The directory itself comes from the caller (Tauri's `app_data_dir()`), so this crate
/// never hard-codes an OS path.
pub const DB_FILE_NAME: &str = "prism.sqlite3";

/// A handle to the local database, with the schema migrated to the latest version.
///
/// Wraps one `rusqlite::Connection`, which is `Send` but not `Sync`; share it between
/// threads behind a `Mutex`.
pub struct Store {
    pub(crate) conn: Connection,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Deliberately no path: it contains the user's home directory name.
        f.debug_struct("Store").finish_non_exhaustive()
    }
}

impl Store {
    /// Opens (or creates) the database file at `path` and migrates it.
    ///
    /// Missing parent directories are created. Pass a path inside the OS app-data
    /// directory, e.g. `app_data_dir().join(DB_FILE_NAME)`.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        register_sqlite_vec();
        // A path that starts with `file:` must be a plain file name, never a URI with query
        // parameters (e.g. `?mode=ro`). We open without SQLITE_OPEN_URI, but the bundled
        // SQLite is compiled with SQLITE_USE_URI=1, which turns URI parsing on globally, so
        // such a relative path is also prefixed with `./` (SQLite only parses names that
        // begin with `file:`).
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = Connection::open_with_flags(not_a_uri(path), flags)?;
        // WAL lets the UI read while the agent writes. In-memory databases ignore it.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    /// Opens a fresh, private in-memory database and migrates it. Used by tests.
    pub fn open_in_memory() -> Result<Self> {
        register_sqlite_vec();
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        // SQLite leaves foreign keys off by default, per connection.
        conn.pragma_update(None, "foreign_keys", true)?;
        migrations::migrate(&mut conn)?;
        Ok(Self { conn })
    }

    /// The schema version the database is at.
    pub fn schema_version(&self) -> Result<usize> {
        migrations::schema_version(&self.conn)
    }
}

/// Registers sqlite-vec with SQLite so every connection opened afterwards has the
/// `vec0` virtual table and `vec_*` functions.
///
/// The `sqlite-vec` crate compiles the extension from C and links it statically, so there
/// is no `.dylib` / `.dll` / `.so` to ship or load at runtime. `sqlite3_auto_extension` is
/// process-wide, so it only has to run once.
fn register_sqlite_vec() {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| {
        type EntryPoint = unsafe extern "C" fn(
            *mut rusqlite::ffi::sqlite3,
            *mut *mut std::os::raw::c_char,
            *const rusqlite::ffi::sqlite3_api_routines,
        ) -> std::os::raw::c_int;
        // SAFETY: `sqlite3_vec_init` is a standard SQLite extension entry point with exactly
        // the `EntryPoint` signature; the crate declares it as `fn()` only because it does
        // not depend on SQLite's types. Transmuting between function pointer types of the
        // real signature is sound, and SQLite calls it with valid arguments.
        let rc = unsafe {
            let entry = std::mem::transmute::<unsafe extern "C" fn(), EntryPoint>(
                sqlite_vec::sqlite3_vec_init,
            );
            rusqlite::ffi::sqlite3_auto_extension(Some(entry))
        };
        if rc != rusqlite::ffi::SQLITE_OK {
            // Not fatal for the rest of the store: only vector search will be missing.
            tracing::error!(rc, "failed to register sqlite-vec");
        }
    });
}

/// Returns `path` unchanged unless SQLite would read it as a URI (it starts with `file:`),
/// in which case it is prefixed with `./`. Absolute paths never start with `file:`.
fn not_a_uri(path: &Path) -> std::borrow::Cow<'_, Path> {
    if path.as_os_str().as_encoded_bytes().starts_with(b"file:") {
        std::borrow::Cow::Owned(Path::new(".").join(path))
    } else {
        std::borrow::Cow::Borrowed(path)
    }
}

/// Converts a timestamp to UTC unix nanoseconds for storage.
///
/// Integers sort correctly in SQL, unlike RFC 3339 strings with varying fraction digits.
pub(crate) fn to_nanos(
    at: OffsetDateTime,
    table: &'static str,
    column: &'static str,
) -> Result<i64> {
    i64::try_from(at.unix_timestamp_nanos()).map_err(|_| StoreError::Unstorable { table, column })
}

/// Converts stored unix nanoseconds back to a UTC timestamp.
pub(crate) fn from_nanos(
    nanos: i64,
    table: &'static str,
    column: &'static str,
) -> Result<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(nanos))
        .map_err(|_| StoreError::Corrupt { table, column })
}

/// Parses a stored UUID. The error never includes the bad value.
pub(crate) fn parse_uuid(text: &str, table: &'static str, column: &'static str) -> Result<Uuid> {
    Uuid::parse_str(text).map_err(|_| StoreError::Corrupt { table, column })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_store_is_migrated() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(
            store.schema_version().unwrap(),
            migrations::MIGRATIONS.len()
        );
    }

    #[test]
    fn file_store_creates_dirs_and_reopens() {
        let dir = std::env::temp_dir().join(format!("prism-store-test-{}", Uuid::new_v4()));
        let path = dir.join("nested").join(DB_FILE_NAME);

        let store = Store::open(&path).unwrap();
        assert!(path.exists());
        drop(store);

        // Reopening an existing, already-migrated file is fine.
        let store = Store::open(&path).unwrap();
        assert_eq!(
            store.schema_version().unwrap(),
            migrations::MIGRATIONS.len()
        );
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn fts5_is_available() {
        let store = Store::open_in_memory().unwrap();
        store
            .conn
            .execute(
                "INSERT INTO sessions (id, app, started_at) VALUES ('s1', 'notes', 0)",
                [],
            )
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO snapshots (id, session_id, window_title, text, captured_at)
                 VALUES ('a', 's1', 'Groceries', 'buy oat milk and bread', 0),
                        ('b', 's1', 'Standup', 'shipped the store crate', 0)",
                [],
            )
            .unwrap();

        let hit: String = store
            .conn
            .query_row(
                "SELECT s.id FROM snapshots_fts f JOIN snapshots s ON s.rowid = f.rowid
                 WHERE snapshots_fts MATCH 'oat'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(hit, "a");

        // The delete trigger removes the row from the index too.
        store
            .conn
            .execute("DELETE FROM snapshots WHERE id = 'a'", [])
            .unwrap();
        let left: i64 = store
            .conn
            .query_row(
                "SELECT count(*) FROM snapshots_fts WHERE snapshots_fts MATCH 'oat'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn fts_survives_vacuum() {
        let store = Store::open_in_memory().unwrap();
        store
            .conn
            .execute(
                "INSERT INTO sessions (id, app, started_at) VALUES ('s1', 'notes', 0)",
                [],
            )
            .unwrap();
        for (id, text) in [("a", "alpha"), ("b", "bravo"), ("c", "charlie")] {
            store
                .conn
                .execute(
                    "INSERT INTO snapshots (id, session_id, window_title, text, captured_at)
                     VALUES (?1, 's1', 'w', ?2, 0)",
                    [id, text],
                )
                .unwrap();
        }
        // Leave a gap in the rowids, which an implicit rowid could lose on VACUUM.
        store
            .conn
            .execute("DELETE FROM snapshots WHERE id = 'a'", [])
            .unwrap();

        store.conn.execute_batch("VACUUM").unwrap();

        let hit: String = store
            .conn
            .query_row(
                "SELECT s.id FROM snapshots_fts f JOIN snapshots s ON s.rowid = f.rowid
                 WHERE snapshots_fts MATCH 'charlie'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(hit, "c");
    }

    #[test]
    fn only_file_prefixed_paths_are_rewritten() {
        assert_eq!(not_a_uri(Path::new("file:x.db")), Path::new("./file:x.db"));
        assert_eq!(not_a_uri(Path::new("dir/x.db")), Path::new("dir/x.db"));
    }

    /// A relative path starting with `file:` must be a literal file name, not a URI.
    /// Unix only: `:` is not allowed in Windows file names.
    #[cfg(unix)]
    #[test]
    fn file_prefixed_path_is_not_a_uri() {
        let name = format!("file:prism-store-test-{}.sqlite3", Uuid::new_v4());
        let path = Path::new(&name);

        let store = Store::open(path).unwrap();
        drop(store);

        let exists = path.exists();
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{name}{suffix}"));
            // Clean up the URI-interpreted name too, in case the assertion below fails.
            let _ = std::fs::remove_file(format!("{}{suffix}", &name["file:".len()..]));
        }
        assert!(exists, "the literal `file:` name was not created");
    }

    #[test]
    fn sqlite_vec_is_loaded_and_searches() {
        let store = Store::open_in_memory().unwrap();
        let version: String = store
            .conn
            .query_row("SELECT vec_version()", [], |row| row.get(0))
            .unwrap();
        assert!(version.starts_with('v'));

        store
            .conn
            .execute_batch(
                "CREATE VIRTUAL TABLE temp.vecs USING vec0(embedding float[3]);
                 INSERT INTO temp.vecs (rowid, embedding) VALUES
                     (1, '[1.0, 0.0, 0.0]'),
                     (2, '[0.0, 1.0, 0.0]'),
                     (3, '[0.9, 0.1, 0.0]');",
            )
            .unwrap();
        let nearest: Vec<i64> = store
            .conn
            .prepare(
                "SELECT rowid FROM temp.vecs WHERE embedding MATCH '[1.0, 0.0, 0.0]'
                 ORDER BY distance LIMIT 2",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(nearest, vec![1, 3]);
    }

    #[test]
    fn timestamps_round_trip_through_nanos() {
        let at = OffsetDateTime::from_unix_timestamp_nanos(1_767_225_600_123_456_789).unwrap();
        let nanos = to_nanos(at, "t", "c").unwrap();
        assert_eq!(from_nanos(nanos, "t", "c").unwrap(), at);
    }

    #[test]
    fn bad_uuid_error_hides_the_value() {
        let err = parse_uuid("not-a-uuid-secret", "cards", "id").unwrap_err();
        assert!(!err.to_string().contains("secret"));
        assert_eq!(err.to_string(), "corrupt value in cards.id");
    }
}
