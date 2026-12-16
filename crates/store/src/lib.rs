//! Local storage: SQLite (rusqlite) with FTS5 and sqlite-vec, plus schema migrations.
//! All user data stays on this machine.
//!
//! Secrets (API keys, OAuth tokens) are the exception: they go to the OS keychain via
//! [`secrets`], never into SQLite.
//!
//! Open the database with [`Store::open`] (a file in the OS app-data dir, chosen by the
//! caller) or [`Store::open_in_memory`] (tests). Both apply pending [`migrations`] first.

mod audit;
mod cards;
mod db;
mod error;
pub mod migrations;
pub mod secrets;

pub use audit::{AuditEntry, NewAuditEntry};
pub use db::{Store, DB_FILE_NAME};
pub use error::{Result, StoreError};

#[cfg(test)]
mod tests {
    #[test]
    fn crate_compiles() {
        assert_eq!(env!("CARGO_PKG_NAME"), "prism-store");
    }
}
