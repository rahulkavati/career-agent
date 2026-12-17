import { useEffect, useRef, useState } from "react";
import type { ScanProgress } from "../lib/api";
import { useApp } from "../lib/store";
import { sourceName } from "../lib/format";
import { WORK_AUTH } from "../lib/visa";
import { Icon, Logo } from "./ui";

const STEPS = [["checking", "Check job boards"], ["discovering", "Find new companies"], ["details", "Read likely matches"], ["matching", "Match to you"], ["ranking", "AI picks top 100"]] as const;

function prefsLine(): string[] {
  const p = useApp.getState().settings?.prefs;
  if (!p) return [];
  const age = p.maxAgeDays ? `Posted in the last ${p.maxAgeDays >= 30 ? `${Math.round(p.maxAgeDays / 30)} month${p.maxAgeDays >= 60 ? "s" : ""}` : p.maxAgeDays === 7 ? "week" : p.maxAgeDays === 14 ? "2 weeks" : `${p.maxAgeDays} days`}` : "Any posting date";
  return [
    age,
    p.country === "any" ? "Any country" : `Can work in ${p.country}`,
    p.remoteOk ? "Remote included" : "No remote",
    `Match ${p.minMatch || 50}+`,
    ...(p.workAuth ? [WORK_AUTH.find((w) => w[0] === p.workAuth)?.[1] ?? ""] : []),
    ...(p.hideNoSponsor ? ["Hiding no sponsorship"] : []),
    ...(p.hideNoPay ? ["Pay listed only"] : []),
  ];
}

/** Shows a scan while it runs (step by step, with a live log) and a summary when it finishes. */
export function ScanBar() {
  const { scan, go } = useApp();
  const [finished, setFinished] = useState<ScanProgress | null>(null);
  const [open, setOpen] = useState(false);
  const wasRunning = useRef(false);

  useEffect(() => {
    if (scan?.running) { wasRunning.current = true; setFinished(null); return; }
    if (scan && wasRunning.current && !scan.running) {
      wasRunning.current = false;
      setFinished(scan);
      setOpen(false);
      if ((scan.discovered ?? 0) > 0) useApp.setState({ pendingDiscover: scan.discovered ?? 0 });
      const t = setTimeout(() => setFinished(null), 45_000);
      return () => clearTimeout(t);
    }
  }, [scan]);

  if (scan?.running) {
    const phase = scan.phase || "checking";
    const ai = /(\d+) of (\d+)/.exec(scan.message);
    const pct = phase === "checking" ? (scan.companiesTotal ? (scan.companiesChecked / scan.companiesTotal) * 65 : 2)
      : phase === "discovering" ? 66 : phase === "details" ? 70 : phase === "matching" ? 74 : phase === "ranking" ? 76 + (ai ? (Number(ai[1]) / Number(ai[2])) * 23 : 0) : 100;
    const idx = STEPS.findIndex(([k]) => k === phase);
    const detail = phase === "checking"
      ? `${scan.companiesChecked} of ${scan.companiesTotal} sources${scan.current ? ` · ${scan.current}` : ""} · ${scan.jobsFound.toLocaleString()} jobs seen, ${scan.newJobs} new`
      : phase === "discovering" ? "Checking job-board links in hiring posts"
      : phase === "details" ? (scan.message.includes(" of ") ? scan.message : "Downloading full postings only for jobs that could fit you")
      : phase === "matching" ? `Scoring ${scan.jobsFound.toLocaleString()} jobs on this computer with your preferences`
      : ai ? `Your matches are ready. AI is re-ranking the top ${ai[2]} in the background (${ai[1]} of ${ai[2]}).` : "Your matches are ready. AI is re-ranking the best ones in the background.";
    return (
      <div style={{ position: "relative", zIndex: 20 }}>
        <div className="scanbar" role="status" aria-live="polite">
          <span className="spinner" style={{ borderTopColor: "var(--brand)" }} />
          <b style={{ fontWeight: 650 }}>Finding jobs</b>
          <span className="steps" aria-hidden="true">
            {STEPS.map(([k, l], i) => (
              <span key={k} className={`step ${i === idx ? "on" : i < idx ? "ok" : ""}`}>{i < idx ? <Icon name="check" size={12} stroke={2.4} /> : <span className="num">{i + 1}</span>}{l}{i < STEPS.length - 1 && <span style={{ opacity: 0.5, marginLeft: 6 }}>›</span>}</span>
            ))}
          </span>
          <span className="grow ellipsis small" style={{ color: "var(--text-2)" }}>{detail}</span>
          {phase === "ranking" && <button className="btn btn-sm" onClick={() => go("jobs")}>View matches</button>}
          <span className="num small">{Math.round(pct)}%</span>
          <button className="btn btn-sm btn-quiet" aria-expanded={open} onClick={() => setOpen(!open)} style={{ color: "inherit" }}>{open ? "Hide" : "Details"}<Icon name="chev" size={12} /></button>
          <div className="track"><div style={{ width: `${pct}%` }} /></div>
        </div>
        {open && (
          <div className="scan-panel">
            <div className="row wrap" style={{ gap: 6 }}>
              <span className="small" style={{ fontWeight: 600, marginRight: 4 }}>Using your preferences</span>
              {prefsLine().map((t) => <span key={t} className="tag tag-gray">{t}</span>)}
              <button className="link small" onClick={() => { go("preferences"); setOpen(false); }}>Change</button>
            </div>
            <ul className="group" style={{ margin: "12px 0 0", maxHeight: 300, overflowY: "auto" }}>
              {(scan.recent ?? []).map((r, i) => (
                <li key={`${r.company}-${i}`} className="group-row" style={{ minHeight: 44, padding: "8px 14px" }}>
                  <Logo name={r.company} size={28} />
                  <span className="grow ellipsis" style={{ fontWeight: 500 }}>{r.company}</span>
                  <span className="small sub">{sourceName[r.source] ?? r.source}</span>
                  <span className="small num" style={{ width: 150, textAlign: "right", color: r.status === "ok" ? "var(--text-2)" : "var(--yellow)" }}>
                    {r.status === "ok" ? `${r.found.toLocaleString()} jobs${r.new ? ` · ${r.new} new` : ""}` : r.status === "not_found" ? "Board not found" : "Couldn't reach"}
                  </span>
                  <span style={{ color: r.status === "ok" ? "var(--green)" : "var(--yellow)", display: "flex" }}><Icon name={r.status === "ok" ? "check" : "alert"} size={14} stroke={2.2} /></span>
                </li>
              ))}
              {(scan.recent ?? []).length === 0 && <li className="group-row small sub">Starting…</li>}
            </ul>
          </div>
        )}
      </div>
    );
  }
  if (finished) {
    const failed = !!finished.error && finished.companiesChecked === 0;
    const disc = finished.discovered ?? 0;
    return (
      <div className={`scanbar ${failed ? "failed" : "done"}`} role="status" aria-live="polite">
        <Icon name={failed ? "alert" : "check"} size={15} stroke={2.2} />
        <b style={{ fontWeight: 650 }}>{failed ? "Scan stopped" : "Scan finished"}</b>
        <span className="grow small ellipsis" style={{ color: "var(--text-2)" }}>
          Checked {finished.companiesChecked} sources · {finished.newJobs} new jobs · {finished.matched.toLocaleString()} matches · {finished.strong} strong
          {finished.error ? ` · AI ranking skipped: ${finished.error}` : ""}
        </span>
        {disc > 0 && <button className="btn btn-sm btn-primary" onClick={() => { useApp.setState({ discoverOpen: true }); setFinished(null); }}><Icon name="companies" size={13} />Review {disc} new compan{disc === 1 ? "y" : "ies"}</button>}
        {finished.strong > 0 || finished.newJobs > 0 ? <button className="btn btn-sm" onClick={() => { go("jobs"); setFinished(null); }}>View matches</button> : null}
        <button className="btn btn-sm btn-icon btn-quiet" aria-label="Dismiss" onClick={() => setFinished(null)}><Icon name="x" size={14} /></button>
      </div>
    );
  }
  return null;
}
