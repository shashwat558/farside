# Captain plan: Phase 0: Skeleton (Linear project Prism, P-FAR-1)
staging branch: staging/phase-0-skeleton

## Slice 1
- FAR-2 Workspace scaffold (Cargo + pnpm) -> captain/far-2-workspace-scaffold

## Slice 2 (parallel, after slice 1 merged)
- FAR-3 Tauri 2 app shell, tray and window definitions -> captain/far-3-tauri-shell
- FAR-4 Core domain types and Redacted wrapper -> captain/far-4-core-types
- FAR-5 Keychain secret storage -> captain/far-5-keychain-secrets

## Slice 3 (parallel, after slice 2 merged)
- FAR-6 SQLite store with migrations, FTS5 and sqlite-vec -> captain/far-6-sqlite-store
- FAR-7 LLM provider trait with Ollama, OpenRouter and Anthropic -> captain/far-7-llm-providers
- FAR-8 CI matrix build on GitHub Actions -> captain/far-8-ci-matrix

## Slice 4
- FAR-9 Settings window: providers, API keys, test connection -> captain/far-9-settings-window

## Moved / excluded tickets and why
- None excluded. Coupling note: FAR-4 and FAR-5 both could touch crates/core; FAR-5 is told to
  put SecretStore in crates/store/src/secrets.rs to avoid conflicts. Root Cargo.toml / Cargo.lock
  edits will overlap lightly in every slice; resolved by rebasing on merge.
- Proovit step skipped: desktop app, no staging_url. Manual test steps go in docs/phase-0.md.
