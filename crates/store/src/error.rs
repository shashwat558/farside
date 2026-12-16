//! Errors from the SQLite store.
//!
//! Hard rule 4: messages carry table names, column names and versions only. They never
//! include row contents, because rows hold user text (card titles, drafts, snapshots).

/// Errors returned by [`crate::Store`] and the migration runner.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The database directory could not be created. `std::io::Error` messages describe the
    /// OS error only, not the path.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    /// SQLite itself failed (I/O, constraint, bad SQL). rusqlite messages name columns and
    /// constraints, not the values that were bound.
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    /// A migration failed. Its transaction was rolled back, so the schema is still at
    /// `version - 1`.
    #[error("migration to schema version {version} failed: {source}")]
    Migration {
        /// The schema version the failed migration would have produced.
        version: usize,
        /// The underlying SQLite error.
        source: rusqlite::Error,
    },

    /// The database was written by a newer build of the app and has a schema this build
    /// does not know how to read.
    #[error("database schema version {found} is newer than this build supports ({supported})")]
    SchemaTooNew {
        /// The `user_version` found in the file.
        found: usize,
        /// The highest version this build knows.
        supported: usize,
    },

    /// A stored value could not be decoded (bad UUID, unknown enum value, broken JSON).
    /// Only the table and column are reported; the value itself may be user text.
    #[error("corrupt value in {table}.{column}")]
    Corrupt {
        /// Table the bad value was read from.
        table: &'static str,
        /// Column the bad value was read from.
        column: &'static str,
    },

    /// A value could not be encoded for storage (e.g. a timestamp outside the range an
    /// `i64` of nanoseconds can hold, roughly years 1678 to 2262).
    #[error("value for {table}.{column} cannot be stored")]
    Unstorable {
        /// Table the value was meant for.
        table: &'static str,
        /// Column the value was meant for.
        column: &'static str,
    },
}

/// Shorthand for results from this module.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;
