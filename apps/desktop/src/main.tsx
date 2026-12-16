import { getCurrentWindow } from "@tauri-apps/api/window";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { ipc } from "./lib/ipc";
import { applyTheme, followSavedTheme } from "./lib/theme";
import "./index.css";

// Follow the OS theme until the saved Appearance setting has loaded.
applyTheme("system");
ipc
  .getSettings()
  .then((settings) => applyTheme(settings.theme))
  .catch(() => {
    // Keep the system theme; the settings window shows load errors.
  });
// Switch theme live when it is saved in the settings window.
followSavedTheme().catch(() => {
  // Without the listener the window picks up the new theme on its next start.
});

const root = document.getElementById("root");
if (!root) {
  throw new Error("index.html is missing the #root element");
}

// Every window loads the same bundle; its Tauri label decides which page to show.
createRoot(root).render(
  <StrictMode>
    <App windowLabel={getCurrentWindow().label} />
  </StrictMode>,
);
