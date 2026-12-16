import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { IpcError, type Settings, ipc } from "../lib/ipc";
import { SettingsPage } from "./SettingsPage";

vi.mock("../lib/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("../lib/ipc")>();
  return {
    ...actual,
    ipc: {
      getSettings: vi.fn(),
      saveSettings: vi.fn(),
      saveApiKey: vi.fn(),
      hasApiKey: vi.fn(),
      testConnection: vi.fn(),
      onWindowHidden: vi.fn(),
    },
  };
});
const mocked = vi.mocked(ipc);

const FAKE_KEY = "sk-ant-test-not-a-real-key";

const DEFAULTS: Settings = {
  llm: {
    fast: { provider: "anthropic", model: "claude-haiku-5-5" },
    smart: { provider: "anthropic", model: "claude-sonnet-5-5" },
  },
  theme: "system",
};

beforeEach(() => {
  mocked.getSettings.mockResolvedValue(DEFAULTS);
  mocked.hasApiKey.mockImplementation((name) => Promise.resolve(name === "anthropic_api_key"));
  mocked.saveSettings.mockResolvedValue(null);
  mocked.saveApiKey.mockResolvedValue(null);
  mocked.onWindowHidden.mockResolvedValue(() => {});
});

function isDark(): boolean {
  return document.documentElement.classList.contains("dark");
}

afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

/** The fieldset for one tier ("Fast tier" / "Smart tier"). */
async function tier(name: string): Promise<HTMLElement> {
  return screen.findByRole("group", { name });
}

describe("SettingsPage", () => {
  it("loads saved settings and shows which keys are stored, without their values", async () => {
    render(<SettingsPage />);

    const fast = await tier("Fast tier");
    expect(within(fast).getByLabelText("Model")).toHaveProperty("value", "claude-haiku-5-5");
    expect(await screen.findByText("(Saved)")).toBeTruthy();
    expect(await screen.findByText("(Not set)")).toBeTruthy();
    expect(screen.getByLabelText(/Anthropic API key/)).toHaveProperty("type", "password");
    expect(screen.getByLabelText(/Anthropic API key/)).toHaveProperty("value", "");
  });

  it("saves an API key, clears the field and shows the saved state", async () => {
    render(<SettingsPage />);
    const input = await screen.findByLabelText(/OpenRouter API key/);

    fireEvent.change(input, { target: { value: FAKE_KEY } });
    fireEvent.click(within(input.closest("form") as HTMLElement).getByRole("button"));

    await screen.findByText("OpenRouter API key saved.");
    expect(mocked.saveApiKey).toHaveBeenCalledWith("openrouter_api_key", FAKE_KEY);
    expect(input).toHaveProperty("value", "");
    expect(document.body.textContent).not.toContain(FAKE_KEY);
  });

  it("rejects an empty API key without calling the backend", async () => {
    render(<SettingsPage />);
    const input = await screen.findByLabelText(/Anthropic API key/);

    fireEvent.change(input, { target: { value: "   " } });
    fireEvent.submit(input.closest("form") as HTMLElement);

    expect((await screen.findByRole("alert")).textContent).toBe("Enter an API key.");
    expect(mocked.saveApiKey).not.toHaveBeenCalled();
  });

  it("shows the backend error when saving a key fails", async () => {
    mocked.saveApiKey.mockRejectedValueOnce(
      new IpcError("save_api_key", "Could not reach the system keychain.", "keychain"),
    );
    render(<SettingsPage />);
    const input = await screen.findByLabelText(/Anthropic API key/);

    fireEvent.change(input, { target: { value: FAKE_KEY } });
    fireEvent.submit(input.closest("form") as HTMLElement);

    expect((await screen.findByRole("alert")).textContent).toContain("system keychain");
    // The typed key stays so the user can retry, but is never echoed into the page.
    expect(document.body.textContent).not.toContain(FAKE_KEY);
  });

  it("saves tier and theme changes, with provider defaults and trimmed model ids", async () => {
    render(<SettingsPage />);
    const fast = await tier("Fast tier");
    const smart = await tier("Smart tier");

    fireEvent.change(within(fast).getByLabelText("Provider"), { target: { value: "ollama" } });
    expect(within(fast).getByLabelText("Model")).toHaveProperty("value", "llama3.2");
    fireEvent.change(within(smart).getByLabelText("Model"), {
      target: { value: "  claude-opus-5-5 " },
    });
    fireEvent.click(screen.getByLabelText("Dark"));
    fireEvent.click(screen.getByRole("button", { name: "Save settings" }));

    await screen.findByText("Settings saved.");
    expect(mocked.saveSettings).toHaveBeenCalledWith({
      llm: {
        fast: { provider: "ollama", model: "llama3.2" },
        smart: { provider: "anthropic", model: "claude-opus-5-5" },
      },
      theme: "dark",
    });
    expect(document.documentElement.classList.contains("dark")).toBe(true);
  });

  it("reverts an unsaved theme preview when the page unmounts", async () => {
    const { unmount } = render(<SettingsPage />);
    await tier("Fast tier");

    fireEvent.click(screen.getByLabelText("Dark"));
    expect(isDark()).toBe(true);

    unmount();
    // Saved theme is "system", and jsdom has no matchMedia, so that renders light.
    expect(isDark()).toBe(false);
  });

  it("reverts an unsaved theme preview when the window is hidden", async () => {
    let onHidden: (() => void) | undefined;
    mocked.onWindowHidden.mockImplementation((handler) => {
      onHidden = handler;
      return Promise.resolve(() => {});
    });
    render(<SettingsPage />);
    await tier("Fast tier");
    await waitFor(() => expect(onHidden).toBeDefined());

    fireEvent.click(screen.getByLabelText("Dark"));
    expect(isDark()).toBe(true);

    act(() => onHidden?.());
    expect(isDark()).toBe(false);
    // Reopening the window shows the saved choice, not the abandoned preview.
    expect(screen.getByLabelText("System")).toHaveProperty("checked", true);
  });

  it("keeps a saved theme when the page unmounts", async () => {
    const { unmount } = render(<SettingsPage />);
    await tier("Fast tier");

    fireEvent.click(screen.getByLabelText("Dark"));
    fireEvent.click(screen.getByRole("button", { name: "Save settings" }));
    await screen.findByText("Settings saved.");

    unmount();
    expect(isDark()).toBe(true);
  });

  it("does not save when a model id is blank", async () => {
    render(<SettingsPage />);
    const fast = await tier("Fast tier");

    fireEvent.change(within(fast).getByLabelText("Model"), { target: { value: " " } });
    fireEvent.click(screen.getByRole("button", { name: "Save settings" }));

    expect((await screen.findByRole("alert")).textContent).toBe("Enter a model id for both tiers.");
    expect(mocked.saveSettings).not.toHaveBeenCalled();
  });

  it("streams the test reply and reports success", async () => {
    mocked.testConnection.mockImplementationOnce(async (_choice, onDelta) => {
      onDelta("o");
      onDelta("k");
      return { elapsed_ms: 42 };
    });
    render(<SettingsPage />);
    const fast = await tier("Fast tier");

    fireEvent.click(within(fast).getByRole("button", { name: /Test connection/ }));

    expect(await within(fast).findByText("Connected in 42 ms. Reply: ok")).toBeTruthy();
    expect(mocked.testConnection).toHaveBeenCalledWith(
      { provider: "anthropic", model: "claude-haiku-5-5" },
      expect.any(Function),
    );
  });

  it("shows the typed error when the test connection fails", async () => {
    mocked.testConnection.mockRejectedValueOnce(
      new IpcError(
        "test_connection",
        "Ollama: Could not reach Ollama at http://localhost:11434 (could not connect). Is Ollama running?",
        "unreachable",
      ),
    );
    render(<SettingsPage />);
    const smart = await tier("Smart tier");

    fireEvent.click(within(smart).getByRole("button", { name: /Test connection/ }));

    expect((await within(smart).findByRole("alert")).textContent).toContain("Is Ollama running?");
    await waitFor(() =>
      expect(within(smart).getByRole("button", { name: /Test connection/ })).toHaveProperty(
        "disabled",
        false,
      ),
    );
  });

  it("shows an error when settings cannot be loaded", async () => {
    mocked.getSettings.mockRejectedValueOnce(
      new IpcError("get_settings", "Could not read or write the settings file.", "store"),
    );
    render(<SettingsPage />);

    expect((await screen.findByRole("alert")).textContent).toContain("settings file");
  });
});
