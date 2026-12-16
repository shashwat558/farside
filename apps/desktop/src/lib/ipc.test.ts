import { invoke } from "@tauri-apps/api/core";
import { afterEach, describe, expect, it, vi } from "vitest";
import { IpcError, ipc } from "./ipc";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const mockedInvoke = vi.mocked(invoke);

afterEach(() => {
  mockedInvoke.mockReset();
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
