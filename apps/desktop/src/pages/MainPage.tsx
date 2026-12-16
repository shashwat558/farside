import { useEffect, useState } from "react";
import { IpcError, ipc } from "../lib/ipc";

/** Placeholder for the main window. Shows the app version as a smoke test of the IPC path. */
export function MainPage() {
  const [version, setVersion] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    ipc
      .appVersion()
      .then((v) => {
        if (!cancelled) setVersion(v);
      })
      .catch((e: unknown) => {
        if (!cancelled) setError(e instanceof IpcError ? e.message : "unknown error");
      });
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <main className="flex min-h-screen flex-col items-center justify-center gap-2 bg-neutral-50 p-6 text-neutral-900 dark:bg-neutral-900 dark:text-neutral-100">
      <h1 className="text-xl font-semibold">Prism</h1>
      <p className="text-sm text-neutral-500">Cards will appear here.</p>
      {version && <p className="text-xs text-neutral-400">v{version}</p>}
      {error && (
        <p role="alert" className="text-xs text-red-600">
          Could not read the app version: {error}
        </p>
      )}
    </main>
  );
}
