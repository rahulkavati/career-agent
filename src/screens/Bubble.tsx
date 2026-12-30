import { useEffect, useRef, useState } from "react";
import { api, inTauri, listen, type BrowserTab, type QuickJob, type Settings, type UiSettings } from "../lib/api";
import { applyUi, watchSystemTheme } from "../lib/theme";
import { isMac } from "../lib/native";
import { Mark } from "./Onboarding";
import { Icon } from "../components/ui";

/** Finds a web address in dropped or pasted text ("Senior Engineer – https://…", a bare "jobs.acme.com/123"). */
export function linkIn(text: string): string | null {
  const t = text.trim();
  const m = t.match(/https?:\/\/[^\s<>"']+/i) || t.match(/\b(?:[a-z0-9-]+\.)+[a-z]{2,}\/[^\s<>"']*/i);
  return m ? m[0].replace(/[).,;]+$/, "") : null;
}

type Phase = { kind: "idle" } | { kind: "busy"; text: string } | { kind: "done"; job: QuickJob; apply: boolean } | { kind: "error"; text: string };

/**
 * The floating Career Agent button. Closed, it's a small mark that floats above other windows and takes dropped
 * links. Open, it adds a job from a link (typed, pasted, dropped, or the tab open in your browser) and starts
 * Auto-apply in Career Agent, which then tracks it like any other application.
 */
export default function Bubble() {
  const [open, setOpen] = useState(false);
  const [link, setLink] = useState("");
  const [tabs, setTabs] = useState<BrowserTab[] | null>(null);
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  const [over, setOver] = useState(false);
  const [counts, setCounts] = useState<{ today: number; week: number } | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const moved = useRef(false);

  useEffect(() => {
    document.documentElement.classList.add("bubble-root");
    // The button lives in its own window: it follows theme, accent and the system's light/dark switch live,
    // the same as the main window, instead of keeping the look it opened with.
    let ui: UiSettings | undefined;
    const paint = (u: UiSettings | undefined) => { ui = u; applyUi(u); };
    void api.bootstrap().then((b) => paint(b.settings.ui)).catch(() => {});
    const stopSystem = watchSystemTheme(() => ui);
    const c = listen<Settings>("settings-changed", (s) => { if (s?.ui) paint(s.ui); });
    const d = listen<UiSettings>("ui-changed", (u) => { if (u) paint(u); });
    const refresh = () => void api.appliedCounts().then(setCounts).catch(() => {});
    refresh();
    const a = listen<string>("applications-changed", refresh);
    // ⌘⇧J pressed outside a browser opens the panel.
    const b = listen<string>("bubble-open", () => setOpen(true));
    return () => { stopSystem(); void a.then((u) => u()); void b.then((u) => u()); void c.then((u) => u()); void d.then((u) => u()); };
  }, []);

  // The pages open in your browser. Kept while refreshing so the list doesn't jump.
  const [loading, setLoading] = useState(false);
  const loadTabs = async () => {
    if (!isMac) return;
    setLoading(true);
    try { setTabs(await api.browserTabs()); } catch { setTabs((t) => t ?? []); }
    setLoading(false);
  };

  useEffect(() => {
    void api.bubbleExpand(open).catch(() => {});
    if (!open) { setPhase({ kind: "idle" }); return; }
    setTabs(null);
    void loadTabs();
    setTimeout(() => input.current?.focus(), 60);
    // Coming back to the panel after switching pages in the browser: look again.
    const onFocus = () => void loadTabs();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [open]);

  const go = async (raw: string, apply: boolean) => {
    const url = linkIn(raw);
    if (!url) { setPhase({ kind: "error", text: "That doesn't look like a link to a job." }); return; }
    setPhase({ kind: "busy", text: "Reading the job…" });
    try {
      const job = await api.quickAdd(url);
      if (job.status && apply) {
        // Already applied: show where it stands instead of starting again.
        setPhase({ kind: "done", job, apply: false });
        return;
      }
      await api.quickOpen(job.jobId, apply);
      setPhase({ kind: "done", job, apply });
      setLink("");
      setTimeout(() => setOpen(false), 1600);
    } catch (e) {
      setPhase({ kind: "error", text: String((e as Error)?.message ?? e) });
    }
  };

  // A link dragged from a browser's address bar or a page.
  const onDrop = (e: React.DragEvent) => {
    e.preventDefault();
    setOver(false);
    const text = e.dataTransfer.getData("text/uri-list") || e.dataTransfer.getData("text/plain");
    const url = linkIn(text);
    if (!url) { setOpen(true); setPhase({ kind: "error", text: "Drop a link to a job posting." }); return; }
    setOpen(true);
    void go(url, true);
  };
  const drag = {
    onDragOver: (e: React.DragEvent) => { e.preventDefault(); setOver(true); },
    onDragLeave: () => setOver(false),
    onDrop,
  };

  // Press and drag moves the button; a press without moving opens it.
  const startMove = async (e: React.MouseEvent) => {
    if (e.button !== 0 || !inTauri) return;
    moved.current = false;
    const x = e.screenX, y = e.screenY;
    const onMove = (m: MouseEvent) => {
      if (!moved.current && Math.hypot(m.screenX - x, m.screenY - y) > 4) {
        moved.current = true;
        void import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().startDragging());
      }
    };
    const onUp = () => { window.removeEventListener("mousemove", onMove); window.removeEventListener("mouseup", onUp); };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  if (!open) {
    return (
      <button
        className={`bubble ${over ? "over" : ""}`}
        title="Career Agent: drop a job link here, or click to apply (⌘⇧J)"
        aria-label="Career Agent quick apply"
        onMouseDown={(e) => void startMove(e)}
        onClick={() => { if (!moved.current) setOpen(true); }}
        {...drag}
      >
        <Mark size={28} />
        {!!counts?.today && <span className="bubble-count">{counts.today}</span>}
      </button>
    );
  }

  const frontTab = tabs?.find((t) => t.front) ?? null;
  return (
    <div className={`bubble-panel ${over ? "over" : ""}`} {...drag}>
      <header className="bubble-head" onMouseDown={(e) => { if ((e.target as HTMLElement).closest("button")) return; void import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().startDragging()).catch(() => {}); }}>
        <Mark size={20} />
        <b>Apply to a job</b>
        <span className="grow" />
        {counts && <span className="small sub">{counts.today} today · {counts.week} this week</span>}
        <button className="icon-btn" aria-label="Close" onClick={() => setOpen(false)}><Icon name="x" size={14} /></button>
      </header>

      <form className="bubble-form" onSubmit={(e) => { e.preventDefault(); void go(link, true); }}>
        <input ref={input} className="input" placeholder="Paste or drop a job link" value={link} onChange={(e) => { setLink(e.target.value); if (phase.kind === "error") setPhase({ kind: "idle" }); }} onPaste={(e) => { const t = e.clipboardData.getData("text"); if (linkIn(t)) { e.preventDefault(); setLink(linkIn(t)!); } }} />
        <div className="row" style={{ gap: 6 }}>
          <button type="submit" className="btn btn-primary btn-sm grow" disabled={!link.trim() || phase.kind === "busy"}><Icon name="bolt" size={13} />Apply</button>
          <button type="button" className="btn btn-sm" disabled={!link.trim() || phase.kind === "busy"} onClick={() => void go(link, false)}>Save for later</button>
        </div>
      </form>

      {isMac && (
        <div className="bubble-tabs">
          <div className="row small sub" style={{ marginBottom: 4, alignItems: "center" }}>
            <span className="grow">Open in your browser</span>
            <button className="icon-btn" title="Refresh" aria-label="Refresh the list of browser pages" disabled={loading} onClick={() => void loadTabs()}>
              {loading ? <span className="spinner" /> : <Icon name="refresh" size={13} />}
            </button>
          </div>
          {tabs === null ? <div className="small sub"><span className="spinner" /> Looking…</div>
            : !tabs.length ? <div className="small sub">No browser page found. The first time, macOS asks to let Career Agent read your browser's address. Allow it, then open this again.</div>
            : tabs.slice(0, 3).map((t) => (
              <button key={t.browser + t.url} className={`bubble-tab ${t === frontTab ? "front" : ""}`} disabled={phase.kind === "busy"} onClick={() => void go(t.url, true)} title={t.url}>
                <span className="grow ellipsis"><b className="ellipsis">{t.title || t.url}</b><span className="small sub ellipsis">{t.browser} · {t.url.replace(/^https?:\/\//, "")}</span></span>
                <Icon name="bolt" size={13} />
              </button>
            ))}
        </div>
      )}

      <div className="bubble-status small" aria-live="polite">
        {phase.kind === "busy" && <><span className="spinner" /> {phase.text}</>}
        {phase.kind === "error" && <span className="text-bad">{phase.text}</span>}
        {phase.kind === "done" && (phase.job.status
          ? <>Already {phase.job.status} at <b>{phase.job.company}</b>. <button className="link" onClick={() => void api.quickOpen(phase.job.jobId, false)}>Open it</button></>
          : <>{phase.apply ? "Applying" : "Saved"}: <b>{phase.job.title}</b> · {phase.job.company}{phase.apply ? ". Career Agent is filling it in." : "."}</>)}
        {phase.kind === "idle" && <span className="sub">Career Agent fills the form and stops before Submit. It's tracked in Applications.</span>}
      </div>
      <div className="bubble-foot small sub">
        <span className="grow">Bring it back in Settings → Appearance.</span>
        <button className="link small" onClick={() => void api.bubbleShow(false).catch(() => {})}>Hide this button</button>
      </div>
    </div>
  );
}
