# Decisions

Architecture choices and deviations from `docs/PLAN.md`, newest last.

## FAR-5: secret storage lives in `crates/store`

**Decision:** The `SecretStore` trait, `KeyringSecretStore` (OS keychain via the `keyring`
crate, service name `prism`) and the `MemorySecretStore` test mock all live in
`crates/store/src/secrets.rs` (package `prism-store`). Returned secrets are wrapped in a local
`SecretValue` type until `prism_core::Redacted` (FAR-4) lands.

**Why:** FAR-4 is building `crates/core` in parallel, so putting the trait there would cause
merge conflicts. `store` already owns persistence, and secrets are persistence that happens to
go to the keychain instead of SQLite.

## FAR-6: SQLite store layout

**Decisions:**

- **Hand-rolled migration runner** (`crates/store/src/migrations.rs`) on `PRAGMA user_version`
  instead of `rusqlite_migration`. It is about 30 lines, has no extra dependency, and lets the
  tests feed it a deliberately broken migration list. Each migration and its version bump run
  in one `IMMEDIATE` transaction, so a failure rolls the whole step back. A database with a
  newer version than the build knows is refused, not opened.
- **sqlite-vec is linked statically** via the `sqlite-vec` crate (it compiles `sqlite-vec.c`
  with `cc`) and registered once per process with `sqlite3_auto_extension`. No runtime
  extension loading, so there is no `.so` / `.dylib` / `.dll` to ship. Built and tested on
  Linux; macOS and Windows are covered by the CI matrix (FAR-8). If a platform build breaks,
  the fallback is brute-force cosine similarity in Rust over embeddings stored as BLOBs, which
  is fast enough for the tens of thousands of rows Phase 6 expects.
- **No `vec0` table yet.** The embedding dimension depends on the embedding model chosen in
  Phase 6 (memory), and a `vec0` table fixes it at creation. That phase adds the table in a
  new migration. Phase 0 only proves the extension loads and answers a KNN query.
- **FTS5** comes from rusqlite's `bundled` feature (same SQLite on every OS).
  `snapshots_fts` is an external-content index over `snapshots.window_title` and
  `snapshots.text`, kept in sync by triggers. It is keyed on an explicit
  `snapshots.rowid INTEGER PRIMARY KEY` (the UUID is `id TEXT UNIQUE`) so VACUUM cannot
  renumber rows under the index. Session text is searched via its snapshots (`session_id`).
- **A path starting with `file:` is a plain file name, not a URI.** Files are opened without
  `SQLITE_OPEN_URI`, but rusqlite's bundled SQLite is built with `SQLITE_USE_URI=1` (URIs on
  globally), so `Store::open` also prefixes such relative paths with `./`.
- **Timestamps are UTC unix nanoseconds (`INTEGER`)**, so `ORDER BY` is correct; RFC 3339
  strings with varying fraction digits do not sort lexically.
- **Nested card data** (`options`, `sources`) is stored as JSON text; enums use their serde
  names (`"reply"`, `"fyi"`) so the DB and IPC spell them the same.
- **`audit_log` is append-only**, enforced by triggers that abort `UPDATE` and `DELETE`.
- **Redacted fields are stored as plain text.** The database is local and the user's own;
  `Redacted` only guards logs. Store errors name tables and columns, never row values.
