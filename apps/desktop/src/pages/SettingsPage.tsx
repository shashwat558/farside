import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import {
  type ApiKeyName,
  IpcError,
  type ModelChoice,
  type ProviderKind,
  type Settings,
  type Theme,
  ipc,
} from "../lib/ipc";
import { applyTheme } from "../lib/theme";

type TierName = "fast" | "smart";

const PROVIDERS: { value: ProviderKind; label: string }[] = [
  { value: "anthropic", label: "Anthropic" },
  { value: "openrouter", label: "OpenRouter" },
  { value: "ollama", label: "Ollama (local)" },
];

/** Model filled in when the user switches a tier to another provider. */
const DEFAULT_MODELS: Record<ProviderKind, Record<TierName, string>> = {
  anthropic: { fast: "claude-haiku-5-5", smart: "claude-sonnet-5-5" },
  openrouter: { fast: "anthropic/claude-haiku-5-5", smart: "anthropic/claude-sonnet-5-5" },
  ollama: { fast: "llama3.2", smart: "llama3.2" },
};

const TIERS: { name: TierName; label: string; hint: string }[] = [
  { name: "fast", label: "Fast tier", hint: "Autocomplete and triage. Pick a quick, cheap model." },
  { name: "smart", label: "Smart tier", hint: "Drafting replies and summaries." },
];

const API_KEYS: { name: ApiKeyName; label: string }[] = [
  { name: "anthropic_api_key", label: "Anthropic API key" },
  { name: "openrouter_api_key", label: "OpenRouter API key" },
];

const THEMES: { value: Theme; label: string }[] = [
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
  { value: "system", label: "System" },
];

/** Shared look for focusable controls: a clearly visible ring for keyboard focus. */
const FOCUS =
  "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-500 focus-visible:ring-offset-2 dark:focus-visible:ring-offset-neutral-900";
const INPUT = `rounded border border-neutral-300 bg-white px-2 py-1 text-sm dark:border-neutral-600 dark:bg-neutral-800 ${FOCUS}`;
const BUTTON = `rounded bg-blue-600 px-3 py-1 text-sm font-medium text-white hover:bg-blue-700 disabled:opacity-50 ${FOCUS}`;
const SECONDARY_BUTTON = `rounded border border-neutral-300 px-3 py-1 text-sm hover:bg-neutral-100 disabled:opacity-50 dark:border-neutral-600 dark:hover:bg-neutral-800 ${FOCUS}`;

function errorMessage(e: unknown): string {
  return e instanceof IpcError ? e.message : "Something went wrong.";
}

/** The Settings window: LLM tiers, API keys and appearance. */
export function SettingsPage() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    ipc
      .getSettings()
      .then((s) => {
        if (!cancelled) setSettings(s);
      })
      .catch((e: unknown) => {
        if (!cancelled) setLoadError(errorMessage(e));
      });
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <main className="min-h-screen bg-neutral-50 p-6 text-neutral-900 dark:bg-neutral-900 dark:text-neutral-100">
      <h1 className="mb-4 text-xl font-semibold">Settings</h1>
      {loadError && (
        <p role="alert" className="text-sm text-red-600">
          Could not load settings: {loadError}
        </p>
      )}
      {settings && <SettingsForm initial={settings} />}
      <ApiKeysSection />
    </main>
  );
}

/** LLM tiers and appearance, saved together with one button. */
function SettingsForm({ initial }: { initial: Settings }) {
  const [settings, setSettings] = useState<Settings>(initial);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  // The last saved theme. An unsaved preview is reverted to it when the page goes away.
  const savedTheme = useRef<Theme>(initial.theme);

  useEffect(() => {
    // Closing the window only hides it (see `windows::close_action`), so the page stays
    // mounted. Drop the preview then, and on unmount, so the window shows the saved theme
    // (and the form the saved choice) when it is opened again.
    const revert = () => {
      applyTheme(savedTheme.current);
      setSettings((s) => (s.theme === savedTheme.current ? s : { ...s, theme: savedTheme.current }));
    };
    let unlisten: (() => void) | undefined;
    let mounted = true;
    ipc
      .onWindowHidden(revert)
      .then((stop) => {
        if (mounted) unlisten = stop;
        else stop();
      })
      .catch(() => {
        // Without the listener the preview is still reverted on unmount.
      });
    return () => {
      mounted = false;
      unlisten?.();
      applyTheme(savedTheme.current);
    };
  }, []);

  const setTier = (tier: TierName, choice: ModelChoice) => {
    setSettings((s) => ({ ...s, llm: { ...s.llm, [tier]: choice } }));
    setStatus(null);
  };

  const setTheme = (theme: Theme) => {
    setSettings((s) => ({ ...s, theme }));
    // Preview right away; it is persisted on Save.
    applyTheme(theme);
    setStatus(null);
  };

  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    setStatus(null);
    const trimmed: Settings = {
      ...settings,
      llm: {
        fast: { ...settings.llm.fast, model: settings.llm.fast.model.trim() },
        smart: { ...settings.llm.smart, model: settings.llm.smart.model.trim() },
      },
    };
    if (!trimmed.llm.fast.model || !trimmed.llm.smart.model) {
      setError("Enter a model id for both tiers.");
      return;
    }
    setSaving(true);
    try {
      await ipc.saveSettings(trimmed);
      savedTheme.current = trimmed.theme;
      setSettings(trimmed);
      setStatus("Settings saved.");
    } catch (e: unknown) {
      setError(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <form onSubmit={(e) => void onSubmit(e)} className="flex flex-col gap-6" noValidate>
      <section aria-labelledby="llm-heading" className="flex flex-col gap-4">
        <h2 id="llm-heading" className="text-lg font-medium">
          LLM
        </h2>
        {TIERS.map((tier) => (
          <TierFields
            key={tier.name}
            tier={tier.name}
            label={tier.label}
            hint={tier.hint}
            choice={settings.llm[tier.name]}
            onChange={(choice) => setTier(tier.name, choice)}
          />
        ))}
      </section>

      <section aria-labelledby="appearance-heading">
        <h2 id="appearance-heading" className="mb-2 text-lg font-medium">
          Appearance
        </h2>
        <fieldset className="flex gap-4">
          <legend className="sr-only">Theme</legend>
          {THEMES.map((t) => (
            <label key={t.value} className="flex items-center gap-1 text-sm">
              <input
                type="radio"
                name="theme"
                value={t.value}
                checked={settings.theme === t.value}
                onChange={() => setTheme(t.value)}
                className={FOCUS}
              />
              {t.label}
            </label>
          ))}
        </fieldset>
      </section>

      <div className="flex items-center gap-3">
        <button type="submit" className={BUTTON} disabled={saving}>
          Save settings
        </button>
        {status && (
          <p role="status" className="text-sm text-green-700 dark:text-green-400">
            {status}
          </p>
        )}
        {error && (
          <p role="alert" className="text-sm text-red-600">
            {error}
          </p>
        )}
      </div>
    </form>
  );
}

type TestState =
  | { phase: "idle" }
  | { phase: "running"; reply: string }
  | { phase: "passed"; reply: string; elapsedMs: number }
  | { phase: "failed"; message: string };

interface TierFieldsProps {
  tier: TierName;
  label: string;
  hint: string;
  choice: ModelChoice;
  onChange: (choice: ModelChoice) => void;
}

/** Provider + model for one tier, and its "Test connection" button. */
function TierFields({ tier, label, hint, choice, onChange }: TierFieldsProps) {
  const id = useId();
  const [test, setTest] = useState<TestState>({ phase: "idle" });

  const runTest = async () => {
    const model = choice.model.trim();
    if (!model) {
      setTest({ phase: "failed", message: "Enter a model id first." });
      return;
    }
    setTest({ phase: "running", reply: "" });
    let reply = "";
    try {
      const outcome = await ipc.testConnection({ ...choice, model }, (text) => {
        reply += text;
        setTest({ phase: "running", reply });
      });
      setTest({ phase: "passed", reply, elapsedMs: outcome.elapsed_ms });
    } catch (e: unknown) {
      setTest({ phase: "failed", message: errorMessage(e) });
    }
  };

  return (
    <fieldset className="flex flex-col gap-2 rounded border border-neutral-200 p-3 dark:border-neutral-700">
      <legend className="px-1 text-sm font-medium">{label}</legend>
      <p className="text-xs text-neutral-500">{hint}</p>
      <div className="flex flex-wrap items-end gap-3">
        <label className="flex flex-col gap-1 text-sm" htmlFor={`${id}-provider`}>
          Provider
          <select
            id={`${id}-provider`}
            className={INPUT}
            value={choice.provider}
            onChange={(e) => {
              const provider = PROVIDERS.find((p) => p.value === e.target.value)?.value;
              if (!provider) return;
              onChange({ provider, model: DEFAULT_MODELS[provider][tier] });
              setTest({ phase: "idle" });
            }}
          >
            {PROVIDERS.map((p) => (
              <option key={p.value} value={p.value}>
                {p.label}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-sm" htmlFor={`${id}-model`}>
          Model
          <input
            id={`${id}-model`}
            className={INPUT}
            value={choice.model}
            onChange={(e) => {
              onChange({ ...choice, model: e.target.value });
              setTest({ phase: "idle" });
            }}
            spellCheck={false}
            autoComplete="off"
            required
          />
        </label>
        <button
          type="button"
          className={SECONDARY_BUTTON}
          onClick={() => void runTest()}
          disabled={test.phase === "running"}
          aria-label={`Test connection for the ${tier} tier`}
        >
          {test.phase === "running" ? "Testing…" : "Test connection"}
        </button>
      </div>
      <div aria-live="polite" className="text-sm">
        {test.phase === "running" && <p className="text-neutral-500">Waiting for reply… {test.reply}</p>}
        {test.phase === "passed" && (
          <p className="text-green-700 dark:text-green-400">
            Connected in {test.elapsedMs} ms. Reply: {test.reply}
          </p>
        )}
        {test.phase === "failed" && (
          <p role="alert" className="text-red-600">
            {test.message}
          </p>
        )}
      </div>
    </fieldset>
  );
}

/** Password fields that write keys to the OS keychain. Saved keys are never shown again. */
function ApiKeysSection() {
  return (
    <section aria-labelledby="keys-heading" className="mt-6 flex flex-col gap-3">
      <h2 id="keys-heading" className="text-lg font-medium">
        API keys
      </h2>
      <p className="text-xs text-neutral-500">
        Keys are stored in your system keychain. Ollama runs locally and needs no key.
      </p>
      {API_KEYS.map((k) => (
        <ApiKeyField key={k.name} name={k.name} label={k.label} />
      ))}
    </section>
  );
}

function ApiKeyField({ name, label }: { name: ApiKeyName; label: string }) {
  const id = useId();
  const [value, setValue] = useState("");
  const [hasKey, setHasKey] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [justSaved, setJustSaved] = useState(false);

  useEffect(() => {
    let cancelled = false;
    ipc
      .hasApiKey(name)
      .then((has) => {
        if (!cancelled) setHasKey(has);
      })
      .catch((e: unknown) => {
        if (!cancelled) setError(errorMessage(e));
      });
    return () => {
      cancelled = true;
    };
  }, [name]);

  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setError(null);
    setJustSaved(false);
    if (!value.trim()) {
      setError("Enter an API key.");
      return;
    }
    setSaving(true);
    try {
      await ipc.saveApiKey(name, value);
      // Drop the key from memory as soon as it is stored.
      setValue("");
      setHasKey(true);
      setJustSaved(true);
    } catch (e: unknown) {
      setError(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  const statusText = hasKey === null ? "Checking…" : hasKey ? "Saved" : "Not set";

  return (
    <form onSubmit={(e) => void onSubmit(e)} className="flex flex-col gap-1" noValidate>
      <label htmlFor={id} className="text-sm">
        {label}{" "}
        <span
          className={`text-xs ${hasKey ? "text-green-700 dark:text-green-400" : "text-neutral-500"}`}
        >
          ({statusText})
        </span>
      </label>
      <div className="flex gap-2">
        <input
          id={id}
          type="password"
          className={`${INPUT} flex-1`}
          value={value}
          onChange={(e) => {
            setValue(e.target.value);
            setJustSaved(false);
          }}
          placeholder={hasKey ? "Enter a new key to replace the saved one" : "Paste your key"}
          autoComplete="off"
          spellCheck={false}
          aria-invalid={error !== null}
        />
        <button type="submit" className={BUTTON} disabled={saving}>
          Save key
        </button>
      </div>
      <div aria-live="polite" className="text-sm">
        {justSaved && <p className="text-green-700 dark:text-green-400">{label} saved.</p>}
        {error && (
          <p role="alert" className="text-red-600">
            {error}
          </p>
        )}
      </div>
    </form>
  );
}
