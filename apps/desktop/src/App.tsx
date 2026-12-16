import { type WindowLabel, toWindowLabel } from "./lib/windows";
import { MainPage } from "./pages/MainPage";
import { Placeholder } from "./pages/Placeholder";
import { SettingsPage } from "./pages/SettingsPage";

const PLACEHOLDERS: Record<Exclude<WindowLabel, "main" | "settings">, { title: string; description: string }> =
  {
    "command-bar": { title: "Command bar", description: "Ask anything. Coming in Phase 4." },
    notch: { title: "Notch", description: "Glanceable cards. Coming in Phase 8." },
    overlay: { title: "Overlay", description: "Tab autocomplete suggestions. Coming in Phase 5." },
    onboarding: { title: "Welcome to Prism", description: "Permission setup. Coming in Phase 3." },
  };

interface AppProps {
  /** The Tauri label of the window this page is rendered in. */
  windowLabel: string;
}

/** Picks the page for the current window. Unknown labels fall back to the main page. */
export default function App({ windowLabel }: AppProps) {
  const label = toWindowLabel(windowLabel) ?? "main";
  if (label === "main") {
    return <MainPage />;
  }
  if (label === "settings") {
    return <SettingsPage />;
  }
  return <Placeholder {...PLACEHOLDERS[label]} />;
}
