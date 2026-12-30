import { useEffect, useMemo, useState } from "react";
import { api, type ApplyDraft, type Dashboard, type DashRange, type DashSource, type ResumeRow, type Today } from "../lib/api";
import { useApp } from "../lib/store";
import { ago, greeting, pay, score } from "../lib/format";
import { Collapsible, Icon, Logo, MatchRing, type IconName } from "../components/ui";
import { ApplyButton } from "../components/ApplyButton";

const RANGES: [DashRange, string][] = [["today", "Today"], ["7d", "7 days"], ["30d", "30 days"], ["90d", "90 days"], ["all", "All time"]];
const SOURCES: [DashSource, string, IconName][] = [["all", "Everything", "grid"], ["app", "Career Agent", "bolt"], ["email", "From Gmail", "mail"], ["manual", "Added by you", "edit"]];
const STATUS_LABEL: Record<string, string> = { applied: "Waiting", assessment: "Assessment", interviewing: "Interviewing", offer: "Offer", rejected: "Not moving forward", withdrawn: "Withdrew" };
const STATUS_TONE: Record<string, string> = { applied: "var(--blue)", assessment: "var(--yellow)", interviewing: "var(--primary)", offer: "var(--green)", rejected: "var(--muted)", withdrawn: "var(--line)" };
const SOURCE_LABEL: Record<string, string> = { app: "Career Agent", email: "Found in Gmail", manual: "Added by you" };
const FEED: [string, string][] = [["all", "All"], ["applied", "Applied"], ["replies", "Replies"], ["interviews", "Interviews"]];
const DRAFT_NOTE: Record<string, string> = { needs_input: "Needs your answers", needs_login: "Sign in needed", waiting_form: "Open the form", blocked: "Paused", attention: "Check the page", stopped: "Stopped", review: "Ready for you to submit", submitted_on_page: "Confirm you submitted", checking: "In progress", filling: "In progress", continuing: "In progress" };

// How many items each dashboard list shows before "Show all", so no list can grow the page without limit.
const NEEDS_PREVIEW = 3, MATCHES_PREVIEW = 3, FEED_PREVIEW = 5, FEED_MAX = 15;

const remember = <T extends string>(key: string, fallback: T): T => { try { return (localStorage.getItem(key) as T) || fallback; } catch { return fallback; } };
const keep = (key: string, v: string) => { try { localStorage.setItem(key, v); } catch { /* storage unavailable */ } };

/** Today: the job search at a glance. How much you applied, what came back, what needs you, and the best new matches. */
export default function TodayView() {
  const { go, scan, fail, hasKey, openBrowser, pendingDiscover } = useApp();
  const appsRev = useApp((s) => s.appsRev);
  const jobsRev = useApp((s) => s.jobsRev);
  const [range, setRange] = useState<DashRange>(() => remember("dash.range", "7d"));
  const [source, setSource] = useState<DashSource>(() => remember("dash.source", "all"));
  const [feed, setFeed] = useState("all");
  const [feedAll, setFeedAll] = useState(false);
  const [needsAll, setNeedsAll] = useState(false);
  const [d, setD] = useState<Dashboard | null>(null);
  const [t, setT] = useState<Today | null>(null);
  const [drafts, setDrafts] = useState<ApplyDraft[]>([]);
  const [name, setName] = useState("");
  useEffect(() => { void api.getProfile().then((p) => setName(p?.name.split(" ")[0] ?? "")).catch(() => {}); }, []);
  useEffect(() => { keep("dash.range", range); keep("dash.source", source); api.dashboard(range, source).then(setD).catch(fail); }, [range, source, appsRev, fail]);
  useEffect(() => { api.today().then(setT).catch(fail); void api.applyDrafts().then(setDrafts).catch(() => {}); }, [scan?.running, fail, jobsRev, appsRev]);

  const rangeLabel = RANGES.find((r) => r[0] === range)?.[1] ?? "";
  const day = new Date().toLocaleDateString([], { weekday: "long", month: "long", day: "numeric" });
  const delta = d && d.previous != null && range !== "today" ? d.applied - d.previous : null;
  const rate = d && d.applied ? Math.round((d.replied / d.applied) * 100) : null;
  const max = Math.max(1, ...(d?.series.map((b) => b.count) ?? [1]));
  const todayKey = new Date().toLocaleDateString("en-CA");
  const recent = useMemo(() => (d?.recent ?? []).filter((e) => feed === "all" ? true : feed === "applied" ? e.kind === "applied" : feed === "interviews" ? e.kind === "interviewing" || e.kind === "offer" : e.kind !== "applied"), [d, feed]);
  const needs: { key: string; icon: IconName; title: string; note: string; cta: string; act: () => void; tone: string }[] = [
    ...drafts.map((x) => ({ key: x.id, icon: (x.status === "review" ? "check" : "edit") as IconName, title: x.status === "review" ? `Submit to ${x.company}` : `Finish ${x.company}`, note: [x.title, DRAFT_NOTE[x.status]].filter(Boolean).join(" · "), cta: x.status === "review" ? "Review" : "Resume", act: () => openBrowser(x.jobId, false), tone: x.status === "review" ? "green" : "orange" })),
    ...(t?.needsApproval ?? []).map((r: ResumeRow) => ({ key: r.id, icon: "file" as IconName, title: "Approve a tailored resume", note: r.name, cta: "Review", act: () => go("profile"), tone: "blue" })),
    ...(pendingDiscover > 0 ? [{ key: "disc", icon: "companies" as IconName, title: `${pendingDiscover} new ${pendingDiscover === 1 ? "company" : "companies"} hiring`, note: "Found in Hacker News posts", cta: "Review", act: () => useApp.setState({ discoverOpen: true }), tone: "gray" }] : []),
  ];
  const empty = d && d.applied === 0 && d.today === 0 && d.week === 0 && range === "all";

  return (
    <div className="page enter dash" style={{ maxWidth: 1240 }}>
      <div className="page-head" style={{ alignItems: "flex-end" }}>
        <div className="grow">
          <p className="small sub">{day}</p>
          <h1 className="h1" style={{ marginTop: 2 }}>{greeting()}{name ? `, ${name}` : ""}</h1>
        </div>
        <button className="btn" onClick={() => useApp.setState({ searchOpen: true })}><Icon name="search" size={14} />Search jobs</button>
        <button className="btn btn-primary" onClick={() => go("jobs")}><Icon name="arrow" size={14} />{t?.strongCount ? `${t.strongCount} strong matches` : "See matches"}</button>
      </div>
      {!hasKey && <div className="banner banner-yellow" style={{ marginBottom: 16 }}><Icon name="alert" size={16} /><span className="grow">AI features are off. Matching still works with local rules.</span><button className="btn btn-sm" onClick={() => go("settings")}>Add AI key</button></div>}

      <div className="dash-filters">
        <div className="seg" role="radiogroup" aria-label="Time range">{RANGES.map(([k, l]) => <button key={k} role="radio" aria-checked={range === k} onClick={() => setRange(k)}>{l}</button>)}</div>
        <span className="grow" />
        <div className="seg dash-src" role="radiogroup" aria-label="Where applications came from">{SOURCES.map(([k, l, i]) => <button key={k} role="radio" aria-label={l} aria-checked={source === k} onClick={() => setSource(k)} title={k === "all" ? "Every application" : `Only applications ${l === "From Gmail" ? "found in Gmail" : l === "Added by you" ? "you added by hand" : "sent with Career Agent"}`}><Icon name={i} size={13} /><span className="seg-label">{l}</span></button>)}</div>
      </div>

      <section className="dash-tiles">
        <Tile label="Applied today" value={d?.today ?? "–"} accent onClick={() => go("applications")} foot={d ? (d.streak > 1 ? <><Icon name="flame" size={12} />{d.streak}-day streak</> : d.today ? "Nice start" : "None yet today") : ""} />
        <Tile label={`Applied · ${rangeLabel}`} value={d?.applied ?? "–"} onClick={() => go("applications")} foot={delta == null ? (d ? `${d.week} in the last 7 days` : "") : <span className={delta > 0 ? "up" : delta < 0 ? "down" : ""}>{delta > 0 ? "▲" : delta < 0 ? "▼" : "•"} {Math.abs(delta)} vs previous {rangeLabel.toLowerCase()}</span>} />
        <Tile label="Heard back" value={rate == null ? "–" : `${rate}%`} onClick={() => go("applications")} foot={d ? `${d.replied} of ${d.applied} replied` : ""} />
        <Tile label="Interviews" value={d?.interviews ?? "–"} onClick={() => go("applications")} foot={d ? `${d.offers} ${d.offers === 1 ? "offer" : "offers"} · ${d.rejected} closed` : ""} />
      </section>

      {empty && (
        <section className="card dash-empty">
          <span className="composer-orb"><Icon name="bolt" size={18} /></span>
          <h2 className="h2">Your dashboard fills in as you apply</h2>
          <p className="small sub">Auto-apply a match, mark a job “I applied”, or connect Gmail to bring in applications you already sent.</p>
          <div className="row" style={{ gap: 8, justifyContent: "center" }}><button className="btn btn-primary" onClick={() => go("jobs")}>See matches</button><button className="btn" onClick={() => go("applications")}>Connect Gmail</button></div>
        </section>
      )}

      {/* What to do first on the left (needs, matches, activity); how it is going on the right. Every list shows a
          few items and links to the full view, so no section can grow the page without limit. */}
      <div className="dash-grid">
        <div className="stack dash-main" style={{ gap: 16, minWidth: 0 }}>
          <section className="card card-pad">
            <div className="row" style={{ marginBottom: 6, gap: 8 }}><h2 className="h2 grow">Needs you</h2>{needs.length > 0 && <span className="count-pill">{needs.length}</span>}</div>
            {needs.length === 0 ? <p className="small sub">All clear. Applications in progress, resumes to approve and new companies show up here.</p> : (needsAll ? needs : needs.slice(0, NEEDS_PREVIEW)).map((n) => (
              <div key={n.key} className="need-item">
                <span className={`need-ico t-${n.tone}`}><Icon name={n.icon} size={14} /></span>
                <div className="grow" style={{ minWidth: 0 }}><div className="ellipsis" style={{ fontWeight: 600, fontSize: 13 }}>{n.title}</div><div className="small sub ellipsis">{n.note}</div></div>
                <button className="btn btn-sm btn-soft" onClick={n.act}>{n.cta}</button>
              </div>
            ))}
            {needs.length > NEEDS_PREVIEW && <button className="link small dash-more" aria-expanded={needsAll} onClick={() => setNeedsAll(!needsAll)}>{needsAll ? "Show fewer" : `Show all ${needs.length}`}</button>}
          </section>
          <section className="card" style={{ padding: "14px 12px 8px" }}>
            <div className="row" style={{ padding: "0 8px 8px" }}><h2 className="h2 grow">Best new matches</h2><button className="link small" onClick={() => go("jobs")}>View all →</button></div>
            {t && t.strong.length === 0 && <p className="small sub" style={{ padding: "4px 8px 12px" }}>{t.jobsTracked ? `Tracking ${t.jobsTracked.toLocaleString()} open jobs, none strong yet. Widen roles or locations in a new search.` : "Search to find jobs that fit your profile."}</p>}
            {t?.strong.slice(0, MATCHES_PREVIEW).map((j) => (
              <div key={j.id} className="match-row" onClick={() => go("jobs", j.id)}>
                <Logo name={j.company} size={36} />
                <div className="grow" style={{ minWidth: 0 }}>
                  <div className="ellipsis" style={{ fontWeight: 600 }}>{j.title}</div>
                  <div className="small sub ellipsis">{[j.company, j.location, pay(j)].filter(Boolean).join(" · ")}</div>
                </div>
                <ApplyButton j={j} />
                <MatchRing value={score(j)} size={38} />
              </div>
            ))}
          </section>
          {!empty && (
            <section className="card card-pad">
              <div className="row wrap" style={{ marginBottom: 8, gap: 10 }}>
                <h2 className="h2 grow">Activity</h2>
                <div className="seg seg-sm" role="radiogroup" aria-label="Show">{FEED.map(([k, l]) => <button key={k} role="radio" aria-checked={feed === k} onClick={() => setFeed(k)}>{l}</button>)}</div>
              </div>
              {recent.length === 0 ? <p className="small sub">Nothing here for {rangeLabel.toLowerCase()}{source !== "all" ? `, ${SOURCES.find((s) => s[0] === source)?.[1].toLowerCase()}` : ""}.</p> : (
                <ol className="feed">
                  {recent.slice(0, feedAll ? FEED_MAX : FEED_PREVIEW).map((e, i) => (
                    <li key={i}>
                      <button onClick={() => go("applications", e.jobId)} title="Open this application">
                        <span className={`feed-dot k-${e.kind}`} />
                        <span className="grow" style={{ minWidth: 0 }}><span className="ellipsis" style={{ display: "block" }}><b>{e.company}</b> · {e.title}</span><span className="small sub ellipsis" style={{ display: "block" }}>{e.jobTitle}{e.source === "gmail" || e.source === "email" ? " · from Gmail" : e.source === "ai" ? " · read by AI" : ""}</span></span>
                        <span className="small sub" style={{ whiteSpace: "nowrap" }}>{ago(e.at)}</span>
                      </button>
                    </li>
                  ))}
                </ol>
              )}
              <div className="row dash-more" style={{ gap: 14 }}>
                {recent.length > FEED_PREVIEW && <button className="link small" aria-expanded={feedAll} onClick={() => setFeedAll(!feedAll)}>{feedAll ? "Show fewer" : `Show ${Math.min(recent.length, FEED_MAX) - FEED_PREVIEW} more`}</button>}
                <span className="grow" />
                <button className="link small" onClick={() => go("applications")}>View all applications →</button>
              </div>
            </section>
          )}
        </div>
        <div className="stack dash-side" style={{ gap: 16, minWidth: 0 }}>
          {!empty && (
            <section className="card card-pad dash-chart">
              <div className="row"><h2 className="h2 grow">Applications</h2><span className="small sub">{range === "today" ? "This week" : (d?.series.length ?? 0) > 31 || range === "90d" || range === "all" ? "Per week" : "Per day"}</span></div>
              <div className="bars" role="img" aria-label={`Applications per ${range === "90d" || range === "all" ? "week" : "day"}`}>
                {d?.series.map((b, i) => (
                  <div key={b.start} className={`bar ${b.start === todayKey ? "now" : ""}`} title={`${b.label}: ${b.count} ${b.count === 1 ? "application" : "applications"}`}>
                    <span className="bar-n">{b.count || ""}</span>
                    <span className="bar-fill" style={{ height: `${(b.count / max) * 100}%` }} />
                    <span className="bar-l">{d.series.length > 8 && i % Math.ceil(d.series.length / 6) !== 0 && i !== d.series.length - 1 ? "" : b.label}</span>
                  </div>
                ))}
              </div>
            </section>
          )}
          {!empty && d && (
            <section className="card card-pad">
              <h2 className="h2" style={{ marginBottom: 12 }}>What came back</h2>
              {[["Applied", d.applied], ["Heard back", d.replied], ["Interviews", d.interviews], ["Offers", d.offers]].map(([l, n], i) => (
                <div key={l} className="funnel-row">
                  <div className="row small"><span className="grow">{l}</span><b>{n}</b>{i > 0 && d.applied > 0 && <span className="sub" style={{ width: 42, textAlign: "right" }}>{Math.round(((n as number) / d.applied) * 100)}%</span>}</div>
                  <div className="funnel-track"><span style={{ width: `${d.applied ? Math.max(2, ((n as number) / d.applied) * 100) : 0}%`, opacity: 1 - i * 0.18 }} /></div>
                </div>
              ))}
              {d.statuses.length > 0 && (
                <>
                  <div className="stackbar" aria-label="Where your applications stand">{d.statuses.map((s) => <span key={s.name} style={{ flex: s.count, background: STATUS_TONE[s.name] ?? "var(--muted)" }} title={`${STATUS_LABEL[s.name] ?? s.name}: ${s.count}`} />)}</div>
                  <div className="legend">{d.statuses.map((s) => <span key={s.name}><i style={{ background: STATUS_TONE[s.name] ?? "var(--muted)" }} />{STATUS_LABEL[s.name] ?? s.name} {s.count}</span>)}</div>
                </>
              )}
            </section>
          )}
          {d && d.applied > 0 && (
            <section className="card card-pad">
              <Collapsible id="dash.breakdown" defaultOpen={false} title="Breakdown" summary={`${d.sources.filter((s) => s.count > 0).length} sources · top ${d.companies[0]?.name ?? ""}`}>
                <div className="cfield-label">How you applied</div>
                {d.sources.filter((s) => s.count > 0).map((s) => <Meter key={s.name} label={SOURCE_LABEL[s.name] ?? s.name} n={s.count} of={d.applied} onClick={() => setSource(s.name as DashSource)} />)}
                <div className="cfield-label" style={{ marginTop: 12 }}>Companies</div>
                {d.companies.slice(0, 5).map((c) => <Meter key={c.name} label={c.name} n={c.count} of={d.companies[0].count} />)}
              </Collapsible>
            </section>
          )}
          {t?.lastScan && (
            <section className="card card-pad row" style={{ gap: 12 }}>
              <span className="need-ico t-gray"><Icon name="search" size={14} /></span>
              <div className="grow" style={{ minWidth: 0 }}><div style={{ fontWeight: 600, fontSize: 13 }}>Last search {ago(t.lastScan.finishedAt)}</div><div className="small sub">{t.lastScan.strong} strong of {t.lastScan.matched.toLocaleString()} that fit · {t.jobsTracked.toLocaleString()} open jobs tracked</div></div>
              <button className="btn btn-sm" disabled={scan?.running} onClick={() => useApp.setState({ searchOpen: true })}>{scan?.running ? <span className="spinner" /> : "Search"}</button>
            </section>
          )}
        </div>
      </div>
    </div>
  );
}

function Tile({ label, value, foot, accent, onClick }: { label: string; value: string | number; foot: React.ReactNode; accent?: boolean; onClick: () => void }) {
  return (
    <button className={`card dash-tile ${accent ? "accent" : ""}`} onClick={onClick}>
      <span className="small sub">{label}</span>
      <span className="v">{value}</span>
      <span className="small sub dash-foot">{foot}</span>
    </button>
  );
}

function Meter({ label, n, of, onClick }: { label: string; n: number; of: number; onClick?: () => void }) {
  const body = (
    <>
      <div className="row small"><span className="grow ellipsis">{label}</span><b>{n}</b></div>
      <div className="funnel-track thin"><span style={{ width: `${of ? (n / of) * 100 : 0}%` }} /></div>
    </>
  );
  return onClick ? <button className="meter meter-btn" onClick={onClick} title={`Show only ${label.toLowerCase()}`}>{body}</button> : <div className="meter">{body}</div>;
}
