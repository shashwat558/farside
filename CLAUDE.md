# CLAUDE.md: Prism

Prism is a privacy-first, keyboard-driven desktop assistant for macOS (arm64 + x64),
Windows 10/11 x64 and Linux (X11 + Wayland, incl. Hyprland). It turns work items from
connected accounts into actionable **cards**, and offers **Tab autocomplete** in any allowed
text field. It is a learning project: prefer clear, commented, idiomatic code over clever code.

> Inspired by opsis.app. Never use Opsis's name, logo, copy or branding anywhere.

The full plan lives in `docs/PLAN.md`. Phase reports go to `docs/phase-N.md`. Architecture
deviations go to `docs/DECISIONS.md`. Platform limits go to `docs/LIMITATIONS.md`.

## Hard rules (privacy and safety: never break these)

1. **Nothing leaves without Tab.** No side effect (send, merge, create event, submit) runs
   without an explicit Tab on that card. No auto-send, no "smart" shortcuts around it.
2. **Verify after acting.** A card is marked done only after the `Verifier` confirms the result
   at the source. If verification fails or times out, the card stays open and says so.
3. **No telemetry.** No analytics, crash reporters or phone-home calls of any kind.
4. **Never log user content.** No window text, drafts, prompts, completions, email bodies,
   OAuth tokens or API keys in logs, panics, error messages or test snapshots. Log ids, counts
   and timings only. Use the `Redacted<T>` wrapper (Debug/Display print `[redacted]`) for such values.
5. **Scrub before network.** Every network call that carries user text goes through
   `privacy::scrub()` (regex + entropy check for keys, tokens, passwords) first. Scrubber
   has unit tests; new secret patterns need a test.
6. **No keystroke logging, screen video or audio recording.** Capture is limited to window
   titles, short text snapshots of the focused field and activity counts.
7. **Never capture or intercept Tab in:** code editors, terminals, password fields, password
   managers, private/incognito windows, sign-in or payment pages. Denylists live in `crates/privacy`.
8. **Key hooks consume keys only while a suggestion is visible.** Otherwise events pass through untouched.
9. **Secrets live in the OS keychain** (`keyring` crate). Never in SQLite, config files, the
   Tauri store or env files committed to git.
10. **Overlays are capture-excluded** where the OS allows it, and never steal focus.
11. **Browser fallback stops and asks** before any sign-in, payment or irreversible submit.
12. **Every action is written to the audit log** the user can see.
13. Local-first: all data in local SQLite. No cloud sync.

## Repository layout

```
apps/desktop/          Tauri 2 app: src-tauri (Rust) + src (React + TS + Vite + Tailwind)
crates/core/           domain types: Card, CardKind, Session, Snapshot, Action, Verification, InboxItem
crates/capture/        trait FocusReader + per-OS impls + MockFocusReader
crates/input/          traits KeyHook, TextInjector + per-OS impls + mocks
crates/overlay/        caret-positioned, click-through, capture-excluded windows
crates/store/          SQLite (rusqlite) + FTS5 + sqlite-vec, migrations
crates/llm/            Provider trait, streaming, prompts in prompts/*.md, latency budgets
crates/connectors/     Gmail, GCal, GitHub, Slack, Linear, Notion, Outlook (OAuth2 PKCE loopback)
crates/agent/          triage -> CardBuilder -> ActionExecutor -> Verifier
crates/privacy/        denylists, secure-field detection, scrub(), capture levels
crates/mcp/            MCP server (rmcp): stdio + streamable HTTP on localhost
linux/ime/             Fcitx5 addon (then IBus engine) for Wayland autocomplete
sidecar/browser/       Node + Playwright browser-fallback agent (Tauri sidecar)
docs/                  PLAN, DECISIONS, LIMITATIONS, SECURITY, phase-N reports
```

## Conventions

- **Every OS-specific module sits behind a trait with a mock implementation.** The cards UI,
  agent and LLM layers must build and test on any OS using mocks. Gate OS code with
  `#[cfg(target_os = "...")]` in its own module file (`macos.rs`, `windows.rs`, `linux/`).
- Explain each platform-specific decision in a comment that cites the API used, and in `docs/`.
- Rust: edition 2021, `thiserror` for library errors, `anyhow` only in binaries, `tracing` for logs,
  `tokio` runtime. No `unwrap()` / `expect()` outside tests and `main` setup.
- TypeScript: strict mode, function components, hooks, no `any`. Tauri commands are typed via
  a single `src/lib/ipc.ts` wrapper.
- Prompts live in `crates/llm/prompts/*.md` and each has a test that renders it.
- Structured LLM outputs use JSON schema and are validated before use.
- Actions carry an idempotency key; executor steps are persisted so they survive restarts.
- Tests: unit tests next to code, integration tests in `tests/`. Network calls in tests use mocks
  (`wiremock`) and never real accounts.
- Commits: small, imperative subject (`capture: add AT-SPI caret extents`).

## Commands

```
pnpm install                  # JS deps (workspace root)
pnpm tauri dev                # run the desktop app (from apps/desktop or via root script)
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm lint                     # eslint + tsc --noEmit
pnpm test                     # vitest
```

Linux build deps: `webkit2gtk-4.1`, `libayatana-appindicator3`, `librsvg2`, `libxdo`,
`libdbus-1`, `pkg-config`. See `docs/phase-0.md` once written.

## Definition of done for every phase

`cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `pnpm lint`, `pnpm test` all pass;
`pnpm tauri dev` starts; `docs/phase-N.md` written (what was built, manual test steps per OS,
known gaps). Then stop and wait for the user.
