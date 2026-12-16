/**
 * The single typed wrapper around Tauri commands (see CLAUDE.md). UI code calls `ipc.*`
 * and never `invoke` directly, so every command name, argument and result type lives here.
 */
import { invoke } from "@tauri-apps/api/core";

/**
 * Every Rust command the frontend may call, with its argument and result types.
 * Add an entry here when a new `#[tauri::command]` is registered in `src-tauri`.
 */
export interface Commands {
  app_version: { args: Record<string, never>; result: string };
}

export type CommandName = keyof Commands;

/** Thrown when a Tauri command rejects. Carries the command name so callers can tell them apart. */
export class IpcError extends Error {
  readonly command: CommandName;

  constructor(command: CommandName, message: string) {
    super(message);
    this.name = "IpcError";
    this.command = command;
  }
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
    throw new IpcError(command, rejectionMessage(reason));
  }
}

/** Convenience functions, one per command. */
export const ipc = {
  /** The app version from the Rust package metadata. */
  appVersion: () => call("app_version", {}),
};
