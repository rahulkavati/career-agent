import { useEffect, useMemo, useState, type ReactNode } from "react";
import { api, type Company, type Preferences, type ScanProgress } from "../lib/api";
import { useApp } from "../lib/store";
import { WORK_AUTH, needsSponsor } from "../lib/visa";
import { Chips, Icon, Switch, type IconName } from "./ui";
import { LocationPicker, RolePicker } from "./fields";

const LEVELS = ["Intern", "Junior", "Mid", "Senior", "Staff", "Principal"];
const COUNTRIES = [["US", "United States"], ["CA", "Canada"], ["UK", "United Kingdom"], ["IN", "India"], ["DE", "Germany"], ["any", "Any country"]] as const;
const RECENCY: [number | null, string][] = [[1, "24 hours"], [3, "3 days"], [7, "Week"], [14, "2 weeks"], [30, "Month"], [null, "Any time"]];
const RESULTS = [25, 50, 100];

const recencyLabel = (d: number | null) => RECENCY.find(([v]) => v === d)?.[1] ?? `${d} days`;
const authLabel = (v: string) => WORK_AUTH.find(([k]) => k === v)?.[1] ?? "";

/** Starts a search: saves the options as your preferences, then runs one search now. */
export async function runSearch(prefs?: Preferences) {
  const { setScan, fail, go, settings } = useApp.getState();
  // Show the search at once, on the Jobs page, before anything is saved or fetched.
  setScan({ scanId: 0, running: true, phase: "checking", current: "", companiesTotal: 0, companiesChecked: 0, jobsFound: 0, newJobs: 0, matched: 0, strong: 0, message: "Starting your search", startedAt: new Date().toISOString(), finishedAt: null, error: null, recent: [] });
  go("jobs");
  try {
    if (prefs) {
      // Custom roles may have been added while the sheet was open; keep the latest list.
      const p = { ...prefs, customRoles: useApp.getState().settings?.prefs.customRoles ?? prefs.customRoles };
      useApp.setState({ settings: settings ? { ...settings, prefs: p } : settings });
      setScan(await api.searchStart(p));
    } else {
      setScan(await api.scanNow());
    }
  } catch (e) {
    setScan(null);
    fail(e);
  }
}

/** The options for one search, prefilled from your preferences. Nothing runs until you press Search. */
export function SearchComposer({ onClose }: { onClose: () => void }) {
  const { settings } = useApp();
  const [years, setYears] = useState(0);
  useEffect(() => { void api.getProfile().then((pr) => setYears(pr?.yearsExperience ?? 0)).catch(() => {}); }, []);
  const [p, setP] = useState<Preferences>(() => ({ ...settings!.prefs, results: settings!.prefs.results || 50, sources: settings!.prefs.sources?.length ? settings!.prefs.sources : ["boards", "workday", "hn"] }));
  const [companies, setCompanies] = useState<Company[]>([]);
  useEffect(() => { void api.companies().then(setCompanies).catch(() => {}); }, []);
  const set = (patch: Partial<Preferences>) => setP((x) => ({ ...x, ...patch }));
  const flip = (list: string[], v: string) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);
  const counts = useMemo(() => {
    const on = companies.filter((c) => c.enabled);
    return { boards: on.filter((c) => c.ats !== "workday" && c.ats !== "hn").length, workday: on.filter((c) => c.ats === "workday").length, hn: on.filter((c) => c.ats === "hn").length };
  }, [companies]);
  const pages = p.sources.reduce((n, s) => n + (counts as Record<string, number>)[s], 0);
  const yearsAuto = Math.max(2, years + 2);
  const canSearch = p.roles.length > 0 && p.sources.length > 0;
  const go = () => { if (!canSearch) return; onClose(); void runSearch(p); };

  useEffect(() => {
    const k = (e: KeyboardEvent) => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) { e.preventDefault(); go(); } if (e.key === "Escape") onClose(); };
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  });

  return (
    <div className="modal-back" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="composer" role="dialog" aria-modal="true" aria-label="Search for jobs">
        <header className="composer-head">
          <div className="composer-orb"><Icon name="search" size={18} /></div>
          <div className="grow">
            <h2>Find jobs that fit you</h2>
            <p>Starts from your profile and preferences. Nothing runs until you press Search.</p>
          </div>
          <button className="btn btn-icon btn-quiet" aria-label="Close" onClick={onClose}><Icon name="x" size={16} /></button>
        </header>

        <div className="composer-body pane">
          <Block icon="jobs" title="Role" hint="Titles are matched by meaning, so “SWE”, “Software Developer” and “Member of Technical Staff” all count.">
            <RolePicker values={p.roles} onChange={(roles) => set({ roles })} />
            <Field label="Level">
              <div className="row wrap" style={{ gap: 6 }}>{LEVELS.map((l) => <button key={l} type="button" className="fchip" aria-pressed={p.levels.includes(l)} onClick={() => set({ levels: flip(p.levels, l) })}>{l}</button>)}</div>
            </Field>
            <Field label="Years asked for" hint={`Hides jobs asking for more. Automatic: up to ${yearsAuto}, your experience plus two.`}>
              <div className="seg" role="radiogroup" aria-label="Most years of experience asked for">
                {[[null, "Automatic"], [1, "Up to 1"], [2, "Up to 2"], [3, "Up to 3"], [5, "Up to 5"], [99, "Any"]].map(([v, l]) => (
                  <button key={String(v)} role="radio" aria-checked={p.maxYears === v} onClick={() => set({ maxYears: v as number | null })}>{l}</button>
                ))}
              </div>
            </Field>
          </Block>

          <Block icon="globe" title="Where">
            <div className="row wrap" style={{ gap: 14 }}>
              <Field label="Can work in">
                <select className="fselect" value={p.country || "US"} onChange={(e) => set({ country: e.target.value })}>
                  {COUNTRIES.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
                </select>
              </Field>
              <Field label="Remote"><Switch label="Include remote jobs" on={p.remoteOk} onChange={(remoteOk) => set({ remoteOk })} /></Field>
            </div>
            <Field label="Cities" hint="Leave empty for anywhere in the country.">
              <LocationPicker values={p.locations.filter((l) => !/remote/i.test(l))} onChange={(locs) => set({ locations: [...locs, ...p.locations.filter((l) => /remote/i.test(l))] })} />
            </Field>
          </Block>

          <Block icon="clock" title="Posted within" hint="Newer postings get far more replies.">
            <div className="seg seg-wide" role="radiogroup" aria-label="Posted within">
              {RECENCY.map(([v, l]) => <button key={l} role="radio" aria-checked={p.maxAgeDays === v} onClick={() => set({ maxAgeDays: v })}>{l}</button>)}
            </div>
          </Block>

          <Block icon="lock" title="Work authorization" hint="Jobs that need US citizenship or a security clearance are always hidden unless you're a citizen.">
            <div className="seg seg-wrap" role="radiogroup" aria-label="Work authorization">
              {WORK_AUTH.map(([v, l]) => <button key={v} role="radio" aria-checked={p.workAuth === v} onClick={() => set({ workAuth: v, hideNoSponsor: needsSponsor(v) })}>{l}</button>)}
            </div>
            {needsSponsor(p.workAuth) && (
              <div className="callout">
                <Switch label="Hide jobs that can't sponsor" on={p.hideNoSponsor} onChange={(hideNoSponsor) => set({ hideNoSponsor })} />
                <span>Hide jobs that say they can't sponsor a visa. Jobs that do sponsor are ranked higher either way.</span>
              </div>
            )}
          </Block>

          <Block icon="dollar" title="Pay">
            <div className="row wrap" style={{ gap: 14, alignItems: "flex-end" }}>
              <Field label="At least (per year)">
                <div className="money"><span>$</span><input className="input num" inputMode="numeric" placeholder="Any" value={p.minPay ?? ""} onChange={(e) => { const n = parseInt(e.target.value.replace(/\D/g, ""), 10); set({ minPay: Number.isFinite(n) ? n : null }); }} aria-label="Minimum yearly pay" /></div>
              </Field>
              <Switch label="Hide jobs with no pay listed" on={p.hideNoPay} onChange={(hideNoPay) => set({ hideNoPay })} /><span className="small">Hide jobs with no pay listed</span>
            </div>
          </Block>

          <Block icon="x" title="Leave out" hint="Jobs that mention any of these words are hidden.">
            <Chips label="Add a word to leave out" values={p.exclude} onChange={(exclude) => set({ exclude })} placeholder="e.g. clearance, crypto, contract" />
          </Block>

          <Block icon="companies" title="Search in">
            <div className="source-grid">
              <SourceCard on={p.sources.includes("boards")} onClick={() => set({ sources: flip(p.sources, "boards") })} title="Company career pages" note={`${counts.boards} companies on Greenhouse, Lever, Ashby and more`} />
              <SourceCard on={p.sources.includes("workday")} onClick={() => set({ sources: flip(p.sources, "workday") })} title="Large employers" note={`${counts.workday} on Workday, searched for your roles only`} />
              <SourceCard on={p.sources.includes("hn")} onClick={() => set({ sources: flip(p.sources, "hn") })} title="Startups" note="Hacker News hiring posts and YC startup jobs" />
            </div>
          </Block>

          <Block icon="spark" title="Results">
            <div className="row wrap" style={{ gap: 18, alignItems: "flex-start" }}>
              <Field label="Show the best">
                <div className="seg" role="radiogroup" aria-label="Number of results">
                  {RESULTS.map((n) => <button key={n} role="radio" aria-checked={p.results === n} onClick={() => set({ results: n })}>{n}</button>)}
                </div>
              </Field>
              <Field label="AI double-check" hint={p.useAi ? `The AI reads only the top candidates it hasn't seen before: at most ${Math.ceil((p.results * 1.4) / 5)} requests.` : "Ranked on this computer only. Faster, no AI use."}>
                <Switch label="Let the AI double-check the best matches" on={p.useAi} onChange={(useAi) => set({ useAi })} />
              </Field>
            </div>
          </Block>
        </div>

        <footer className="composer-foot">
          <div className="grow small sub">{canSearch ? <>Searches <b>{pages}</b> {pages === 1 ? "source" : "sources"}. Usually 1–3 minutes.</> : p.roles.length === 0 ? "Add at least one role." : "Choose where to search."}</div>
          <button className="btn btn-quiet" onClick={onClose}>Cancel</button>
          <button className="btn btn-primary btn-lg" disabled={!canSearch} onClick={go}><Icon name="search" size={15} />Search<kbd>⌘↵</kbd></button>
        </footer>
      </div>
    </div>
  );
}

function Block({ icon, title, hint, children }: { icon: IconName; title: string; hint?: string; children: ReactNode }) {
  return (
    <section className="cblock">
      <div className="cblock-icon"><Icon name={icon} size={15} /></div>
      <div className="grow stack" style={{ gap: 10, minWidth: 0 }}>
        <div><h3>{title}</h3>{hint && <p className="small sub">{hint}</p>}</div>
        {children}
      </div>
    </section>
  );
}

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return <div className="cfield"><div className="cfield-label">{label}</div>{children}{hint && <div className="small sub" style={{ marginTop: 4 }}>{hint}</div>}</div>;
}

function SourceCard({ on, onClick, title, note }: { on: boolean; onClick: () => void; title: string; note: string }) {
  return (
    <button type="button" className={`source-card ${on ? "on" : ""}`} aria-pressed={on} onClick={onClick}>
      <span className={`box ${on ? "on" : ""}`}>{on && <Icon name="check" size={11} stroke={3} />}</span>
      <span className="stack" style={{ gap: 2, textAlign: "left" }}><b>{title}</b><span className="small sub">{note}</span></span>
    </button>
  );
}

/** One line that says what the current search looks for. Click to change it. */
export function SearchSummary({ onEdit }: { onEdit: () => void }) {
  const p = useApp((s) => s.settings!.prefs);
  const parts: [IconName, string][] = [
    ["jobs", p.roles.length ? p.roles.slice(0, 2).join(", ") + (p.roles.length > 2 ? ` +${p.roles.length - 2}` : "") : "Any role"],
    ["globe", [p.country === "any" ? "Anywhere" : p.country || "US", p.locations.filter((l) => !/remote/i.test(l)).length ? p.locations.filter((l) => !/remote/i.test(l)).slice(0, 2).join(", ") : "", p.remoteOk ? "Remote ok" : ""].filter(Boolean).join(" · ")],
    ["clock", p.maxAgeDays ? `Past ${recencyLabel(p.maxAgeDays).toLowerCase()}` : "Any time"],
    ["prefs", p.levels.length ? p.levels.join(", ") : "Any level"],
  ];
  if (p.workAuth) parts.push(["lock", authLabel(p.workAuth) + (p.hideNoSponsor ? " · sponsors only" : "")]);
  return (
    <button className="search-summary" onClick={onEdit} title="Change search">
      {parts.map(([icon, text]) => <span key={icon} className="ss-part"><Icon name={icon} size={12} />{text}</span>)}
      <span className="ss-edit"><Icon name="edit" size={12} />Edit</span>
    </button>
  );
}

const STEPS: [string, string][] = [["checking", "Checking career pages"], ["discovering", "Spotting new companies"], ["details", "Reading likely matches"], ["matching", "Matching to your profile"], ["ranking", "AI double-check"]];

/** The search as it happens: each stage of the funnel with live numbers, then the result. */
export function SearchProgress({ scan, onDone }: { scan: ScanProgress; onDone: () => void }) {
  const useAi = useApp((s) => s.settings?.prefs.useAi ?? true);
  const steps = STEPS.filter(([k]) => k !== "ranking" || useAi);
  const phase = scan.phase ?? "checking";
  const idx = phase === "done" ? steps.length : Math.max(0, steps.findIndex(([k]) => k === phase));
  const done = !scan.running;
  const pct = done ? 100 : phase === "checking" ? (scan.companiesChecked / Math.max(1, scan.companiesTotal)) * 60 : Math.min(98, 60 + (idx / steps.length) * 40);
  const n = (v?: number) => (v ?? 0).toLocaleString();
  const tiles: { k: string; label: string; value: string; on: boolean }[] = [
    { k: "pages", label: "Career pages", value: phase === "checking" && !done ? `${scan.companiesChecked}/${scan.companiesTotal || "…"}` : n(scan.companiesTotal), on: true },
    { k: "open", label: "Open jobs", value: n(scan.considered || scan.jobsFound), on: scan.jobsFound > 0 },
    { k: "fit", label: "Fit your filters", value: n(scan.fit), on: !!scan.fit },
    { k: "read", label: "Read in full", value: n(scan.read), on: !!scan.read },
    { k: "best", label: "Best matches", value: n(scan.matched), on: idx >= 3 && scan.matched > 0 },
  ];
  if (useAi) tiles.push({ k: "ai", label: "AI checked", value: n(scan.aiChecked), on: done && !!scan.aiChecked });
  return (
    <section className={`search-live ${done ? "done" : ""}`} aria-live="polite">
      <div className="sl-head">
        <div className={`sl-orb ${done ? "done" : ""}`}>{done ? <Icon name="check" size={22} stroke={2.6} /> : <Icon name="search" size={20} />}</div>
        <div className="grow">
          <h2>{done ? (scan.error ? "Search finished with a problem" : `${scan.matched} ${scan.matched === 1 ? "job fits" : "jobs fit"} your profile`) : !scan.companiesTotal && phase === "checking" ? "Starting your search…" : steps[Math.min(idx, steps.length - 1)][1] + "…"}</h2>
          <p className="sub">{done
            ? scan.error ? scan.error : `${scan.strong} strong ${scan.strong === 1 ? "match" : "matches"} · ${n(scan.newJobs)} new postings since your last search${scan.discovered ? ` · ${scan.discovered} new companies spotted` : ""}`
            : phase === "checking" ? (scan.current ? `Now: ${scan.current}` : "Starting…") : scan.message}</p>
        </div>
        {done && <button className="btn btn-primary" onClick={onDone}>See the jobs<Icon name="forward" size={14} /></button>}
      </div>
      <div className="sl-bar"><div style={{ width: `${pct}%` }} /></div>
      <div className="sl-funnel">
        {tiles.map((t, i) => (
          <div key={t.k} className={`sl-tile ${t.on ? "on" : ""}`} style={{ ["--i" as string]: i }}>
            <div className="sl-num num">{t.on ? t.value : "—"}</div>
            <div className="sl-label">{t.label}</div>
          </div>
        ))}
      </div>
      <ol className="sl-steps">
        {steps.map(([k, label], i) => (
          <li key={k} className={i < idx || done ? "done" : i === idx ? "now" : ""}>
            <span className="sl-dot">{i < idx || done ? <Icon name="check" size={11} stroke={3} /> : i === idx ? <span className="spinner" /> : null}</span>{label}
          </li>
        ))}
      </ol>
    </section>
  );
}
