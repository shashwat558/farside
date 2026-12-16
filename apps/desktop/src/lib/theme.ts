import type { Theme } from "./ipc";

const DARK_QUERY = "(prefers-color-scheme: dark)";

let current: Theme = "system";
let listening = false;

function prefersDark(): boolean {
  // jsdom and very old webviews have no matchMedia; treat that as light.
  return typeof window.matchMedia === "function" && window.matchMedia(DARK_QUERY).matches;
}

function render(): void {
  const dark = current === "dark" || (current === "system" && prefersDark());
  document.documentElement.classList.toggle("dark", dark);
}

/**
 * Apply a theme to this window by toggling the `dark` class on <html>. With `system`,
 * the window keeps following the OS setting as it changes.
 */
export function applyTheme(theme: Theme): void {
  current = theme;
  if (!listening && typeof window.matchMedia === "function") {
    window.matchMedia(DARK_QUERY).addEventListener("change", render);
    listening = true;
  }
  render();
}
