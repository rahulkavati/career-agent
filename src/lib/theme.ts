import type { UiSettings } from "./api";
import { inTauri } from "./api";

const dark = () => window.matchMedia("(prefers-color-scheme: dark)").matches;

/** Applies theme, accent and density to the document. "system" follows the OS and updates when it changes. */
export function applyUi(ui: UiSettings | undefined) {
  const theme = ui?.theme ?? "system";
  const resolved = theme === "system" ? (dark() ? "dark" : "light") : theme;
  const root = document.documentElement;
  root.dataset.theme = resolved;
  root.dataset.accent = ui?.accent && ui.accent !== "orange" ? ui.accent : "";
  root.dataset.density = ui?.density ?? "comfortable";
  if (inTauri) {
    void import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().setTheme(theme === "system" ? null : theme).catch(() => {}));
  }
}

export function watchSystemTheme(get: () => UiSettings | undefined) {
  const mq = window.matchMedia("(prefers-color-scheme: dark)");
  const on = () => applyUi(get());
  mq.addEventListener("change", on);
  return () => mq.removeEventListener("change", on);
}
