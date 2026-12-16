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
