import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { IpcError, ipc } from "./lib/ipc";

vi.mock("./lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./lib/ipc")>();
  return {
    ...actual,
    ipc: {
      appVersion: vi.fn(),
      getSettings: vi.fn(),
      hasApiKey: vi.fn(),
      onWindowHidden: vi.fn(() => Promise.resolve(() => {})),
    },
  };
});
const appVersion = vi.mocked(ipc.appVersion);
const getSettings = vi.mocked(ipc.getSettings);
const hasApiKey = vi.mocked(ipc.hasApiKey);

afterEach(() => {
  cleanup();
  appVersion.mockReset();
});

describe("App", () => {
  it("shows the main page with the app version", async () => {
    appVersion.mockResolvedValueOnce("0.1.0");

    render(<App windowLabel="main" />);

    expect(screen.getByRole("heading", { name: "Prism" })).toBeTruthy();
    expect(await screen.findByText("v0.1.0")).toBeTruthy();
  });

  it("shows an error when the version command fails", async () => {
    appVersion.mockRejectedValueOnce(new IpcError("app_version", "no backend"));

    render(<App windowLabel="main" />);

    expect((await screen.findByRole("alert")).textContent).toContain("no backend");
  });

  it.each([
    ["command-bar", "Command bar"],
    ["notch", "Notch"],
    ["overlay", "Overlay"],
    ["onboarding", "Welcome to Prism"],
  ])("shows the placeholder for the %s window", (label, title) => {
    render(<App windowLabel={label} />);

    expect(screen.getByRole("heading", { name: title })).toBeTruthy();
    expect(appVersion).not.toHaveBeenCalled();
  });

  it("shows the settings page in the settings window", async () => {
    getSettings.mockResolvedValueOnce({
      llm: {
        fast: { provider: "anthropic", model: "claude-haiku-5-5" },
        smart: { provider: "anthropic", model: "claude-sonnet-5-5" },
      },
      theme: "system",
    });
    hasApiKey.mockResolvedValue(false);

    render(<App windowLabel="settings" />);

    expect(screen.getByRole("heading", { name: "Settings" })).toBeTruthy();
    expect(await screen.findByRole("heading", { name: "LLM" })).toBeTruthy();
    expect(appVersion).not.toHaveBeenCalled();
  });

  it("falls back to the main page for an unknown window label", () => {
    appVersion.mockResolvedValueOnce("0.1.0");

    render(<App windowLabel="not-a-window" />);

    expect(screen.getByRole("heading", { name: "Prism" })).toBeTruthy();
  });
});
