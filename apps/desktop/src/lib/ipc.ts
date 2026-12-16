/**
 * The single typed wrapper around Tauri commands (see CLAUDE.md). UI code calls `ipc.*`
 * and never `invoke` directly, so every command name, argument and result type lives here.
 */
import { Channel, invoke } from "@tauri-apps/api/core";
import { type UnlistenFn, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

/** LLM backends, as named by `prism_llm::ProviderKind`. */
export type ProviderKind = "anthropic" | "openrouter" | "ollama";

/** A provider plus a model id on it (`prism_llm::ModelChoice`). */
export interface ModelChoice {
  provider: ProviderKind;
  model: string;
}

export type Theme = "light" | "dark" | "system";

/** Non-secret settings, persisted by the Rust side with the Tauri store plugin. */
export interface Settings {
  llm: { fast: ModelChoice; smart: ModelChoice };
  theme: Theme;
}

/** Keychain entries the settings window may write. Matches `settings::API_KEY_NAMES`. */
export type ApiKeyName = "anthropic_api_key" | "openrouter_api_key";

/** Result of a passed connection test. */
export interface TestOutcome {
  elapsed_ms: number;
}

/** Streamed during a connection test (`commands::TestEvent`). */
export type TestEvent = { event: "delta"; data: { text: string } };

/** Error kinds the settings commands reject with (`settings::ErrorKind`). */
export type ErrorKind =
  | "invalid_input"
  | "keychain"
  | "missing_key"
  | "invalid_key"
  | "unreachable"
  | "timeout"
  | "provider"
  | "store";

/**
 * Every Rust command the frontend may call, with its argument and result types.
 * Add an entry here when a new `#[tauri::command]` is registered in `src-tauri`.
 */
export interface Commands {
  app_version: { args: Record<string, never>; result: string };
  get_settings: { args: Record<string, never>; result: Settings };
  save_settings: { args: { settings: Settings }; result: null };
  save_api_key: { args: { name: ApiKeyName; value: string }; result: null };
  has_api_key: { args: { name: ApiKeyName }; result: boolean };
  test_connection: {
    args: { choice: ModelChoice; onEvent: Channel<TestEvent> };
    result: TestOutcome;
  };
}

export type CommandName = keyof Commands;

/** Sent to every window after settings are saved, with the saved theme. Matches `commands::THEME_CHANGED_EVENT`. */
export const THEME_CHANGED_EVENT = "theme-changed";
/** Sent to a window after it was hidden instead of closed. Matches `windows::WINDOW_HIDDEN_EVENT`. */
export const WINDOW_HIDDEN_EVENT = "window-hidden";

const THEMES: readonly Theme[] = ["light", "dark", "system"];

function isTheme(value: unknown): value is Theme {
  return THEMES.some((theme) => theme === value);
}

/** Thrown when a Tauri command rejects. Carries the command name so callers can tell them apart. */
export class IpcError extends Error {
  readonly command: CommandName;
  /** The error kind, when the command rejected with a typed `{ kind, message }` error. */
  readonly kind: string | undefined;

  constructor(command: CommandName, message: string, kind?: string) {
    super(message);
    this.name = "IpcError";
    this.command = command;
    this.kind = kind;
  }
}

/** Read `kind` from a typed `{ kind, message }` rejection, if there is one. */
function rejectionKind(reason: unknown): string | undefined {
  if (typeof reason === "object" && reason !== null && "kind" in reason) {
    const { kind } = reason;
    if (typeof kind === "string") return kind;
  }
  return undefined;
}

/** Turn whatever the Rust side rejected with into a readable message. */
function rejectionMessage(reason: unknown): string {
  if (typeof reason === "string") return reason;
  if (reason instanceof Error) return reason.message;
  if (typeof reason === "object" && reason !== null && "message" in reason) {
    const { message } = reason;
    if (typeof message === "string") return message;
  }
  return "command failed";
}

/** Call a command by name with typed arguments. Rejections become `IpcError`. */
export async function call<K extends CommandName>(
  command: K,
  args: Commands[K]["args"],
): Promise<Commands[K]["result"]> {
  try {
    return await invoke<Commands[K]["result"]>(command, args);
  } catch (reason: unknown) {
    throw new IpcError(command, rejectionMessage(reason), rejectionKind(reason));
  }
}

/** Convenience functions, one per command. */
export const ipc = {
  /** The app version from the Rust package metadata. */
  appVersion: () => call("app_version", {}),
  /** Saved non-secret settings, or the defaults. */
  getSettings: () => call("get_settings", {}),
  /** Validate and persist non-secret settings. */
  saveSettings: (settings: Settings) => call("save_settings", { settings }),
  /** Write an API key to the OS keychain. The key is never sent back to the UI. */
  saveApiKey: (name: ApiKeyName, value: string) => call("save_api_key", { name, value }),
  /** Whether a key is stored under `name`. */
  hasApiKey: (name: ApiKeyName) => call("has_api_key", { name }),
  /**
   * Stream a short reply from `choice`. `onDelta` gets each piece of reply text; the promise
   * resolves when the test passes and rejects with a typed `IpcError` when it fails.
   */
  testConnection: (choice: ModelChoice, onDelta: (text: string) => void) => {
    const onEvent = new Channel<TestEvent>();
    onEvent.onmessage = (message) => {
      if (message.event === "delta") onDelta(message.data.text);
    };
    return call("test_connection", { choice, onEvent });
  },
  /** Call `handler` with the new theme whenever settings are saved in any window. */
  onThemeChanged: (handler: (theme: Theme) => void): Promise<UnlistenFn> =>
    listen<unknown>(THEME_CHANGED_EVENT, (event) => {
      // Ignore anything that is not a known theme rather than trusting the payload shape.
      if (isTheme(event.payload)) handler(event.payload);
    }),
  /** Call `handler` when this window is hidden by its close button (the Rust side hides it). */
  onWindowHidden: (handler: () => void): Promise<UnlistenFn> =>
    getCurrentWindow().listen(WINDOW_HIDDEN_EVENT, () => handler()),
};
