// Native helpers with browser fallbacks.
import { inTauri } from "./api";

export async function pickResume(): Promise<string | null> {
  if (!inTauri) return "resume.pdf";
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ multiple: false, directory: false, filters: [{ name: "Resume", extensions: ["pdf", "docx", "txt", "md"] }] });
  return typeof r === "string" ? r : null;
}

export async function pickSavePath(defaultPath: string, ext: string, label: string): Promise<string | null> {
  if (!inTauri) return defaultPath;
  const { save } = await import("@tauri-apps/plugin-dialog");
  return save({ defaultPath, filters: [{ name: label, extensions: [ext] }] });
}

export async function openUrl(url: string) {
  if (!inTauri) {
    window.open(url, "_blank", "noopener");
    return;
  }
  const { openUrl } = await import("@tauri-apps/plugin-opener");
  await openUrl(url);
}

export async function reveal(path: string) {
  if (!inTauri) return;
  const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
  await revealItemInDir(path);
}

export async function showWindow() {
  if (!inTauri) return;
  const { getCurrentWindow } = await import("@tauri-apps/api/window");
  const w = getCurrentWindow();
  await w.show();
  await w.setFocus();
}

export const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform || navigator.userAgent);
export const mod = isMac ? "⌘" : "Ctrl";
