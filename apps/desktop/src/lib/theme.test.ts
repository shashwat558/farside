import { afterEach, describe, expect, it, vi } from "vitest";
import { type Theme, ipc } from "./ipc";
import { applyTheme, followSavedTheme } from "./theme";

vi.mock("./ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./ipc")>();
  return { ...actual, ipc: { onThemeChanged: vi.fn() } };
});
const onThemeChanged = vi.mocked(ipc.onThemeChanged);

afterEach(() => {
  vi.resetAllMocks();
  applyTheme("light");
});

function isDark(): boolean {
  return document.documentElement.classList.contains("dark");
}

describe("followSavedTheme", () => {
  it("applies the theme broadcast after a save in another window", async () => {
    let handler: ((theme: Theme) => void) | undefined;
    const unlisten = vi.fn();
    onThemeChanged.mockImplementation((h) => {
      handler = h;
      return Promise.resolve(unlisten);
    });
    applyTheme("light");

    const stop = await followSavedTheme();
    expect(onThemeChanged).toHaveBeenCalledOnce();

    handler?.("dark");
    expect(isDark()).toBe(true);
    handler?.("light");
    expect(isDark()).toBe(false);

    stop();
    expect(unlisten).toHaveBeenCalledOnce();
  });

  it("rejects when the listener cannot be registered", async () => {
    onThemeChanged.mockRejectedValueOnce(new Error("not allowed"));

    await expect(followSavedTheme()).rejects.toThrow("not allowed");
  });
});
