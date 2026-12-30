import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, type Job } from "../lib/api";
import { useApp } from "../lib/store";
import { ApplyButton } from "../components/ApplyButton";
import { ago, list, pay, score, sourceName } from "../lib/format";
import { openUrl } from "../lib/native";
import { SearchProgress, SearchSummary } from "../components/Search";
import { Collapsible, Empty, Icon, Logo, MatchRing, SkeletonRows, Tag } from "../components/ui";
import { visaOf, type Visa } from "../lib/visa";

const TABS = [["new", "Matches"], ["saved", "Saved"], ["applied", "Applied"], ["hidden", "Hidden"]] as const;
const LEVELS = ["Entry", "Mid", "Senior", "Staff+"] as const;
type Level = (typeof LEVELS)[number];
type Posted = "24h" | "7d" | "30d" | "any";
type Sort = "best" | "match" | "newest" | "pay";
const SORTS: [Sort, string, string][] = [
  ["best", "For you", "Strong matches first, with newer postings moved up: a great match from last week still beats a weak one from today"],
  ["match", "Best match", "Highest match score first, whatever its age"],
  ["newest", "Newest", "Most recently posted first"],
  ["pay", "Pay", "Highest listed pay first"],
];
interface Filters { work: string[]; minPay: number; levels: Level[]; posted: Posted; companies: string[]; sources: string[]; minMatch: number; visa: string[] }
const EMPTY: Filters = { work: [], minPay: 0, levels: [], posted: "any", companies: [], sources: [], minMatch: 0, visa: [] };
const VISA_OPTS: [string, string, (v: Visa) => boolean][] = [
  ["sponsors", "Sponsors visa", (v) => v.sponsors], ["h1b", "Mentions H-1B", (v) => v.h1b && !v.noSponsor], ["stem", "Mentions STEM OPT", (v) => v.stemOpt], ["opt", "Mentions OPT or CPT", (v) => v.opt || v.stemOpt], ["everify", "E-Verify employer", (v) => v.eVerify],
];
const visaFor = (j: Job) => visaOf(j.id, `${j.title}\n${j.description}`);
function visaPass(j: Job, sel: string[]) {
  if (!sel.length) return true;
  const v = visaFor(j);
  if (sel.includes("hideNo") && (v.noSponsor || v.citizensOnly)) return false;
  const pos = VISA_OPTS.filter(([k]) => sel.includes(k));
  return !pos.length || pos.some(([, , t]) => t(v));
}

export function levelOf(title: string): Level {
  const t = title.toLowerCase();
  if (/\b(staff|principal|distinguished|architect|director|head of)\b/.test(t)) return "Staff+";
  if (/\b(senior|sr\.?|lead|iii|iv)\b/.test(t)) return "Senior";
  if (/\b(intern|internship|junior|jr\.?|entry|new grad|graduate|associate|apprentice)\b|\bi\b$/.test(t)) return "Entry";
  return "Mid";
}
const ageMs = (j: Job) => Date.now() - new Date(j.postedAt ?? j.firstSeen).getTime();
const within = (j: Job, p: Posted) => p === "any" || ageMs(j) <= (p === "24h" ? 864e5 : p === "7d" ? 7 * 864e5 : 30 * 864e5);
const isRemote = (j: Job) => j.remote || /remote/i.test(j.location);
const payTop = (j: Job) => j.salaryMax ?? j.salaryMin ?? 0;
/** Match score with freshness: a posting keeps all of its score on day 0, about 85% after 3 days, about 70% after two weeks,
 *  never less than 60%. Fit leads; age breaks near-ties and pushes stale postings down. */
export const forYou = (score: number, ageDays: number) => score * (0.6 + 0.4 * Math.exp(-Math.max(0, ageDays) / 10));

/** One honest line on why a job fits: the AI's reason if there is one, else the skills it shares with the profile. */
function whyFits(j: Job, skills: string[]): string {
  const ai = list(j.aiReasons)[0];
  if (ai) return ai;
  const text = `${j.title} ${j.description}`.toLowerCase();
  const hits = skills.filter((s) => s.length > 1 && new RegExp(`(^|[^a-z0-9+#])${s.toLowerCase().replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}([^a-z0-9+#]|$)`).test(text)).slice(0, 4);
  if (hits.length >= 2) return `Mentions ${hits.slice(0, -1).join(", ")} and ${hits[hits.length - 1]} from your profile`;
  if (hits.length === 1) return `Title fits your target roles and it mentions ${hits[0]}`;
  return "Title fits your target roles";
}

export default function JobsView() {
  const { jobFocus, fail, toast, scan, settings, update, openBrowser } = useApp();
  const [tab, setTab] = useState<string>("new");
  const [q, setQ] = useState("");
  const [jobs, setJobs] = useState<Job[] | null>(null);
  // Filters and sort are remembered on this computer between visits.
  const [f, setF] = useState<Filters>(() => { try { return { ...EMPTY, ...JSON.parse(localStorage.getItem("jobs.filters") ?? "{}") }; } catch { return EMPTY; } });
  const [sort, setSort] = useState<Sort>(() => { try { const v = localStorage.getItem("jobs.sort.v2") as Sort; return SORTS.some(([k]) => k === v) ? v : "best"; } catch { return "best"; } });
  useEffect(() => { try { localStorage.setItem("jobs.filters", JSON.stringify(f)); localStorage.setItem("jobs.sort.v2", sort); } catch { /* storage unavailable */ } }, [f, sort]);
  const [sel, setSel] = useState<string | null>(jobFocus);
  // The live search view shows from the moment a search starts until the user opens the results.
  const [liveSearch, setLiveSearch] = useState(!!scan?.running);
  useEffect(() => { if (scan?.running) { setLiveSearch(true); setTab("new"); } }, [scan?.running]);
  const lastSearch = scan?.finishedAt ?? null;
  const [skills, setSkills] = useState<string[]>([]);
  const [shown, setShown] = useState(60);
  // The filter panel stays closed until the Filters button opens it, and remembers that choice.
  const [rail, setRailRaw] = useState(() => { try { return localStorage.getItem("jobs.rail") === "1"; } catch { return false; } });
  const setRail = (v: boolean) => { setRailRaw(v); try { localStorage.setItem("jobs.rail", v ? "1" : "0"); } catch { /* storage unavailable */ } };
  const [coQ, setCoQ] = useState("");
  const [coAll, setCoAll] = useState(false);
  // Layout follows the width Jobs actually gets (sidebar and window size included). Where results would get too narrow,
  // filters and job details open as drawers over the results instead of squeezing them.
  const root = useRef<HTMLDivElement>(null);
  const [cw, setCw] = useState(1200);
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setCw(Math.round(e.contentRect.width)));
    ro.observe(el);
    setCw(el.clientWidth);
    return () => ro.disconnect();
  }, []);
  const [railSheet, setRailSheet] = useState(false);
  const opener = useRef<HTMLElement | null>(null);
  const drawerRef = useRef<HTMLElement>(null);
  // On smaller windows the details panel takes the filter panel's room; the Filters button brings it back.
  const detailOverlay = cw < 980;
  const railOverlay = cw < 980 || (!!sel && cw < 1260);
  const showRail = railOverlay ? railSheet : rail;
  const view = settings?.ui.jobsView ?? "card";
  useEffect(() => { void api.getProfile().then((p) => setSkills(p?.skills ?? [])); }, []);

  const reqId = useState({ n: 0 })[0];
  const load = useCallback(async () => {
    const id = ++reqId.n;
    try { const r = await api.jobs(tab, q); if (id === reqId.n) setJobs(r); } catch (e) { if (id === reqId.n) fail(e); }
  }, [tab, q, fail, reqId]);
  const jobsRev = useApp((s) => s.jobsRev);
  useEffect(() => { const t = setTimeout(() => void load(), q ? 180 : 0); return () => clearTimeout(t); }, [load, q, scan?.running, jobsRev]);
  useEffect(() => setShown(60), [f, sort, tab, q]);

  // Filtering and counts happen here, on what the agent already found, so every click is instant.
  const pass = useCallback((j: Job, except?: keyof Filters) =>
    (except === "work" || f.work.length === 0 || (f.work.includes("remote") && isRemote(j)) || (f.work.includes("onsite") && !isRemote(j))) &&
    (except === "minPay" || !f.minPay || payTop(j) === 0 || payTop(j) >= f.minPay) &&
    (except === "levels" || f.levels.length === 0 || f.levels.includes(levelOf(j.title))) &&
    (except === "posted" || within(j, f.posted)) &&
    (except === "companies" || f.companies.length === 0 || f.companies.includes(j.company)) &&
    (except === "sources" || f.sources.length === 0 || f.sources.includes(j.source)) &&
    (except === "minMatch" || score(j) >= f.minMatch) &&
    (except === "visa" || visaPass(j, f.visa ?? [])), [f]);
  const filtered = useMemo(() => {
    const r = (jobs ?? []).filter((j) => pass(j));
    const rec = (j: Job) => forYou(score(j), ageMs(j) / 864e5);
    r.sort(sort === "newest" ? (a, b) => ageMs(a) - ageMs(b) || score(b) - score(a)
      : sort === "pay" ? (a, b) => payTop(b) - payTop(a) || score(b) - score(a)
      : sort === "best" ? (a, b) => rec(b) - rec(a) || ageMs(a) - ageMs(b)
      : (a, b) => score(b) - score(a) || ageMs(a) - ageMs(b));
    return r;
  }, [jobs, pass, sort]);
  const count = (key: keyof Filters, test: (j: Job) => boolean) => (jobs ?? []).filter((j) => pass(j, key) && test(j)).length;
  const companies = useMemo(() => [...new Set((jobs ?? []).map((j) => j.company))].sort(), [jobs]);
  const current = useMemo(() => jobs?.find((j) => j.id === sel) ?? null, [jobs, sel]);
  // Another job's details start at the top; closing them gives focus back to the job that opened them, and the
  // results keep their scroll position (they are never unmounted).
  useLayoutEffect(() => { if (drawerRef.current) drawerRef.current.scrollTop = 0; }, [current?.id]);
  const prevSel = useRef<string | null>(null);
  useEffect(() => {
    if (sel && !prevSel.current) opener.current = document.activeElement as HTMLElement | null;
    if (!sel && prevSel.current) {
      const back = opener.current?.isConnected ? opener.current : document.getElementById(`job-${prevSel.current}`);
      back?.focus({ preventScroll: true });
    }
    prevSel.current = sel;
  }, [sel]);
  const active = (f.visa?.length ?? 0) + f.work.length + (f.minPay ? 1 : 0) + f.levels.length + (f.posted !== "any" ? 1 : 0) + f.companies.length + f.sources.length + (f.minMatch ? 1 : 0);

  const setState = useCallback(async (j: Job, state: string, msg: string) => {
    // "I applied" goes through the same path as the apply panel: counted, tracked, and undoable from the toast.
    if (state === "applied") { await useApp.getState().markApplied(j.id, "manual"); return; }
    try {
      await api.setJobState(j.id, state);
      toast(msg);
      setJobs((js) => js?.filter((x) => x.id !== j.id) ?? null);
      if (sel === j.id) setSel(null);
    } catch (e) { fail(e); }
  }, [toast, fail, sel]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement;
      if (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT" || e.metaKey || e.ctrlKey) return;
      if (e.key === "Escape") { if (railSheet) setRailSheet(false); else setSel(null); return; }
      if (!filtered.length) return;
      const i = filtered.findIndex((j) => j.id === sel);
      const move = (n: Job) => { setSel(n.id); document.getElementById(`job-${n.id}`)?.scrollIntoView({ block: "nearest" }); };
      if (e.key === "j" || e.key === "ArrowDown") { e.preventDefault(); move(filtered[Math.min(i + 1, filtered.length - 1)]); }
      if (e.key === "k" || e.key === "ArrowUp") { e.preventDefault(); move(filtered[Math.max(i - 1, 0)]); }
      if (current && e.key === "s" && tab !== "saved") void setState(current, "saved", "Saved");
      if (current && e.key === "h" && tab !== "hidden") void setState(current, "hidden", "Hidden");
      if (current && e.key === "Enter") openBrowser(current.id, false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [filtered, sel, current, tab, setState, openBrowser, railSheet]);

  const toggle = <K extends "work" | "levels" | "companies" | "sources" | "visa">(k: K, v: Filters[K][number]) =>
    setF((x) => ({ ...x, [k]: (x[k] as string[]).includes(v as string) ? (x[k] as string[]).filter((y) => y !== v) : [...(x[k] as string[]), v] }));
  const preset = (name: string) => setF(name === "best" ? { ...EMPTY, minMatch: 80 } : name === "remote" ? { ...EMPTY, work: ["remote"] } : name === "pay" ? { ...EMPTY, minPay: 180000 } : { ...EMPTY, posted: "24h" });
  const setView = (v: "card" | "list") => void update((s) => ({ ...s, ui: { ...s.ui, jobsView: v } }));

  const sections = useMemo(() => {
    if ((sort !== "match" && sort !== "best") || q || tab !== "new" || filtered.length < 8) return [{ title: q ? `Results for “${q}”` : "All matches", sub: `${filtered.length} ${filtered.length === 1 ? "job" : "jobs"}`, jobs: filtered.slice(0, shown) }];
    const top = filtered.filter((j) => score(j) >= 85 && ageMs(j) <= 7 * 864e5).slice(0, 6);
    const rest = filtered.filter((j) => !top.includes(j));
    return [
      ...(top.length ? [{ title: "Top picks for you", sub: "Highest match, found this week", jobs: top }] : []),
      { title: top.length ? "More good matches" : "Best matches", sub: `${rest.length} jobs, ${sort === "best" ? "best fit and newest first" : "best first"}`, jobs: rest.slice(0, shown) },
    ];
  }, [filtered, sort, q, tab, shown]);

  return (
    <div className="row jobs-root" ref={root} style={{ height: "100%", alignItems: "stretch", gap: 0, position: "relative" }}>
      {showRail && railOverlay && <div className="drawer-scrim" onMouseDown={() => setRailSheet(false)} />}
      {showRail && <aside className={`rail pane ${railOverlay ? "overlay" : ""}`} aria-label="Filters">
        <div className="row" style={{ gap: 8 }}><span style={{ fontWeight: 650 }} className="grow">Filters</span>{active > 0 && <button className="link small" onClick={() => setF(EMPTY)}>Reset ({active})</button>}<button className="btn btn-sm btn-icon btn-quiet" aria-label="Hide filters" title="Hide filters" onClick={() => (railOverlay ? setRailSheet(false) : setRail(false))}><Icon name="x" size={14} /></button></div>
        <div>
          <h3>Quick views</h3>
          {[["best", "Best matches", (j: Job) => score(j) >= 80], ["remote", "Remote only", isRemote], ["pay", "$180k and up", (j: Job) => payTop(j) >= 180000], ["today", "Posted today", (j: Job) => within(j, "24h")]].map(([k, l, t]) => (
            <button key={k as string} className="ropt" onClick={() => preset(k as string)}><Icon name={k === "best" ? "star" : k === "remote" ? "globe" : k === "pay" ? "dollar" : "clock"} size={14} />{l as string}<span className="n">{(jobs ?? []).filter(t as (j: Job) => boolean).length}</span></button>
          ))}
        </div>
        <div>
          <h3>Work type</h3>
          {[["remote", "Remote"], ["onsite", "On-site or hybrid"]].map(([k, l]) => (
            <button key={k} className="ropt" aria-pressed={f.work.includes(k)} onClick={() => toggle("work", k)}><span className={`box ${f.work.includes(k) ? "on" : ""}`}>{f.work.includes(k) && <Icon name="check" size={11} stroke={3} />}</span>{l}<span className="n">{count("work", (j) => (k === "remote" ? isRemote(j) : !isRemote(j)))}</span></button>
          ))}
        </div>
        <div>
          <h3>Minimum pay</h3>
          <input type="range" min={0} max={300000} step={10000} value={f.minPay} aria-label="Minimum pay" onChange={(e) => setF({ ...f, minPay: Number(e.target.value) })} />
          <div className="row small sub num" style={{ justifyContent: "space-between" }}><span>{f.minPay ? `$${f.minPay / 1000}k+` : "Any"}</span><span>Jobs without pay stay</span></div>
        </div>
        <div>
          <h3>Level</h3>
          {LEVELS.map((l) => (
            <button key={l} className="ropt" aria-pressed={f.levels.includes(l)} onClick={() => toggle("levels", l)}><span className={`box ${f.levels.includes(l) ? "on" : ""}`}>{f.levels.includes(l) && <Icon name="check" size={11} stroke={3} />}</span>{l}<span className="n">{count("levels", (j) => levelOf(j.title) === l)}</span></button>
          ))}
        </div>
        <div>
          <h3>Posted</h3>
          {([["24h", "Last 24 hours"], ["7d", "Last 7 days"], ["30d", "Last 30 days"], ["any", "Any time"]] as const).map(([k, l]) => (
            <button key={k} className="ropt" aria-pressed={f.posted === k} onClick={() => setF({ ...f, posted: k })}><span className={`radio ${f.posted === k ? "on" : ""}`} />{l}<span className="n">{count("posted", (j) => within(j, k))}</span></button>
          ))}
        </div>
        <div>
          <h3>Match score</h3>
          {[[0, "Any"], [70, "70 and up"], [80, "80 and up"], [90, "90 and up"]].map(([v, l]) => (
            <button key={v} className="ropt" aria-pressed={f.minMatch === v} onClick={() => setF({ ...f, minMatch: v as number })}><span className={`radio ${f.minMatch === v ? "on" : ""}`} />{l}<span className="n">{count("minMatch", (j) => score(j) >= (v as number))}</span></button>
          ))}
        </div>
        <div>
          <h3>Visa and work authorization</h3>
          {VISA_OPTS.map(([k, l, t]) => (
            <button key={k} className="ropt" aria-pressed={f.visa?.includes(k)} onClick={() => toggle("visa", k)}><span className={`box ${f.visa?.includes(k) ? "on" : ""}`}>{f.visa?.includes(k) && <Icon name="check" size={11} stroke={3} />}</span>{l}<span className="n">{count("visa", (j) => t(visaFor(j)))}</span></button>
          ))}
          <button className="ropt" aria-pressed={f.visa?.includes("hideNo")} onClick={() => toggle("visa", "hideNo")}><span className={`box ${f.visa?.includes("hideNo") ? "on" : ""}`}>{f.visa?.includes("hideNo") && <Icon name="check" size={11} stroke={3} />}</span>Hide "no sponsorship"<span className="n">{count("visa", (j) => { const v = visaFor(j); return v.noSponsor || v.citizensOnly; })}</span></button>
        </div>
        <Collapsible id="jobs.f.company" className="rail-fold" defaultOpen={false} title={<h3>Company</h3>} summary={f.companies.length ? `${f.companies.length} chosen` : `${companies.length}`}>
          {companies.length > 8 && <div className="row" style={{ position: "relative", marginBottom: 6 }}>
            <span style={{ position: "absolute", left: 9, color: "var(--muted)", display: "flex" }}><Icon name="search" size={13} /></span>
            <input className="input" style={{ height: 30, paddingLeft: 28, fontSize: 13 }} placeholder={`Search ${companies.length} companies`} aria-label="Search companies" value={coQ} onChange={(e) => setCoQ(e.target.value)} />
          </div>}
          {(() => {
            const n = (c: string) => count("companies", (j) => j.company === c);
            const ql = coQ.trim().toLowerCase();
            const list = companies.filter((c) => !ql || c.toLowerCase().includes(ql))
              .sort((a, b) => Number(f.companies.includes(b)) - Number(f.companies.includes(a)) || n(b) - n(a) || a.localeCompare(b));
            const vis = coAll || ql ? list : list.slice(0, Math.max(8, f.companies.length));
            return <>
              {vis.map((c) => (
                <button key={c} className="ropt" aria-pressed={f.companies.includes(c)} onClick={() => toggle("companies", c)}><span className={`box ${f.companies.includes(c) ? "on" : ""}`}>{f.companies.includes(c) && <Icon name="check" size={11} stroke={3} />}</span><span className="ellipsis" style={{ minWidth: 0 }}>{c}</span><span className="n">{n(c)}</span></button>
              ))}
              {list.length === 0 && <p className="small sub" style={{ padding: "4px 8px" }}>No company matches “{coQ}”</p>}
              {!ql && list.length > vis.length && <button className="link small" style={{ padding: "4px 8px" }} onClick={() => setCoAll(true)}>Show all {list.length}</button>}
              {!ql && coAll && list.length > 8 && <button className="link small" style={{ padding: "4px 8px" }} onClick={() => setCoAll(false)}>Show fewer</button>}
            </>;
          })()}
        </Collapsible>
        <Collapsible id="jobs.f.source" className="rail-fold" defaultOpen={false} title={<h3>Source</h3>} summary={f.sources.length ? `${f.sources.length} chosen` : "Any"}>
          {Object.entries(sourceName).map(([k, l]) => (
            <button key={k} className="ropt" aria-pressed={f.sources.includes(k)} onClick={() => toggle("sources", k)}><span className={`box ${f.sources.includes(k) ? "on" : ""}`}>{f.sources.includes(k) && <Icon name="check" size={11} stroke={3} />}</span>{l}<span className="n">{count("sources", (j) => j.source === k)}</span></button>
          ))}
        </Collapsible>
      </aside>}

      <div className="stack grow" style={{ minWidth: 0 }}>
        <div className="stack" style={{ padding: "18px 24px 12px", gap: 12 }}>
          <div className="row wrap" style={{ gap: 12 }}>
            <div className="grow">
              <h1 className="h1" style={{ fontSize: 22 }}>Jobs</h1>
              <p className="small sub">{jobs ? (tab === "new" && !q ? `Your ${jobs.length} best matches, no duplicates${filtered.length !== jobs.length ? ` · ${filtered.length} shown` : ""}` : `${filtered.length} of ${jobs.length} ${tab === "new" ? "matches" : tab}`) : "Loading"}{lastSearch && !scan?.running ? ` · searched ${ago(lastSearch)}` : ""}</p>
            </div>
            <button className="btn btn-primary" disabled={!!scan?.running} onClick={() => useApp.setState({ searchOpen: true })}>{scan?.running ? <span className="spinner" /> : <Icon name="search" size={14} />}{scan?.running ? "Searching…" : "Search"}</button>
            <div className="seg" role="tablist" aria-label="Job lists">
              {TABS.map(([k, l]) => <button key={k} role="tab" aria-checked={tab === k} aria-selected={tab === k} onClick={() => { setTab(k); setJobs(null); setSel(null); useApp.setState({ jobFocus: null }); }}>{l}</button>)}
            </div>
            <div className="seg" role="radiogroup" aria-label="View">
              <button role="radio" aria-checked={view === "card"} aria-label="Cards" title="Cards" onClick={() => setView("card")} style={{ padding: "0 10px" }}><Icon name="grid" size={15} /></button>
              <button role="radio" aria-checked={view === "list"} aria-label="List" title="List" onClick={() => setView("list")} style={{ padding: "0 10px" }}><Icon name="list" size={15} /></button>
            </div>
          </div>
          {tab === "new" && <SearchSummary onEdit={() => useApp.setState({ searchOpen: true })} />}
          <div className="row wrap" style={{ gap: 8 }}>
            <button className="fbtn" aria-pressed={showRail} aria-expanded={showRail} title={showRail ? "Hide filters" : "Show filters"} onClick={() => { if (railOverlay) setRailSheet(!railSheet); else setRail(!rail); }}><Icon name="filter" size={14} />Filters{active > 0 && <span className="n">{active}</span>}</button>
            <div className="row" style={{ position: "relative", width: 300, maxWidth: "100%" }}>
              <span style={{ position: "absolute", left: 10, color: "var(--muted)", display: "flex" }}><Icon name="search" size={14} /></span>
              <input id="job-search" className="input" style={{ paddingLeft: 30, height: 34 }} placeholder="Search title, company or skill" value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => e.key === "Escape" && (setQ(""), (e.target as HTMLInputElement).blur())} />
            </div>
            {f.work.map((w) => <button key={w} className="fchip" aria-pressed onClick={() => toggle("work", w)}><Icon name="pin" size={12} />{w === "remote" ? "Remote" : "On-site"}<Icon name="x" size={11} /></button>)}
            {f.minPay > 0 && <button className="fchip" aria-pressed onClick={() => setF({ ...f, minPay: 0 })}><Icon name="dollar" size={12} />${f.minPay / 1000}k+<Icon name="x" size={11} /></button>}
            {f.levels.map((l) => <button key={l} className="fchip" aria-pressed onClick={() => toggle("levels", l)}>{l}<Icon name="x" size={11} /></button>)}
            {f.posted !== "any" && <button className="fchip" aria-pressed onClick={() => setF({ ...f, posted: "any" })}><Icon name="clock" size={12} />{f.posted === "24h" ? "Last 24 hours" : f.posted === "7d" ? "Last 7 days" : "Last 30 days"}<Icon name="x" size={11} /></button>}
            {f.minMatch > 0 && <button className="fchip" aria-pressed onClick={() => setF({ ...f, minMatch: 0 })}><Icon name="star" size={12} />{f.minMatch}+ match<Icon name="x" size={11} /></button>}
            {f.sources.map((s) => <button key={s} className="fchip" aria-pressed onClick={() => toggle("sources", s)}>{sourceName[s]}<Icon name="x" size={11} /></button>)}
            {(f.visa ?? []).map((k) => <button key={k} className="fchip" aria-pressed onClick={() => toggle("visa", k)}><Icon name="globe" size={12} />{k === "hideNo" ? "Hiding no sponsorship" : VISA_OPTS.find((o) => o[0] === k)?.[1]}<Icon name="x" size={11} /></button>)}
            {f.companies.map((c) => <button key={c} className="fchip" aria-pressed onClick={() => toggle("companies", c)}><Icon name="companies" size={12} />{c}<Icon name="x" size={11} /></button>)}
            <div className="seg seg-sm sort-seg" role="radiogroup" aria-label="Sort">
              {SORTS.map(([k, label, tip]) => <button key={k} role="radio" aria-checked={sort === k} title={tip} onClick={() => setSort(k)}>{label}</button>)}
            </div>
          </div>
        </div>
        <div className="pane grow" style={{ padding: "4px 24px 32px" }}>
          {tab === "new" && scan && liveSearch ? <SearchProgress scan={scan} onDone={() => { setLiveSearch(false); void load(); }} />
          : !jobs ? <SkeletonRows n={8} /> : filtered.length === 0 ? (
            tab === "new" && jobs.length === 0 && !q ? (
              <div className="search-hero">
                <div className="sl-orb"><Icon name="search" size={22} /></div>
                <h2>Find jobs that fit you</h2>
                <p className="sub">Choose roles, places, how recent, visa needs and more. Career Agent checks company career pages, keeps only jobs that fit your profile, and removes duplicates.</p>
                <button className="btn btn-primary btn-lg" onClick={() => useApp.setState({ searchOpen: true })}><Icon name="search" size={15} />Start a search</button>
              </div>
            ) : (
            <Empty title={jobs.length === 0 ? (tab === "new" ? "No matches for this search" : `Nothing ${tab} yet`) : "No jobs match these filters"} action={active ? <button className="btn btn-sm" onClick={() => setF(EMPTY)}>Clear filters</button> : tab === "new" ? <button className="btn btn-sm" onClick={() => useApp.setState({ searchOpen: true })}>Change search</button> : undefined}>
              {jobs.length === 0 && tab === "new" ? "Try a longer time range, more levels or more cities." : undefined}
            </Empty>
            )
          ) : (
            <div className="stack" style={{ gap: 24 }}>
              {sections.map((s) => (
                <section key={s.title}>
                  <div className="section-title"><h2>{s.title}</h2><span className="small sub">{s.sub}</span></div>
                  {view === "card" ? (
                    <div className="jgrid">{s.jobs.map((j) => <JobCard key={j.id} j={j} why={whyFits(j, skills)} selected={j.id === sel} tab={tab} onOpen={() => setSel(j.id)} onState={setState} />)}</div>
                  ) : (
                    <div className="jlist">{s.jobs.map((j) => <JobRow key={j.id} j={j} selected={j.id === sel} tab={tab} onOpen={() => setSel(j.id)} onState={setState} />)}</div>
                  )}
                </section>
              ))}
              {filtered.length > shown && <div><button className="btn" onClick={() => setShown(shown + 60)}>Show more ({filtered.length - shown} left)</button></div>}
            </div>
          )}
        </div>
      </div>
      {current && detailOverlay && <div className="drawer-scrim" onMouseDown={() => setSel(null)} />}
      {current && <aside ref={drawerRef} className={`drawer pane ${detailOverlay ? "overlay" : ""}`} aria-label="Job details"><JobDetail key={current.id} job={current} tab={tab} why={whyFits(current, skills)} onClose={() => setSel(null)} onState={setState} onUpdated={(j) => setJobs((js) => js?.map((x) => (x.id === j.id ? j : x)) ?? null)} /></aside>}
    </div>
  );
}

export function VisaTags({ j }: { j: Job }) {
  const v = visaFor(j);
  return (
    <>
      {v.sponsors && <Tag tone="green">Sponsors visa</Tag>}
      {v.stemOpt ? <Tag tone="blue">STEM OPT</Tag> : v.opt ? <Tag tone="blue">OPT</Tag> : null}
      {v.eVerify && <Tag tone="blue">E-Verify</Tag>}
      {v.noSponsor && <Tag tone="red">No sponsorship</Tag>}
      {v.citizensOnly && <Tag tone="red">Citizens only</Tag>}
    </>
  );
}

function SaveBtn({ j, tab, onState }: { j: Job; tab: string; onState: (j: Job, s: string, m: string) => void }) {
  const saved = tab === "saved";
  return (
    <button className="btn btn-sm btn-icon" aria-label={saved ? "Remove from saved" : "Save"} title={saved ? "Saved" : "Save (S)"} onClick={(e) => { e.stopPropagation(); onState(j, saved ? "new" : "saved", saved ? "Removed from saved" : "Saved"); }} style={{ color: saved ? "var(--brand)" : "var(--muted)" }}>
      <Icon name="bookmark" size={14} fill={saved ? "currentColor" : "none"} />
    </button>
  );
}

function JobCard({ j, why, selected, tab, onOpen, onState }: { j: Job; why: string; selected: boolean; tab: string; onOpen: () => void; onState: (j: Job, s: string, m: string) => void }) {
  const isNew = ageMs(j) < 2 * 864e5 && tab === "new";
  return (
    <article id={`job-${j.id}`} className="jcard" aria-selected={selected} onClick={onOpen} tabIndex={0} onKeyDown={(e) => { if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); e.stopPropagation(); onOpen(); } }} style={{ cursor: "pointer" }}>
      <div className="row" style={{ alignItems: "flex-start", gap: 12 }}>
        <Logo name={j.company} size={42} />
        <div className="grow">
          <div className="small sub"><b style={{ color: "var(--text-2)", fontWeight: 600 }}>{j.company}</b> · {ago(j.postedAt ?? j.firstSeen)}</div>
          <h3>{j.title}</h3>
        </div>
        <MatchRing value={score(j)} />
      </div>
      <div className="row wrap small" style={{ gap: "4px 12px", color: "var(--text-2)" }}>
        <span className="row" style={{ gap: 4 }}><Icon name="pin" size={13} />{j.location || "Location not listed"}</span>
        {pay(j) && <span className="row" style={{ gap: 4, fontWeight: 600, color: "var(--text)" }}><Icon name="dollar" size={13} />{pay(j)}</span>}
      </div>
      {tab === "hidden" && j.reject ? <div className="why why-hidden"><b>Hidden</b> · {j.reject}</div> : <div className="why"><b>Why it fits</b> · {why}</div>}
      <div className="row wrap" style={{ gap: 6 }}>
        {isNew && <Tag tone="orange"><Icon name="bolt" size={11} />&nbsp;New</Tag>}
        {isRemote(j) && <Tag>Remote</Tag>}
        <VisaTags j={j} />
        <Tag>{j.level ?? levelOf(j.title)}</Tag>
        {j.yearsMin != null && <Tag>{j.yearsMin}+ yrs</Tag>}
        {j.dupCount > 0 && <Tag>+{j.dupCount} more {j.dupCount === 1 ? "posting" : "postings"}</Tag>}
        <Tag>{sourceName[j.source] ?? j.source}</Tag>
      </div>
      <div className="row" style={{ gap: 8, marginTop: "auto" }}>
        <ApplyButton j={j} />
        <button className="btn btn-sm" onClick={(e) => { e.stopPropagation(); onOpen(); }}>Details</button>
        <span className="grow" />
        <SaveBtn j={j} tab={tab} onState={onState} />
        {tab !== "hidden" && <button className="btn btn-sm btn-icon" aria-label="Not interested" title="Not interested (H)" style={{ color: "var(--muted)" }} onClick={(e) => { e.stopPropagation(); onState(j, "hidden", "Hidden"); }}><Icon name="x" size={14} /></button>}
      </div>
    </article>
  );
}

function JobRow({ j, selected, tab, onOpen, onState }: { j: Job; selected: boolean; tab: string; onOpen: () => void; onState: (j: Job, s: string, m: string) => void }) {
  return (
    <div id={`job-${j.id}`} className="jrow" aria-selected={selected} onClick={onOpen} role="button" tabIndex={0} onKeyDown={(e) => e.key === " " && onOpen()}>
      <Logo name={j.company} size={36} />
      <div style={{ minWidth: 0 }}>
        <div className="row" style={{ gap: 8 }}><span className="ellipsis" style={{ fontWeight: 600 }}>{j.title}</span>{ageMs(j) < 2 * 864e5 && tab === "new" && <span className="c-loc"><Tag tone="orange">New</Tag></span>}</div>
        <div className="small sub ellipsis">{j.company} · {ago(j.postedAt ?? j.firstSeen)} · {levelOf(j.title)}<span className="c-narrow"> · {j.location || "Location not listed"}{pay(j) ? ` · ${pay(j)}` : ""}</span></div>
      </div>
      <span className="small ellipsis row c-loc" style={{ gap: 4, color: "var(--text-2)" }}><Icon name="pin" size={13} />{j.location || "—"}</span>
      <span className="small c-pay" style={{ fontWeight: 600 }}>{pay(j) || <span className="sub" style={{ fontWeight: 400 }}>Pay not listed</span>}</span>
      <MatchRing value={score(j)} size={40} />
      <div className="row" style={{ gap: 6, justifyContent: "flex-end" }}>
        <ApplyButton j={j} />
        <SaveBtn j={j} tab={tab} onState={onState} />
      </div>
    </div>
  );
}

function JobDetail({ job: j, tab, why, onClose, onState, onUpdated }: { job: Job; tab: string; why: string; onClose: () => void; onState: (j: Job, s: string, m: string) => void; onUpdated: (j: Job) => void }) {
  const { fail, toast, go, hasKey, openBrowser } = useApp();
  const [busy, setBusy] = useState<"rank" | "tailor" | null>(null);
  const [secs, setSecs] = useState(0);
  useEffect(() => {
    if (!busy) return;
    const start = Date.now();
    setSecs(0);
    const t = setInterval(() => setSecs(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => clearInterval(t);
  }, [busy]);
  const reasons = list(j.aiReasons);
  const gaps = list(j.aiGaps);
  const rank = async () => { setBusy("rank"); try { onUpdated(await api.rankJob(j.id)); } catch (e) { fail(e); } finally { setBusy(null); } };
  const tailor = async () => {
    setBusy("tailor");
    try { await api.tailor(j.id); toast("Tailored resume ready for your review in Profile & resumes"); go("profile"); } catch (e) { fail(e); } finally { setBusy(null); }
  };
  return (
    <article className="stack" style={{ padding: "20px 24px 40px", gap: 18 }}>
      <div className="row" style={{ alignItems: "flex-start", gap: 12 }}>
        <Logo name={j.company} size={44} />
        <div className="grow">
          <div className="small sub">{[j.company, ago(j.postedAt ?? j.firstSeen)].join(" · ")}</div>
          <h2 style={{ fontSize: 20, fontWeight: 650, letterSpacing: "-0.02em", lineHeight: 1.25, marginTop: 2 }} className="selectable">{j.title}</h2>
        </div>
        <button className="btn btn-sm btn-icon btn-quiet" aria-label="Close details" onClick={onClose}><Icon name="x" size={16} /></button>
      </div>
      <div className="row wrap" style={{ gap: 14 }}>
        <MatchRing value={score(j)} size={52} />
        <div className="stack small" style={{ gap: 2, color: "var(--text-2)" }}>
          <span className="row" style={{ gap: 5 }}><Icon name="pin" size={13} />{j.location || "Location not listed"}</span>
          {pay(j) && <span className="row" style={{ gap: 5, fontWeight: 600, color: "var(--text)" }}><Icon name="dollar" size={13} />{pay(j)}</span>}
          <span className="row" style={{ gap: 5 }}><Icon name="globe" size={13} />Via {sourceName[j.source] ?? j.source}</span>
        </div>
      </div>
      {j.reject && <div className="banner banner-gray small"><Icon name="alert" size={14} /><span><b>Hidden from your top 100:</b> {j.reject}</span></div>}
      <div className="row wrap" style={{ gap: 6 }}><VisaTags j={j} />{j.yearsMin != null && <Tag>Asks for {j.yearsMin}+ years</Tag>}{j.dupCount > 0 && <Tag>Also posted {j.dupCount} more {j.dupCount === 1 ? "time" : "times"}</Tag>}</div>
      <div className="row wrap" style={{ gap: 8 }}>
        <ApplyButton j={j} size="md" stop={false} />
        <button className="btn" onClick={() => openBrowser(j.id, false)}>Open posting</button>
        <button className="btn" disabled={!hasKey || busy !== null} onClick={() => void tailor()} title={hasKey ? undefined : "Add an AI key in Settings"}>{busy === "tailor" ? <span className="spinner" /> : <Icon name="spark" size={14} />}{busy === "tailor" ? `Tailoring… ${secs}s` : "Tailor resume"}</button>
      </div>
      <div className="row wrap" style={{ gap: 6 }}>
        {tab !== "saved" && <button className="btn btn-sm" onClick={() => onState(j, "saved", "Saved")}><Icon name="bookmark" size={13} />Save</button>}
        {!j.appStatus && <button className="btn btn-sm" title="You applied outside Career Agent: count and track it" onClick={() => onState(j, "applied", "Marked as applied")}><Icon name="check" size={13} />I applied</button>}
        {j.canUndo && <button className="btn btn-sm btn-quiet" title="Marked Applied by mistake? Put it back" onClick={() => void useApp.getState().undoApplied(j.id)}><Icon name="back" size={13} />Undo applied</button>}
        {tab !== "hidden" ? <button className="btn btn-sm btn-quiet" onClick={() => onState(j, "hidden", "Hidden")}>Not interested</button> : <button className="btn btn-sm btn-quiet" onClick={() => onState(j, "new", "Restored")}>Show again</button>}
        <span className="grow" />
        <button className="btn btn-sm btn-quiet" title="Open in your web browser" onClick={() => void openUrl(j.url)}><Icon name="external" size={13} /></button>
      </div>
      <section className="card card-pad">
        <div className="row"><h3 className="h2 grow" style={{ fontSize: 13.5 }}>Why it fits</h3>
          {hasKey && <button className="btn btn-sm" disabled={busy !== null} onClick={() => void rank()}>{busy === "rank" ? <span className="spinner" /> : <Icon name="spark" size={13} />}{busy === "rank" ? `Checking… ${secs}s` : reasons.length ? "Re-check" : "Explain with AI"}</button>}
        </div>
        <ul style={{ listStyle: "none", margin: "8px 0 0", padding: 0, fontSize: 13.5 }}>
          {(reasons.length ? reasons : [why]).map((r) => <li key={r} className="row" style={{ alignItems: "flex-start", padding: "4px 0" }}><span style={{ color: "var(--green)", paddingTop: 2 }}><Icon name="check" size={14} stroke={2} /></span>{r}</li>)}
          {gaps.map((r) => <li key={r} className="row" style={{ alignItems: "flex-start", padding: "4px 0" }}><span style={{ color: "var(--yellow)", paddingTop: 2 }}><Icon name="alert" size={14} /></span>{r}</li>)}
        </ul>
      </section>
      <section>
        <h3 className="h2" style={{ fontSize: 13.5, marginBottom: 8 }}>About the role</h3>
        <div className="job-body" style={{ whiteSpace: "pre-wrap", color: "var(--text-2)", fontSize: 13.5, lineHeight: 1.6 }}>{j.description || "The posting has no description. Open it to read more."}</div>
      </section>
    </article>
  );
}
