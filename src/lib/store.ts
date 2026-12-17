import { create } from "zustand";
import { api, errorText, type ScanProgress, type Settings } from "./api";

export type View = "today" | "jobs" | "applications" | "profile" | "preferences" | "companies" | "assistant" | "settings" | "browser";
export type Phase = "splash" | "onboarding" | "setup" | "app" | "error";

interface Toast { id: number; text: string; tone: "info" | "error"; action?: { label: string; run: () => void } }

interface AppStore {
  phase: Phase;
  bootError: string | null;
  settings: Settings | null;
  hasKey: boolean;
  hasProfile: boolean;
  platform: string;
  version: string;
  view: View;
  jobFocus: string | null;
  /** Bumped when the backend changes the job list outside a scan (e.g. the startup rescore). */
  jobsRev: number;
  /** Bumped whenever an application is added, changes status or is undone, so every count and button re-checks. */
  appsRev: number;
  bumpApps: () => void;
  /** The search options sheet is open. */
  searchOpen: boolean;
  browse: { jobId: string | null; url?: string; auto: boolean } | null;
  back: View;
  discoverOpen: boolean;
  pendingDiscover: number;
  scan: ScanProgress | null;
  toasts: Toast[];
  boot: () => Promise<void>;
  setPhase: (p: Phase) => void;
  go: (v: View, jobId?: string | null) => void;
  openBrowser: (jobId: string | null, auto: boolean, url?: string) => void;
  update: (patch: (s: Settings) => Settings) => Promise<void>;
  setScan: (p: ScanProgress | null) => void;
  setFlags: (f: Partial<Pick<AppStore, "hasKey" | "hasProfile">>) => void;
  toast: (text: string, tone?: Toast["tone"], action?: Toast["action"]) => void;
  dismissToast: (id: number) => void;
  /** Marks the job Applied (the user's word), with Undo in the toast. */
  markApplied: (jobId: string, how: "confirm" | "manual") => Promise<boolean>;
  undoApplied: (jobId: string) => Promise<void>;
  /** Gmail sign-in. In Career Agent's browser it also leaves a Google sign-in there for career sites. */
  gmailBusy: "" | "connect" | "sync";
  connectGmail: (inApp: boolean) => Promise<void>;
  fail: (e: unknown) => void;
}

let toastId = 0;
// Settings saves run one at a time and always send the newest local state,
// so fast edits (typing several chips) can never be overwritten by an older save.
let saveQueue: Promise<void> = Promise.resolve();
let savePending = false;

export const useApp = create<AppStore>((set, get) => ({
  phase: "splash",
  bootError: null,
  settings: null,
  hasKey: false,
  hasProfile: false,
  platform: "",
  version: "",
  view: "today",
  jobFocus: null,
  browse: null,
  jobsRev: 0,
  appsRev: 0,
  bumpApps: () => set({ appsRev: get().appsRev + 1, jobsRev: get().jobsRev + 1 }),
  searchOpen: false,
  back: "jobs",
  discoverOpen: false,
  pendingDiscover: 0,
  scan: null,
  toasts: [],
  boot: async () => {
    try {
      const b = await api.bootstrap();
      const phase: Phase = !b.settings.onboardingDone ? "onboarding" : !b.settings.setupComplete ? "setup" : "app";
      set({ settings: b.settings, hasKey: b.hasKey, hasProfile: b.hasProfile, platform: b.platform, version: b.version, phase });
    } catch (e) {
      set({ phase: "error", bootError: errorText(e) });
    }
  },
  setPhase: (phase) => set({ phase }),
  go: (view, jobId = null) => set({ view, jobFocus: jobId }),
  openBrowser: (jobId, auto, url) => set({ browse: { jobId, auto, url }, back: get().view === "browser" ? get().back : get().view, view: "browser" }),
  update: (patch) => {
    const cur = get().settings;
    if (!cur) return Promise.resolve();
    set({ settings: patch(structuredClone(cur)) });
    if (savePending) return saveQueue;
    savePending = true;
    saveQueue = saveQueue.then(async () => {
      savePending = false;
      const latest = get().settings;
      if (!latest) return;
      try {
        await api.saveSettings(latest);
      } catch (e) {
        get().fail(e);
      }
    });
    return saveQueue;
  },
  setScan: (scan) => set({ scan }),
  setFlags: (f) => set(f),
  toast: (text, tone = "info", action) => {
    const id = ++toastId;
    set({ toasts: [...get().toasts, { id, text, tone, action }] });
    setTimeout(() => get().dismissToast(id), tone === "error" ? 6000 : action ? 8000 : 3500);
  },
  dismissToast: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),
  markApplied: async (jobId, how) => {
    try {
      if (how === "confirm") await api.applyConfirmSubmitted(jobId); else await api.setJobState(jobId, "applied");
      get().bumpApps();
      const c = await api.appliedCounts().catch(() => null);
      get().toast(c ? `Applied · ${c.today} today` : "Saved as Applied", "info", { label: "Undo", run: () => void get().undoApplied(jobId) });
      return true;
    } catch (e) { get().fail(e); return false; }
  },
  gmailBusy: "",
  connectGmail: async (inApp) => {
    set({ gmailBusy: "connect" });
    try {
      const email = await api.gmailConnect(inApp);
      // Back from Google's page in the app's browser to Applications.
      if (get().view === "browser" && !get().browse?.jobId) { void api.browserClose().catch(() => {}); set({ browse: null, view: "applications" }); }
      get().toast(`Connected ${email}`);
      set({ gmailBusy: "sync" });
      await api.gmailSync();
      get().bumpApps();
    } catch (e) { get().fail(e); } finally { set({ gmailBusy: "" }); }
  },
  undoApplied: async (jobId) => {
    try { await api.appliedUndo(jobId); get().bumpApps(); get().toast("Undone. It's no longer marked Applied."); } catch (e) { get().fail(e); }
  },
  fail: (e) => get().toast(errorText(e), "error"),
}));
