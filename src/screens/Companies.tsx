import { useEffect, useMemo, useState } from "react";
import { api, errorText, type Company } from "../lib/api";
import { useApp } from "../lib/store";
import { ago, sourceName } from "../lib/format";
import { Icon, Logo, SkeletonRows, Switch, Tag } from "../components/ui";

export default function CompaniesView() {
  const { fail, scan, toast, pendingDiscover, discoverOpen } = useApp();
  const [list, setList] = useState<Company[] | null>(null);
  const [filter, setFilter] = useState<"watching" | "paused" | "problems">("watching");
  const [q, setQ] = useState("");
  const [url, setUrl] = useState("");
  const [err, setErr] = useState("");
  const load = () => api.companies().then(setList).catch(fail);
  useEffect(() => { void load(); }, [scan?.running, discoverOpen]); // eslint-disable-line react-hooks/exhaustive-deps

  const add = async () => {
    setErr("");
    try { const c = await api.addCompany(url.trim()); setUrl(""); toast(`Watching ${c.name}`); await load(); } catch (e) { setErr(errorText(e)); }
  };
  const shown = useMemo(() => (list ?? []).filter((c) =>
    (filter === "watching" ? c.enabled : filter === "paused" ? !c.enabled : c.status === "not_found" || c.status === "error") &&
    (!q || c.name.toLowerCase().includes(q.toLowerCase()))), [list, filter, q]);
  const n = (f: typeof filter) => (list ?? []).filter((c) => (f === "watching" ? c.enabled : f === "paused" ? !c.enabled : c.status === "not_found" || c.status === "error")).length;

  return (
    <div className="page enter" style={{ maxWidth: 1180 }}>
      <div className="page-head">
        <div className="grow"><h1 className="h1">Companies</h1><p className="sub" style={{ marginTop: 6 }}>{n("watching")} sources watched · company job boards on Greenhouse, Lever, Ashby, Workable, SmartRecruiters, Recruitee, Breezy and Workday, plus Hacker News hiring posts</p></div>
        <button className="btn" disabled={scan?.running} onClick={() => api.scanNow().then((p) => useApp.getState().setScan(p)).catch(fail)}>{scan?.running ? <span className="spinner" /> : <Icon name="search" size={14} />}Find jobs now</button>
      </div>
      {pendingDiscover > 0 && (
        <div className="banner" style={{ background: "var(--tint)", color: "var(--accent-text)", marginBottom: 16 }}>
          <Icon name="spark" size={16} />
          <span className="grow"><b>{pendingDiscover} new compan{pendingDiscover === 1 ? "y" : "ies"} found</b> in recent hiring posts. Add the ones you want watched.</span>
          <button className="btn btn-sm btn-primary" onClick={() => useApp.setState({ discoverOpen: true })}>Review</button>
        </div>
      )}
      <div className="row" style={{ gap: 20, alignItems: "flex-start" }}>
        <section className="card grow" style={{ overflow: "hidden" }}>
          <div className="row" style={{ padding: "14px 16px", gap: 8, borderBottom: "1px solid var(--line-soft)" }}>
            {(["watching", "paused", "problems"] as const).map((f) => <button key={f} className="fchip" aria-pressed={filter === f} onClick={() => setFilter(f)}>{f[0].toUpperCase() + f.slice(1)}<span className="n">{n(f)}</span></button>)}
            <span className="grow" />
            <div className="row" style={{ position: "relative", width: 220 }}>
              <span style={{ position: "absolute", left: 10, color: "var(--muted)", display: "flex" }}><Icon name="search" size={14} /></span>
              <input className="input" aria-label="Search companies" style={{ paddingLeft: 30, height: 32 }} placeholder="Search" value={q} onChange={(e) => setQ(e.target.value)} />
            </div>
          </div>
          {!list ? <SkeletonRows /> : (
            <table className="t">
              <thead><tr><th>Company</th><th>Board</th><th>Status</th><th>Last checked</th><th style={{ textAlign: "right", paddingRight: 18 }}>Watch</th></tr></thead>
              <tbody>
                {shown.map((c) => (
                  <tr key={c.id}>
                    <td><div className="row" style={{ gap: 10 }}>{c.ats === "hn" ? <span className="logo" style={{ width: 30, height: 30, borderRadius: 7, background: "#ff6600", color: "#fff", fontSize: 13 }}>Y</span> : <Logo name={c.name} size={30} />}<span style={{ fontWeight: 600 }}>{c.name}</span></div></td>
                    <td className="sub">{sourceName[c.ats] ?? c.ats}</td>
                    <td>{c.status === "not_found" ? <Tag tone="yellow">Board not found</Tag> : c.status === "error" ? <Tag tone="red">Couldn't reach</Tag> : c.lastChecked ? <Tag tone="green">OK</Tag> : <Tag>Not checked yet</Tag>}</td>
                    <td className="sub small">{c.lastChecked ? ago(c.lastChecked) : "–"}</td>
                    <td style={{ textAlign: "right", paddingRight: 18 }}><Switch label={`Watch ${c.name}`} on={c.enabled} onChange={async (v) => { try { await api.toggleCompany(c.id, v); await load(); } catch (e) { fail(e); } }} /></td>
                  </tr>
                ))}
                {shown.length === 0 && <tr><td colSpan={5} className="sub" style={{ padding: 24 }}>No companies here.</td></tr>}
              </tbody>
            </table>
          )}
        </section>
        <div className="stack" style={{ width: 320, flexShrink: 0, gap: 16 }}>
          <section className="card card-pad stack" style={{ gap: 10 }}>
            <h2 className="h2">Add by link</h2>
            <p className="small sub">Paste a company's careers page. Boards on Greenhouse, Lever, Ashby, Workable, SmartRecruiters, Recruitee, Breezy and Workday are detected automatically.</p>
            <input className="input" aria-label="Careers page link" placeholder="jobs.lever.co/company" value={url} onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => e.key === "Enter" && url.trim() && void add()} />
            {err && <div className="error-text" role="alert">{err}</div>}
            <button className="btn btn-primary" disabled={!url.trim()} onClick={() => void add()}><Icon name="plus" size={14} />Add company</button>
          </section>
          <section className="card card-pad small sub" style={{ lineHeight: 1.5 }}>
            Boards that stop existing are turned off automatically and show under Problems. Turning a company off keeps its saved and applied jobs.
          </section>
        </div>
      </div>
    </div>
  );
}
