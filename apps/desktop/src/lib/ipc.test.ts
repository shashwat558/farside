import { invoke } from "@tauri-apps/api/core";
import { type Event, listen } from "@tauri-apps/api/event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { IpcError, THEME_CHANGED_EVENT, type Theme, ipc } from "./ipc";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
const mockedInvoke = vi.mocked(invoke);
const mockedListen = vi.mocked(listen);

afterEach(() => {
  mockedInvoke.mockReset();
  mockedListen.mockReset();
});

describe("ipc", () => {
  it("returns the result of a successful command", async () => {
    mockedInvoke.mockResolvedValueOnce("1.2.3");

    await expect(ipc.appVersion()).resolves.toBe("1.2.3");
    expect(mockedInvoke).toHaveBeenCalledWith("app_version", {});
  });

  it("surfaces a rejected command as a typed IpcError", async () => {
    mockedInvoke.mockRejectedValueOnce("backend exploded");

    const error: unknown = await ipc.appVersion().catch((e: unknown) => e);

    expect(error).toBeInstanceOf(IpcError);
    expect(error).toMatchObject({ command: "app_version", message: "backend exploded" });
  });

  it("reads the message from an error object rejection", async () => {
    mockedInvoke.mockRejectedValueOnce({ message: "structured failure" });

    await expect(ipc.appVersion()).rejects.toThrow(new IpcError("app_version", "structured failure"));
  });

  it("falls back to a generic message for an unknown rejection shape", async () => {
    mockedInvoke.mockRejectedValueOnce(42);

    await expect(ipc.appVersion()).rejects.toThrow("command failed");
  });
});

describe("ipc.onThemeChanged", () => {
  it("passes valid theme payloads to the handler and ignores anything else", async () => {
    let deliver: ((event: Event<unknown>) => void) | undefined;
    const unlisten = vi.fn();
    mockedListen.mockImplementationOnce((_name, handler) => {
      deliver = handler as (event: Event<unknown>) => void;
      return Promise.resolve(unlisten);
    });
    const seen: Theme[] = [];

    const stop = await ipc.onThemeChanged((theme) => seen.push(theme));
    expect(mockedListen).toHaveBeenCalledWith(THEME_CHANGED_EVENT, expect.any(Function));

    deliver?.({ event: THEME_CHANGED_EVENT, id: 1, payload: "dark" });
    deliver?.({ event: THEME_CHANGED_EVENT, id: 2, payload: "purple" });
    deliver?.({ event: THEME_CHANGED_EVENT, id: 3, payload: { theme: "light" } });
    expect(seen).toEqual(["dark"]);

    stop();
    expect(unlisten).toHaveBeenCalledOnce();
  });
});
