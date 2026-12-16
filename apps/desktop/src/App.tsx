import { type WindowLabel, toWindowLabel } from "./lib/windows";
import { MainPage } from "./pages/MainPage";
import { Placeholder } from "./pages/Placeholder";

const PLACEHOLDERS: Record<Exclude<WindowLabel, "main">, { title: string; description: string }> =
  {
    "command-bar": { title: "Command bar", description: "Ask anything. Coming in Phase 4." },
    notch: { title: "Notch", description: "Glanceable cards. Coming in Phase 8." },
    overlay: { title: "Overlay", description: "Tab autocomplete suggestions. Coming in Phase 5." },
    settings: { title: "Settings", description: "Providers, models and theme. Coming soon." },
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
  return <Placeholder {...PLACEHOLDERS[label]} />;
}
