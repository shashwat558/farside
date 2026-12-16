import { getCurrentWindow } from "@tauri-apps/api/window";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./index.css";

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
