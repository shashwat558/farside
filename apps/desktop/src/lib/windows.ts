/**
 * The window labels declared in `src-tauri/tauri.conf.json`. Keep the two in sync:
 * the Rust side looks windows up by these same strings.
 */
export const WINDOW_LABELS = [
  "main",
  "command-bar",
  "notch",
  "overlay",
  "settings",
  "onboarding",
] as const;

export type WindowLabel = (typeof WINDOW_LABELS)[number];

/** Narrow an arbitrary label to a known window, or `undefined` if it is not one of ours. */
export function toWindowLabel(label: string): WindowLabel | undefined {
  return WINDOW_LABELS.find((known) => known === label);
}
