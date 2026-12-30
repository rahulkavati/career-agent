import { useEffect, useState } from "react";
import { api, listen, type ScanStatus } from "../lib/api";
import { useApp, type View } from "../lib/store";
import { ago } from "../lib/format";
import { mod } from "../lib/native";
import { Icon, type IconName } from "../components/ui";
import { Mark } from "./Onboarding";
import { SearchComposer } from "../components/Search";
import { ScanBar } from "../components/ScanBar";
import { DiscoverSheet } from "../components/DiscoverSheet";
import TodayView from "./Today";
import JobsView from "./Jobs";
import ApplicationsView from "./Applications";
import ProfileView from "./Profile";
import PreferencesView from "./Preferences";
import CompaniesView from "./Companies";
import BrowserView from "./Browser";
import AssistantView from "./Assistant";
import SettingsView from "./Settings";

const NAV: { view: View; label: string; icon: IconName; sep?: boolean }[] = [
  { view: "today", label: "Today", icon: "today" },
  { view: "jobs", label: "Jobs", icon: "jobs" },
  { view: "applications", label: "Applications", icon: "apps", sep: true },
  { view: "profile", label: "Profile & resumes", icon: "profile" },
  { view: "preferences", label: "Preferences", icon: "prefs" },
  { view: "companies", label: "Companies", icon: "companies" },
  { view: "assistant", label: "Assistant", icon: "assistant" },
];

export default function Shell() {
  const { view, go, settings, update, scan, discoverOpen, pendingDiscover } = useApp();
  useEffect(() => { void api.discovered().then((d) => useApp.setState({ pendingDiscover: d.length })).catch(() => {}); }, [scan?.running]);
  const [status, setStatus] = useState<ScanStatus | null>(null);
  const appsRev = useApp((s) => s.appsRev);
  const [counts, setCounts] = useState<{ jobs: number; apps: number; companies: number; initials: string; week: number; today: number }>({ jobs: 0, apps: 0, companies: 0, initials: "", week: 0, today: 0 });
  useEffect(() => {
    void Promise.all([api.jobs("new").catch(() => []), api.applications().catch(() => []), api.companies().catch(() => []), api.getProfile().catch(() => null), api.appliedCounts().catch(() => ({ today: 0, week: 0 }))]).then(([j, a, c, p, n]) => {
      const initials = (p?.name ?? "").split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0]).join("").toUpperCase();
      setCounts({ jobs: j.length, apps: a.length, companies: c.filter((x) => x.enabled).length, initials, week: n.week, today: n.today });
    });
  }, [scan?.running, view, appsRev]);
  // Anything that changes an application (Gmail, the apply panel, undo) refreshes every count and button.
  useEffect(() => {
    const a = listen<string>("applications-changed", () => useApp.getState().bumpApps());
    // From the floating button or ⌘⇧J: open the job, and start Auto-apply when asked.
    const q = listen<{ jobId: string; apply: boolean; browse?: boolean }>("quick-open", (p) => {
      const app = useApp.getState();
      // From the floating button "Save for later" stays on Jobs; a request to view opens the posting.
      if (p.apply || p.browse) app.openBrowser(p.jobId, !!p.apply);
      else app.go("jobs", p.jobId);
      app.bumpApps();
    });
    return () => { void a.then((u) => u()); void q.then((u) => u()); };
  }, []);
  const countFor = (v: View) => (v === "jobs" ? counts.jobs : v === "applications" ? counts.apps : v === "companies" ? counts.companies : 0);
  const dotFor = (v: View) => v === "companies" && pendingDiscover > 0;

  useEffect(() => {
    const load = () => void api.scanStatus().then((st) => { setStatus(st); if (st.current?.running && !useApp.getState().scan?.running) useApp.getState().setScan(st.current); }).catch(() => {});
    load();
    const t = setInterval(load, 30_000);
    return () => clearInterval(t);
  }, [scan?.running, settings?.agent.frequency, settings?.agent.paused]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const m = e.metaKey || e.ctrlKey;
      if (!m) return;
      const n = parseInt(e.key, 10);
      if (n >= 1 && n <= NAV.length) { e.preventDefault(); go(NAV[n - 1].view); }
      if (e.key === ",") { e.preventDefault(); go("settings"); }
      if (e.key === "\\") { e.preventDefault(); void useApp.getState().update((s) => ({ ...s, ui: { ...s.ui, sidebarCollapsed: !s.ui.sidebarCollapsed } })); }
      if (e.key.toLowerCase() === "k") { e.preventDefault(); go("jobs"); setTimeout(() => document.getElementById("job-search")?.focus(), 30); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [go]);

  const running = !!scan?.running;
  const collapsed = !!settings?.ui.sidebarCollapsed;
  const toggleSide = () => void update((s) => ({ ...s, ui: { ...s.ui, sidebarCollapsed: !s.ui.sidebarCollapsed } }));
  // While a search runs, the button shows its progress on the Jobs page; otherwise it opens the search options.
  const openSearch = () => (running ? go("jobs") : useApp.setState({ searchOpen: true }));
  const searchOpen = useApp((s) => s.searchOpen);

  return (
    <div className="shell">
      <header className="topbar" data-tauri-drag-region>
        <button className="btn btn-sm btn-icon btn-quiet side-toggle" aria-label={collapsed ? "Expand sidebar" : "Collapse sidebar"} aria-expanded={!collapsed} title={`${collapsed ? "Expand" : "Collapse"} sidebar (${mod}\\)`} onClick={toggleSide}><Icon name="sidebar" size={17} /></button>
        <div className="brand" data-tauri-drag-region><Mark size={22} /> Career Agent</div>
        <span className="grow" data-tauri-drag-region />
        <button className="goal-pill" title="Applications you sent: today and in the last 7 days. Open your dashboard." onClick={() => go("today")}><Icon name="flame" size={13} /><b>{counts.today}</b> today<span className="goal-sep" />{counts.week} this week</button>
        <button className="avatar" style={{ border: 0, cursor: "pointer" }} aria-label="Profile" onClick={() => go("profile")}>{counts.initials || <Icon name="profile" size={14} />}</button>
      </header>
      {view !== "jobs" && <ScanBar />}
      {searchOpen && <SearchComposer onClose={() => useApp.setState({ searchOpen: false })} />}
      {discoverOpen && <DiscoverSheet onClose={(changed) => { useApp.setState({ discoverOpen: false }); if (changed) void api.discovered().then((d) => useApp.setState({ pendingDiscover: d.length })); }} />}
      <div className="body">
        <nav className={`side ${collapsed ? "collapsed" : ""}`} aria-label="Main">
          {NAV.map((n, i) => (
            <div key={n.view}>
              <button className="nav" aria-label={collapsed ? n.label : undefined} aria-current={view === n.view || (view === "browser" && n.view === "jobs") ? "page" : undefined} onClick={() => go(n.view)} title={collapsed ? `${n.label} (${mod}${i + 1})` : `${mod}${i + 1}`}>
                <Icon name={n.icon} /> <span className="nav-label">{n.label}</span>
                {dotFor(n.view) && <span className="new-dot" title={`${pendingDiscover} new companies to review`} />}
                {countFor(n.view) > 0 && <span className="count">{countFor(n.view) > 999 ? "999+" : countFor(n.view)}</span>}
              </button>
              {n.sep && <div className="nav-sep" />}
            </div>
          ))}
          <div className="grow" />
          {collapsed ? (
            <div className="stack" style={{ alignItems: "center", gap: 6, margin: "8px 0" }}>
              <button className="nav" aria-label={running ? "Searching now" : "Search jobs"} title={running ? scan?.message ?? "Searching now" : "Search jobs"} onClick={openSearch} style={{ position: "relative" }}>
                {running ? <span className="spinner" /> : <Icon name="search" />}
              </button>
            </div>
          ) : (
          <div className="agent-card search-card">
            <div className="row small" style={{ gap: 8, fontWeight: 600 }}>
              <span className={`dot ${running ? "running" : ""}`} />
              {running ? "Searching now" : "Job search"}
            </div>
            <div className="small sub" style={{ lineHeight: 1.45 }}>
              {running ? scan?.message : scan?.finishedAt ? `Last search ${ago(scan.finishedAt)}: ${scan.matched} matches.` : status?.lastFinished ? `Last search ${ago(status.lastFinished)}. Runs only when you ask.` : "Runs only when you ask."}
            </div>
            <button className="btn btn-sm btn-primary" onClick={openSearch}>{running ? <><span className="spinner" />View progress</> : <><Icon name="search" size={13} />Search jobs</>}</button>
          </div>
          )}
          <button className="nav" aria-label={collapsed ? "Settings" : undefined} aria-current={view === "settings" ? "page" : undefined} onClick={() => go("settings")} title={collapsed ? `Settings (${mod},)` : `${mod},`}>
            <Icon name="gear" /> <span className="nav-label">Settings</span>
          </button>
          {!collapsed && <div className="row small sub" style={{ gap: 6, padding: "10px 10px 0" }}><Icon name="lock" size={12} />Data stays on this device</div>}
        </nav>
        <main className={view === "jobs" || view === "browser" ? "main" : "main pane"} style={view === "jobs" || view === "browser" ? { overflow: "hidden" } : undefined} key={view}>
          {view === "today" && <TodayView />}
          {view === "jobs" && <JobsView />}
          {view === "browser" && <BrowserView />}
          {view === "applications" && <ApplicationsView />}
          {view === "profile" && <ProfileView />}
          {view === "preferences" && <PreferencesView />}
          {view === "companies" && <CompaniesView />}
          {view === "assistant" && <AssistantView />}
          {view === "settings" && <SettingsView />}
        </main>
      </div>
    </div>
  );
}
