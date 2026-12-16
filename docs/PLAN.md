# Prism build plan

Each phase is one Linear milestone. Each ticket lists its dependencies (`deps`) and
acceptance criteria (AC). Tickets with no unfinished deps can run in parallel.
Every phase ends with the definition of done in `CLAUDE.md` and a `docs/phase-N.md` report.

Ticket ids here (P0-1, …) are plan ids; Linear assigns its own ids when the tickets are created.

---

## Phase 0: Skeleton

- [ ] **P0-1 Workspace scaffold**. deps: none
  AC: Cargo workspace with all crates from `CLAUDE.md` as empty libs that compile; pnpm workspace;
  `rust-toolchain.toml`, `.editorconfig`, `.gitignore`; root scripts `lint`, `test`, `tauri`;
  `cargo test --workspace` and `pnpm test` pass (placeholder tests).
- [ ] **P0-2 Tauri app shell + tray**. deps: P0-1
  AC: `apps/desktop` Tauri 2 + React + TS + Vite + Tailwind; plugins global-shortcut, updater (disabled
  until P11), autostart, single-instance, notification, store, os, shell registered; tray icon with
  menu (Open, Settings, Pause capture, Quit); windows defined: main, command-bar, notch, overlay,
  settings, onboarding (empty placeholders); `pnpm tauri dev` starts on Linux.
- [ ] **P0-3 Core domain types**. deps: P0-1
  AC: `crates/core` has `Card`, `CardKind {Reply, Schedule, Compare, Change, Fyi}`, `SourceRef`,
  `InboxItem`, `Session`, `Snapshot`, `Action`, `ActionState`, `Verification`; serde round-trip tests;
  `Redacted<T>` wrapper whose Debug/Display print `[redacted]` (tested).
- [ ] **P0-4 SQLite store + migrations**. deps: P0-3
  AC: `crates/store` opens a DB in the OS app-data dir; versioned migrations (cards, actions,
  audit_log, sessions, snapshots, settings); FTS5 enabled; sqlite-vec loaded (or documented fallback
  in DECISIONS.md); tests on an in-memory DB including a failed-migration case.
- [ ] **P0-5 Keychain secrets**. deps: P0-1
  AC: `SecretStore` trait with `keyring` impl and in-memory mock; get/set/delete API keys and OAuth
  tokens; values wrapped in `Redacted`; test asserts secrets never appear in Debug output.
- [ ] **P0-6 LLM provider trait + 3 providers**. deps: P0-3, P0-5
  AC: `Provider` trait with streaming (`Stream<Item = Result<Delta>>`) and cancellation; Ollama,
  OpenRouter and Anthropic impls; fast/smart tier config; `wiremock` tests for streaming, errors and
  cancel; requests carrying user text call `privacy::scrub()` (stub ok until P3-4, but wired).
- [ ] **P0-7 Settings window**. deps: P0-2, P0-5, P0-6
  AC: pick provider + model per tier, enter API key (stored in keychain), "Test connection" button
  that streams a short reply; theme toggle; persisted via store plugin (non-secret values only).
- [ ] **P0-8 CI matrix**. deps: P0-2
  AC: GitHub Actions on ubuntu/macos/windows running fmt, clippy -D warnings, cargo test, pnpm lint,
  pnpm test, and a Tauri debug build; caches cargo + pnpm.

## Phase 1: Cards UI with mock data

- [ ] **P1-1 Mock card source**. deps: P0-3. AC: fixture cards of all 5 kinds with sources and snippets, served via a Tauri command.
- [ ] **P1-2 Card list + card components**. deps: P1-1. AC: one component per kind; source chip; hold Return shows original snippet; light/dark mode; reduced-motion respected.
- [ ] **P1-3 Keyboard model**. deps: P1-2. AC: Tab=action, Space=revise, Return=open source, ↑/↓ cards, ←/→ options, Esc dismiss/snooze; fully mouse-free; vitest tests for each key, including a key pressed with no card selected.
- [ ] **P1-4 Space-to-revise loop**. deps: P1-3, P0-6. AC: Space opens an input (typed; voice is a stub), re-drafts via the smart model with streaming; cancel with Esc; error state shown when the provider fails.
- [ ] **P1-5 Mock executor**. deps: P1-3. AC: Tab runs a mock action → pending → verified/failed states visible; nothing happens without Tab (test).

## Phase 2: First connectors (Google)

- [ ] **P2-1 OAuth2 PKCE loopback**. deps: P0-5. AC: generic PKCE flow with loopback redirect on a random port; tokens in keychain; refresh; tests with a mock auth server.
- [ ] **P2-2 Gmail connector**. deps: P2-1. AC: poll threads needing a reply → `InboxItem`; send reply; check Sent.
- [ ] **P2-3 Google Calendar connector**. deps: P2-1. AC: free/busy → 2–3 real free slots; create event; check event exists.
- [ ] **P2-4 Triage + CardBuilder**. deps: P2-2, P2-3, P0-6. AC: JSON-schema triage (needs user? kind? urgency?); `reply` and `schedule` cards built from real data; prompts in `crates/llm/prompts`.
- [ ] **P2-5 ActionExecutor + Verifier + audit log**. deps: P2-4, P0-4. AC: idempotency keys; persisted steps survive restart; verifier polls until confirmed or timeout; failed verification keeps card open; audit log view in UI.

## Phase 3: Capture

- [ ] **P3-1 FocusReader trait + mock**. deps: P0-3. AC: app, title, role, text, caret index, caret rect, is_secure.
- [ ] **P3-2 macOS AX impl**. deps: P3-1. AC: AXFocusedUIElement, AXValue, AXSelectedTextRange, AXBoundsForRange; AXSecureTextField skipped; AXManualAccessibility for Electron; permission prompt.
- [ ] **P3-3 Windows UIA impl**. deps: P3-1. AC: dedicated MTA thread; TextPattern2 caret range; ValuePattern; IsPassword.
- [ ] **P3-4 Linux AT-SPI impl**. deps: P3-1. AC: focus events, Text iface, caret offset + extents; ROLE_PASSWORD_TEXT skipped; accessibility env vars documented.
- [ ] **P3-5 Privacy crate**. deps: P0-3. AC: capture levels Titles/Shared apps/Everything; allow/block lists; denylists (editors, terminals, password managers, incognito, sign-in/payment); `scrub()` with regex + entropy and thorough tests.
- [ ] **P3-6 Permission onboarding**. deps: P3-2, P3-3, P3-4. AC: per-OS onboarding screens that check and explain each permission.

## Phase 4: Ask anything

- [ ] **P4-1 Global hotkey** (portal on Wayland + Hyprland bind fallback documented). deps: P0-2.
- [ ] **P4-2 Command bar** with frontmost-window context (scrubbed) and streaming answers. deps: P4-1, P3-1, P0-6.

## Phase 5: Tab anywhere

- [ ] **P5-1 KeyHook trait + mock + debounce (350 ms)**. deps: P3-1.
- [ ] **P5-2 TextInjector trait + mock**. deps: P0-1.
- [ ] **P5-3 Caret overlay** (non-activating, click-through, DPI/multi-monitor, capture-excluded). deps: P3-1.
- [ ] **P5-4 macOS** CGEventTap + injection. deps: P5-1, P5-2, P5-3, P3-2.
- [ ] **P5-5 Windows** WH_KEYBOARD_LL (ignore LLKHF_INJECTED) + SendInput. deps: P5-1, P5-2, P5-3, P3-3.
- [ ] **P5-6 Linux X11** XInput2 + XGrabKey on demand + xdotool. deps: P5-1, P5-2, P5-3, P3-4.
- [ ] **P5-7 Fcitx5 addon** for Wayland/Hyprland over a Unix socket. deps: P5-1.
- [ ] **P5-8 Fast-tier autocomplete engine**: 400 ms TTFT budget, ~20 tokens, cancel on keystroke, 5-min LRU by prefix hash; phrase/word acceptance; Tab-Tab full draft; per-app style samples; latency debug panel. deps: P5-1, P0-6.

## Phase 6: Memory

- [ ] **P6-1 Work-session segmentation + summaries**. deps: P3-1, P0-4.
- [ ] **P6-2 FTS5 + vector search**. deps: P0-4.
- [ ] **P6-3 Import AI memory**. deps: P6-2.
- [ ] **P6-4 Context retrieval for drafts/autocomplete with attribution**. deps: P6-1, P6-2.

## Phase 7: More connectors

- [ ] **P7-1 GitHub** (`change` cards: review/merge, verify merged). deps: P2-5.
- [ ] **P7-2 Slack**. deps: P2-5. **P7-3 Linear**. deps: P2-5. **P7-4 Notion**. deps: P2-5. **P7-5 Outlook (Graph)**. deps: P2-5.

## Phase 8: Notch + compare + urgency

- [ ] **P8-1 Notch window**. deps: P1-2. **P8-2 `compare` cards**. deps: P2-4. **P8-3 Urgency ranking**. deps: P2-4.

## Phase 9: Browser fallback

- [ ] **P9-1 Playwright sidecar** with hard confirmation gates before sign-in, payment or submit. deps: P2-5.

## Phase 10: MCP server

- [ ] **P10-1 rmcp server** (stdio + streamable HTTP on localhost) with tools `search_memory`, `list_cards`, `get_session`, `get_frontmost_context`; per-client allow prompt; setup docs for Claude Desktop, Claude Code, Cursor. deps: P6-4.

## Phase 11: Hardening

- [ ] **P11-1 Screen-share invisibility** (macOS sharingType none, Windows WDA_EXCLUDEFROMCAPTURE, Linux portal detection). deps: P5-3.
- [ ] **P11-2 Crash recovery**. deps: P2-5. **P11-3 Updater with signed manifests**. deps: P0-8.
- [ ] **P11-4 Installers** (.dmg universal, .msi + NSIS, .AppImage/.deb/.rpm; signing documented as optional). deps: P0-8.
- [ ] **P11-5 Accessibility pass on Prism UI**. deps: P1-3. **P11-6 Threat model in `docs/SECURITY.md`**. deps: none.
