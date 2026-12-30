import { useCallback, useEffect, useMemo, useRef, useState, type DragEvent } from "react";
import { api, gmailOn, type AppEvent, type ApplyDraft, type Application, type EmailView, type GmailStatus, type HeldEmail } from "../lib/api";
import { useApp } from "../lib/store";
import { ago } from "../lib/format";
import { openUrl } from "../lib/native";
import { Collapsible, Icon, Logo, type IconName } from "../components/ui";
import { Sheet } from "../components/Sheet";

type Stage = { key: string; label: string; tone: string; icon: IconName };
const STAGES: Stage[] = [
  { key: "applied", label: "Applied", tone: "blue", icon: "check" },
  { key: "assessment", label: "Assessment", tone: "yellow", icon: "edit" },
  { key: "interviewing", label: "Interviewing", tone: "orange", icon: "phone" },
  { key: "offer", label: "Offer", tone: "green", icon: "star" },
  { key: "closed", label: "Closed", tone: "gray", icon: "x" },
];
const stageOf = (status: string) => (status === "rejected" || status === "withdrawn" ? "closed" : status === "interview" ? "interviewing" : status);
const days = (iso: string) => Math.max(0, Math.floor((Date.now() - new Date(iso).getTime()) / 864e5));
const STATUS_LABEL: Record<string, string> = { applied: "Applied", assessment: "Assessment", interviewing: "Interviewing", offer: "Offer", rejected: "Not moving forward", withdrawn: "Withdrew" };

const DRAFT_LABEL: Record<string, string> = { needs_input: "needs your input", needs_login: "sign in needed", waiting_form: "waiting for the form", blocked: "paused", attention: "check the page", stopped: "stopped", review: "you submit", submitted_on_page: "confirm you submitted", checking: "in progress", filling: "in progress", continuing: "in progress" };

export default function ApplicationsView() {
  const { fail, toast, go, openBrowser } = useApp();
  const [rows, setRows] = useState<Application[] | null>(null);
  const [gm, setGm] = useState<GmailStatus | null>(null);
  const [sel, setSel] = useState<string | null>(null);
  const [view, setView] = useState<"board" | "list">(() => (localStorage.getItem("apps.view") as "board" | "list") || "board");
  const [syncing, setSyncing] = useState(false);
  const [gmailSheet, setGmailSheet] = useState(false);
  const [review, setReview] = useState(false);
  const [adding, setAdding] = useState(false);
  const [q, setQ] = useState("");
  const [needsAll, setNeedsAll] = useState(false);
  const [drafts, setDrafts] = useState<ApplyDraft[]>([]);
  const [accounts, setAccounts] = useState<string[]>([]);
  useEffect(() => { void api.googleAccounts().then((a) => setAccounts(a.map((x) => x.email))).catch(() => setAccounts([])); }, [gmailSheet]);
  const load = useCallback(() => Promise.all([api.applications().then(setRows), api.gmailStatus().then(setGm), api.applyDrafts().then(setDrafts)]).catch(fail), [fail]);
  const appsRev = useApp((s) => s.appsRev);
  useEffect(() => { void load(); }, [load, appsRev]);
  // Opened from a job's "Applied" button: show that application's timeline.
  const jobFocus = useApp((s) => s.jobFocus);
  useEffect(() => {
    if (!jobFocus || !rows) return;
    const a = rows.find((x) => x.jobId === jobFocus);
    if (a) setSel(a.id);
    useApp.setState({ jobFocus: null });
  }, [jobFocus, rows]);
  useEffect(() => { try { localStorage.setItem("apps.view", view); } catch { /* storage unavailable */ } }, [view]);

  const setStatus = async (a: Application, status: string) => {
    if (a.status === status) return;
    setRows((r) => r?.map((x) => (x.id === a.id ? { ...x, status, stageAt: new Date().toISOString() } : x)) ?? r);
    try { await api.setApplication(a.jobId, status); toast(`${a.company}: ${STATUS_LABEL[status] ?? status}`); useApp.getState().bumpApps(); } catch (e) { fail(e); void load(); }
  };
  const sync = async () => {
    setSyncing(true);
    try {
      const r = await api.gmailSync();
      toast(r.checked ? `Read ${r.checked} new job ${r.checked === 1 ? "email" : "emails"}: ${r.updated} updated${r.added ? `, ${r.added} added` : ""}${r.held ? `, ${r.held} need a look` : ""}` : "No new job emails");
      useApp.getState().bumpApps();
    } catch (e) { fail(e); } finally { setSyncing(false); }
  };

  const ql = q.trim().toLowerCase();
  const list = (rows ?? []).filter((a) => !ql || `${a.company} ${a.title}`.toLowerCase().includes(ql));
  const by = (k: string) => list.filter((a) => stageOf(a.status) === k);
  const all = rows ?? [];
  const replied = all.filter((a) => a.status !== "applied" && a.status !== "withdrawn").length;
  const active = all.filter((a) => !["rejected", "withdrawn"].includes(a.status)).length;
  const selected = all.find((a) => a.id === sel) ?? null;

  // What needs the user now, most urgent first.
  const needs = useMemo(() => {
    const out: { key: string; tone: string; icon: IconName; title: string; note: string; act: () => void; cta: string }[] = [];
    // Applications Career Agent is filling but you haven't submitted: drafts, not applications.
    for (const d of drafts) out.push({ key: "d" + d.id, tone: d.status === "review" ? "green" : "orange", icon: d.status === "review" ? "check" : "edit", title: d.status === "review" ? `${d.company}: ready for your review` : `Finish ${d.company}'s application`, note: [d.title, d.stepNo ? `Step ${d.stepNo}${d.stepTitle ? ` · ${d.stepTitle}` : ""}` : "", DRAFT_LABEL[d.status] ?? ""].filter(Boolean).join(" · "), act: () => openBrowser(d.jobId, false), cta: d.status === "review" ? "Review" : "Resume" });
    if (gm?.held) out.push({ key: "held", tone: "orange", icon: "mail", title: `${gm.held} ${gm.held === 1 ? "email needs" : "emails need"} a look`, note: "Not clear enough to file on its own", act: () => setReview(true), cta: "Review" });
    for (const a of all.filter((x) => x.status === "offer")) out.push({ key: "o" + a.id, tone: "green", icon: "star", title: `Offer from ${a.company}`, note: a.title, act: () => setSel(a.id), cta: "Open" });
    for (const a of all.filter((x) => x.status === "interviewing" && days(x.stageAt) <= 4)) out.push({ key: "i" + a.id, tone: "orange", icon: "phone", title: `Reply to ${a.company}`, note: `Interview invite ${ago(a.stageAt)}`, act: () => setSel(a.id), cta: "Open" });
    for (const a of all.filter((x) => x.status === "assessment")) out.push({ key: "a" + a.id, tone: "yellow", icon: "edit", title: `Finish ${a.company}'s assessment`, note: `Sent ${ago(a.stageAt)}`, act: () => setSel(a.id), cta: "Open" });
    for (const a of all.filter((x) => x.status === "applied" && days(x.stageAt) >= 14)) out.push({ key: "s" + a.id, tone: "gray", icon: "clock", title: `No reply from ${a.company}`, note: `${days(a.stageAt)} days since you applied`, act: () => setSel(a.id), cta: "Open" });
    return out.slice(0, 8);
  }, [all, gm, drafts, openBrowser]);

  return (
    <div className="page enter tracker" style={{ maxWidth: "none" }}>
      <div className="page-head" style={{ alignItems: "flex-start" }}>
        <div className="grow">
          <h1 className="h1">Applications</h1>
          <p className="sub" style={{ marginTop: 6 }}>{rows ? `${active} active · ${all.length} total` : "Loading"}</p>
        </div>
        <GmailChip gm={gm} accounts={accounts} syncing={syncing} onSync={sync} onSetup={() => setGmailSheet(true)} />
        <button className="btn" onClick={() => setAdding(true)}><Icon name="plus" size={14} />Add</button>
      </div>

      {rows && all.length > 0 && (
        <section className="tk-stats" aria-label="Summary">
          <Stat label="Active" value={active} />
          <Stat label="Reply rate" value={all.length ? `${Math.round((replied / all.length) * 100)}%` : "—"} note={`${replied} of ${all.length} heard back`} />
          <Stat label="Interviews" value={all.filter((a) => a.status === "interviewing").length} />
          <Stat label="Offers" value={all.filter((a) => a.status === "offer").length} />
          <div className="tk-pipe" aria-label="Pipeline">
            {STAGES.map((s) => { const n = all.filter((a) => stageOf(a.status) === s.key).length; return n ? <div key={s.key} className={`tk-pipe-seg t-${s.tone}`} style={{ flex: n }} title={`${s.label}: ${n}`}><span>{n}</span></div> : null; })}
          </div>
        </section>
      )}

      {needs.length > 0 && (
        <Collapsible id="apps.needs" className="tk-needs" title={<>Needs you <span className="count-pill">{needs.length}</span></>}
          summary={needs.map((n) => n.title).join(" · ")}
          actions={needs.length > 2 && <button className="link small" aria-expanded={needsAll} onClick={() => setNeedsAll(!needsAll)}>{needsAll ? "Show fewer" : `Show all ${needs.length}`}</button>}>
          <div className="tk-needs-row">
            {(needsAll ? needs : needs.slice(0, 2)).map((n) => (
              <button key={n.key} className={`tk-need t-${n.tone}`} onClick={n.act}>
                <span className="tk-need-icon"><Icon name={n.icon} size={14} /></span>
                <span className="grow stack" style={{ gap: 1, minWidth: 0, textAlign: "left" }}><b className="ellipsis">{n.title}</b><span className="small sub ellipsis">{n.note}</span></span>
                <span className="tk-need-cta">{n.cta}<Icon name="forward" size={12} /></span>
              </button>
            ))}
          </div>
        </Collapsible>
      )}

      {rows && all.length === 0 ? (
        <section className="tk-empty">
          <div className="tk-empty-art" aria-hidden><span /><span /><span /></div>
          <h2>Track every application in one place</h2>
          <p className="sub">Applications you send from Career Agent land here. Connect Gmail and confirmations, assessments, interview invites and rejections move each one along by themselves, read on this computer.</p>
          <div className="row" style={{ gap: 8, justifyContent: "center" }}>
            {!gmailOn(gm) && <button className="btn btn-primary" onClick={() => setGmailSheet(true)}><Icon name="mail" size={14} />Connect Gmail</button>}
            <button className="btn" onClick={() => go("jobs")}>Find jobs</button>
            <button className="btn btn-quiet" onClick={() => setAdding(true)}>Add one by hand</button>
          </div>
        </section>
      ) : (
        <div className="tk-work">
          <div className="row tk-toolbar">
            <div className="row" style={{ position: "relative", width: 260, maxWidth: "100%", flexShrink: 1 }}>
              <span style={{ position: "absolute", left: 10, color: "var(--muted)", display: "flex" }}><Icon name="search" size={14} /></span>
              <input className="input" style={{ paddingLeft: 30, height: 34 }} placeholder="Find a company or role" value={q} onChange={(e) => setQ(e.target.value)} aria-label="Find an application" />
            </div>
            <span className="grow" />
            <div className="seg" role="radiogroup" aria-label="View">
              <button role="radio" aria-checked={view === "board"} onClick={() => setView("board")}><Icon name="grid" size={14} />Board</button>
              <button role="radio" aria-checked={view === "list"} onClick={() => setView("list")}><Icon name="list" size={14} />List</button>
            </div>
          </div>
          {view === "board" ? (
            <Board stages={STAGES} by={by} onOpen={setSel} onMove={setStatus} selected={sel} />
          ) : (
            <section className="card tk-list">
              {list.map((a) => <ListRow key={a.id} a={a} onOpen={() => setSel(a.id)} selected={a.id === sel} />)}
              {list.length === 0 && <p className="sub" style={{ padding: 20 }}>Nothing matches “{q}”.</p>}
            </section>
          )}
        </div>
      )}

      {selected && <Detail key={selected.id} a={selected} onClose={() => setSel(null)} onStatus={(s) => void setStatus(selected, s)} onChanged={load} />}
      {gmailSheet && <GmailSheet gm={gm} onClose={() => { setGmailSheet(false); void load(); }} onSynced={load} />}
      {review && <ReviewSheet unclear={gm?.unclear ?? "ask"} onClose={() => { setReview(false); void load(); }} />}
      {adding && <AddSheet onClose={(added) => { setAdding(false); if (added) useApp.getState().bumpApps(); }} />}
    </div>
  );
}

function Stat({ label, value, note }: { label: string; value: number | string; note?: string }) {
  return <div className="tk-stat"><div className="tk-stat-v num">{value}</div><div className="small sub">{label}</div>{note && <div className="tk-stat-n">{note}</div>}</div>;
}

function GmailChip({ gm, accounts, syncing, onSync, onSetup }: { gm: GmailStatus | null; accounts: string[]; syncing: boolean; onSync: () => void; onSetup: () => void }) {
  if (!gm) return null;
  if (gm.state === "reconnect") return <button className="btn gmail-chip off" onClick={onSetup}><span className="gmail-dot half" />Reconnect Gmail</button>;
  if (gm.state === "on") return (
    <div className="gmail-chip">
      <span className="gmail-dot" />
      <button className="link ellipsis" style={{ maxWidth: 220 }} onClick={onSetup} title="Accounts and email reading">{gm.email || "Gmail"}</button>
      <span className="small sub">{gm.lastError ? "last sync failed: open Gmail" : gm.lastSync ? `checked ${ago(gm.lastSync)}` : "not checked yet"}</span>
      <button className="btn btn-sm" disabled={syncing} onClick={onSync}>{syncing ? <span className="spinner" /> : <Icon name="refresh" size={13} />}{syncing ? "Checking…" : "Check email"}</button>
    </div>
  );
  if (accounts.length) return (
    <button className="gmail-chip gmail-chip-half" onClick={onSetup} title="Signed in to Google in Career Agent's browser. Email reading isn't on yet.">
      <span className="gmail-dot half" />
      <span className="ellipsis" style={{ maxWidth: 220, fontWeight: 600 }}>{accounts[0] || "Signed in to Google"}{accounts.length > 1 ? ` +${accounts.length - 1}` : ""}</span>
      <span className="small sub">Email reading off</span>
      <span className="btn btn-sm btn-soft">Turn on</span>
    </button>
  );
  return <button className="btn gmail-chip off" onClick={onSetup}><Icon name="mail" size={14} />Connect Gmail</button>;
}

function Board({ stages, by, onOpen, onMove, selected }: { stages: Stage[]; by: (k: string) => Application[]; onOpen: (id: string) => void; onMove: (a: Application, status: string) => void; selected: string | null }) {
  const [over, setOver] = useState<string | null>(null);
  const [drag, setDrag] = useState<Application | null>(null);
  const drop = (e: DragEvent, s: Stage) => {
    e.preventDefault();
    setOver(null);
    if (drag) onMove(drag, s.key === "closed" ? "rejected" : s.key);
    setDrag(null);
  };
  const ref = useRef<HTMLDivElement>(null);
  const [edge, setEdge] = useState({ l: false, r: false });
  const measure = useCallback(() => { const el = ref.current; if (el) setEdge({ l: el.scrollLeft > 2, r: el.scrollLeft + el.clientWidth < el.scrollWidth - 2 }); }, []);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [measure]);
  // One column per press, so every stage can be reached by button or keyboard when the board is wider than the screen.
  const step = (dir: number) => { const el = ref.current; if (!el) return; const col = el.querySelector<HTMLElement>(".tk-col"); el.scrollBy({ left: dir * ((col?.offsetWidth ?? 240) + 10), behavior: "smooth" }); };
  return (
    <div className="tk-board-wrap">
      {edge.l && <button className="tk-nav l" aria-label="Show earlier stages" onClick={() => step(-1)}><Icon name="back" size={16} /></button>}
      {edge.r && <button className="tk-nav r" aria-label="Show later stages" onClick={() => step(1)}><Icon name="forward" size={16} /></button>}
    <div className="tk-board" ref={ref} onScroll={measure} tabIndex={-1} aria-label="Application stages">
      {stages.map((s) => {
        const items = by(s.key);
        return (
          <section key={s.key} className={`tk-col t-${s.tone} ${over === s.key ? "over" : ""}`} onDragOver={(e) => { e.preventDefault(); setOver(s.key); }} onDragLeave={() => setOver((o) => (o === s.key ? null : o))} onDrop={(e) => drop(e, s)} aria-label={s.label}>
            <header className="tk-col-head"><span className="tk-col-dot" />{s.label}<span className="tk-col-n">{items.length}</span></header>
            <div className="tk-col-body">
              {items.map((a) => (
                <article key={a.id} className={`tk-card ${selected === a.id ? "sel" : ""}`} draggable onDragStart={() => setDrag(a)} onDragEnd={() => { setDrag(null); setOver(null); }} onClick={() => onOpen(a.id)} tabIndex={0} onFocus={(e) => e.currentTarget.scrollIntoView({ block: "nearest", inline: "nearest" })} onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); onOpen(a.id); } }}>
                  <div className="row" style={{ gap: 10, alignItems: "flex-start" }}>
                    <Logo name={a.company} />
                    <div className="grow" style={{ minWidth: 0 }}>
                      <div className="tk-card-title">{a.title}</div>
                      <div className="small sub ellipsis">{a.company}{a.location ? ` · ${a.location}` : ""}</div>
                    </div>
                  </div>
                  <div className="tk-card-foot">
                    {a.status === "rejected" || a.status === "withdrawn" ? <span className="tk-pill">{STATUS_LABEL[a.status]}</span> : <span className="tk-age" title={`In this stage since ${new Date(a.stageAt).toLocaleDateString()}`}>Day {days(a.stageAt) + 1}</span>}
                    {a.lastEvent && a.lastEvent !== STATUS_LABEL[a.status] && <span className="tk-last ellipsis">{a.emails > 0 && <Icon name="mail" size={11} />}{a.lastEvent}</span>}
                  </div>
                </article>
              ))}
              {items.length === 0 && <div className="tk-col-empty">{over === s.key ? "Drop here" : s.key === "offer" ? "Your offers land here" : "Nothing here yet"}</div>}
            </div>
          </section>
        );
      })}
    </div>
    </div>
  );
}

function Steps({ status }: { status: string }) {
  const order = ["applied", "assessment", "interviewing", "offer"];
  const at = order.indexOf(stageOf(status));
  const closed = status === "rejected" || status === "withdrawn";
  return <span className="tk-steps" aria-label={STATUS_LABEL[status]}>{order.map((k, i) => <i key={k} className={closed ? "x" : i <= at ? "on" : ""} />)}</span>;
}

function ListRow({ a, onOpen, selected }: { a: Application; onOpen: () => void; selected: boolean }) {
  return (
    <button className={`tk-row ${selected ? "sel" : ""}`} onClick={onOpen}>
      <Logo name={a.company} />
      <span className="grow stack" style={{ gap: 1, minWidth: 0, textAlign: "left" }}><b className="ellipsis">{a.title}</b><span className="small sub ellipsis">{a.company}{a.location ? ` · ${a.location}` : ""}</span></span>
      <Steps status={a.status} />
      <span className="tk-row-status">{STATUS_LABEL[a.status] ?? a.status}</span>
      <span className="small sub tk-row-when">{a.lastEventAt ? ago(a.lastEventAt) : ago(a.updatedAt)}</span>
    </button>
  );
}

const EVENT_ICON: Record<string, IconName> = { applied: "check", assessment: "edit", interviewing: "phone", offer: "star", rejected: "x", withdrawn: "back" };

function Detail({ a, onClose, onStatus, onChanged }: { a: Application; onClose: () => void; onStatus: (s: string) => void; onChanged: () => void }) {
  const { fail } = useApp();
  const [events, setEvents] = useState<AppEvent[] | null>(null);
  const [note, setNote] = useState(a.notes);
  const [email, setEmail] = useState<EmailView | null>(null);
  useEffect(() => { setNote(a.notes); void api.appEvents(a.id).then(setEvents).catch(fail); }, [a.id, a.status, a.notes, fail]);
  useEffect(() => { const k = (e: KeyboardEvent) => e.key === "Escape" && !email && onClose(); window.addEventListener("keydown", k); return () => window.removeEventListener("keydown", k); }, [onClose, email]);
  // The card or row that opened the details gets focus back when they close.
  const box = useRef<HTMLElement>(null);
  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    box.current?.querySelector<HTMLElement>("button")?.focus({ preventScroll: true });
    return () => { if (opener?.isConnected && !opener.closest(".tk-drawer")) opener.focus({ preventScroll: true }); };
  }, []);
  const saveNote = async () => { if (note !== a.notes) { try { await api.appNote(a.id, note); onChanged(); } catch (e) { fail(e); } } };
  const sourceLabel = (s: string) => (s === "email" ? "From Gmail" : s === "ai" ? "Read by AI" : s === "user" ? "You" : "Career Agent");
  return (
    <aside ref={box} className="tk-drawer" aria-label={`${a.company} application`}>
      <header className="tk-drawer-head">
        <Logo name={a.company} />
        <div className="grow" style={{ minWidth: 0 }}>
          <div className="small sub">{a.company}{a.source === "email" ? " · found in Gmail" : a.source === "manual" ? " · added by you" : ""}</div>
          <h2 className="ellipsis" title={a.title}>{a.title}</h2>
        </div>
        <button className="btn btn-icon btn-quiet" aria-label="Close" onClick={onClose}><Icon name="x" size={16} /></button>
      </header>
      <div className="pane grow tk-drawer-body">
        <div className="tk-stepper">
          {["applied", "assessment", "interviewing", "offer"].map((k, i) => {
            const at = ["applied", "assessment", "interviewing", "offer"].indexOf(stageOf(a.status));
            const closed = a.status === "rejected" || a.status === "withdrawn";
            return (
              <button key={k} className={`tk-step ${!closed && i <= at ? "on" : ""} ${!closed && i === at ? "cur" : ""}`} onClick={() => onStatus(k)} title={`Move to ${STATUS_LABEL[k]}`}>
                <span className="tk-step-dot">{!closed && i < at ? <Icon name="check" size={11} stroke={3} /> : i + 1}</span>{STATUS_LABEL[k]}
              </button>
            );
          })}
        </div>
        <div className="row" style={{ gap: 6, flexWrap: "wrap" }}>
          {a.status === "rejected" || a.status === "withdrawn"
            ? <><span className="tk-closed">{STATUS_LABEL[a.status]}</span><button className="btn btn-sm btn-quiet" onClick={() => onStatus("applied")}>Reopen</button></>
            : <><button className="btn btn-sm btn-quiet" onClick={() => onStatus("rejected")}>Mark not moving forward</button><button className="btn btn-sm btn-quiet" onClick={() => onStatus("withdrawn")}>I withdrew</button></>}
          <span className="grow" />
          {a.canUndo && <button className="btn btn-sm btn-quiet" title="Marked Applied by mistake? This removes it and puts the job back" onClick={() => void useApp.getState().undoApplied(a.jobId).then(onClose)}><Icon name="back" size={13} />Undo applied</button>}
          {a.url && <button className="btn btn-sm" onClick={() => void openUrl(a.url)}><Icon name="external" size={13} />Posting</button>}
        </div>

        <h3 className="tk-h">Timeline</h3>
        <ol className="tk-timeline">
          {events?.map((e) => (
            <li key={e.id} className={`k-${e.kind}`}>
              <span className="tk-tl-dot"><Icon name={EVENT_ICON[e.kind] ?? "check"} size={11} stroke={2.4} /></span>
              <div className="grow" style={{ minWidth: 0 }}>
                <div className="row" style={{ gap: 8 }}><b>{e.title}</b><span className="small sub">{new Date(e.at).toLocaleDateString(undefined, { month: "short", day: "numeric" })}</span></div>
                {e.detail && <div className="small sub ellipsis" title={e.detail}>{e.detail}</div>}
                <div className="row" style={{ gap: 8, marginTop: 2 }}>
                  <span className="tk-src">{sourceLabel(e.source)}</span>
                  {e.emailId && <button className="link small" onClick={() => void api.emailGet(e.emailId!).then(setEmail).catch(fail)}>View email</button>}
                </div>
              </div>
            </li>
          ))}
          {events && events.length === 0 && <li className="small sub">No activity yet.</li>}
        </ol>

        <h3 className="tk-h">Notes</h3>
        <textarea className="input" rows={4} placeholder="Recruiter name, interview prep, salary talk…" value={note} onChange={(e) => setNote(e.target.value)} onBlur={() => void saveNote()} />
        <div className="small sub" style={{ marginTop: 4 }}>Saved on this computer when you click away.</div>
      </div>
      {email && <EmailSheet email={email} onClose={() => setEmail(null)} />}
    </aside>
  );
}

function EmailSheet({ email, onClose }: { email: EmailView; onClose: () => void }) {
  return (
    <Sheet title="Email" onCancel={onClose} cancelLabel="Close" width={640}>
      <div className="stack" style={{ gap: 4, paddingBottom: 12, borderBottom: "1px solid var(--line-soft)", marginBottom: 12 }}>
        <h2 style={{ margin: 0, fontSize: 17 }}>{email.subject}</h2>
        <div className="small sub">{email.fromName} &lt;{email.fromAddr}&gt; · {new Date(email.receivedAt).toLocaleString()}</div>
      </div>
      <div className="email-body selectable">{email.body}</div>
      <div style={{ marginTop: 12 }}><button className="btn btn-sm" onClick={() => void openUrl(`https://mail.google.com/mail/u/0/#all/${email.threadId}`)}><Icon name="external" size={13} />Open in Gmail</button></div>
    </Sheet>
  );
}

/** Emails the rules couldn't file. Nothing is sent to the AI unless the user presses Ask AI. */
function ReviewSheet({ unclear, onClose }: { unclear: string; onClose: () => void }) {
  const { fail, toast } = useApp();
  const [items, setItems] = useState<HeldEmail[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [company, setCompany] = useState<Record<string, string>>({});
  const [pickApp, setPickApp] = useState<Record<string, string>>({});
  const [open, setOpen] = useState<EmailView | null>(null);
  const load = () => api.emailsHeld().then(setItems).catch(fail);
  useEffect(() => { void load(); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const decide = async (h: HeldEmail, kind: string) => {
    setBusy(h.id);
    if (kind !== "not_job" && h.choices.length > 1 && !pickApp[h.id]) { fail(new Error("Choose which application this email is about.")); setBusy(null); return; }
    try { await api.emailDecide(h.id, kind, company[h.id] || h.company || undefined, pickApp[h.id] || undefined); await load(); } catch (e) { fail(e); } finally { setBusy(null); }
  };
  const ask = async (ids: string[]) => {
    setBusy(ids.length > 1 ? "all" : ids[0]);
    try { const n = await api.emailAskAi(ids); toast(n ? `AI filed ${n} ${n === 1 ? "email" : "emails"}` : "The AI couldn't tell either. Choose below."); await load(); } catch (e) { fail(e); } finally { setBusy(null); }
  };
  const aiOk = unclear !== "never";
  const CHOICES: [string, string][] = [["applied", "Applied"], ["assessment", "Assessment"], ["interviewing", "Interview"], ["offer", "Offer"], ["rejected", "Rejected"], ["not_job", "Not about an application"]];
  return (
    <Sheet title="Emails that need a look" onCancel={onClose} cancelLabel="Done" width={680}>
      <div className="review-intro">
        <Icon name="lock" size={14} />
        <span>{aiOk ? "These were read on your computer but weren't clear enough to file. Pick what each one means, or ask the AI. Only the subject and first 1,200 characters are sent, with your name, email and phone removed." : "Sending emails to the AI is off. Pick what each one means."}</span>
      </div>
      {aiOk && items && items.length > 1 && <button className="btn btn-sm" disabled={!!busy} onClick={() => void ask(items.map((i) => i.id))}>{busy === "all" ? <span className="spinner" /> : <Icon name="spark" size={13} />}Ask AI about all {items.length}</button>}
      <div className="stack" style={{ gap: 10, marginTop: 12 }}>
        {items?.map((h) => (
          <article key={h.id} className="review-card">
            <div className="row" style={{ gap: 8 }}>
              <b className="grow ellipsis">{h.subject || "(no subject)"}</b>
              <span className="small sub">{ago(h.receivedAt)}</span>
            </div>
            <div className="small sub">{h.fromName || h.fromAddr} · {h.fromAddr}</div>
            <p className="review-snippet">{h.snippet}</p>
            {h.aiNote && <div className="small" style={{ color: "var(--accent-text)" }}><Icon name="spark" size={12} /> {h.aiNote}</div>}
            {h.holdReason && <div className="small" style={{ color: "var(--warn-text, var(--accent-text))" }}><Icon name="alert" size={12} /> {h.holdReason}</div>}
            {h.choices.length > 1 && (
              <select className="input" style={{ height: 30, fontSize: 13, maxWidth: 420 }} value={pickApp[h.id] ?? ""} onChange={(e) => setPickApp({ ...pickApp, [h.id]: e.target.value })} aria-label="Which application">
                <option value="">Which application is this about?</option>
                {h.choices.map((c) => <option key={c.id} value={c.id}>{c.title} · {c.status}</option>)}
              </select>
            )}
            <div className="row wrap" style={{ gap: 6, alignItems: "center" }}>
              <input className="input" style={{ width: 170, height: 30, fontSize: 13 }} placeholder="Company" value={company[h.id] ?? h.company ?? ""} onChange={(e) => setCompany({ ...company, [h.id]: e.target.value })} aria-label="Company" />
              {CHOICES.map(([k, l]) => <button key={k} className="chip-btn" disabled={busy === h.id} onClick={() => void decide(h, k)}>{l}</button>)}
            </div>
            <div className="row" style={{ gap: 10 }}>
              <button className="link small" onClick={() => void api.emailGet(h.id).then(setOpen).catch(fail)}>Read the email</button>
              {aiOk && <button className="link small" disabled={!!busy} onClick={() => void ask([h.id])}>{busy === h.id ? "Asking…" : "Ask AI"}</button>}
            </div>
          </article>
        ))}
        {items && items.length === 0 && <div className="tk-col-empty" style={{ padding: 24 }}>All caught up. Nothing waiting.</div>}
      </div>
      {open && <EmailSheet email={open} onClose={() => setOpen(null)} />}
    </Sheet>
  );
}

/** Connect Gmail with the user's own Google client. Read-only. */
const GOOGLE_SIGN_IN = "https://accounts.google.com/ServiceLogin?continue=" + encodeURIComponent("https://myaccount.google.com/");
const GOOGLE_ADD = "https://accounts.google.com/AddSession?continue=" + encodeURIComponent("https://myaccount.google.com/");
const GOOGLE_SIGN_OUT = "https://accounts.google.com/Logout";

function GmailSheet({ gm, onClose, onSynced }: { gm: GmailStatus | null; onClose: () => void; onSynced: () => void }) {
  const { fail, toast, update, gmailBusy, connectGmail, openBrowser } = useApp();
  const [busy, setBusy] = useState<string | null>(null);
  const [st, setSt] = useState(gm);
  const [accounts, setAccounts] = useState<string[] | null>(null);
  const [hint, setHint] = useState<string>("");
  const [confirmRevoke, setConfirmRevoke] = useState(false);
  const refresh = () => api.gmailStatus().then(setSt);
  const checkGoogle = () => api.googleAccounts().then((a) => { const list = a.map((x) => x.email).filter(Boolean); setAccounts(list); setHint((h) => h || list[0] || ""); }).catch(() => setAccounts([]));
  const goGoogle = (url: string) => { onClose(); openBrowser(null, false, url); };
  useEffect(() => { void checkGoogle(); }, []);
  useEffect(() => { if (!gmailBusy) { void refresh(); onSynced(); } }, [gmailBusy]); // eslint-disable-line react-hooks/exhaustive-deps
  const connect = (h?: string) => void connectGmail(h || undefined);
  const cancel = () => void api.gmailCancel().catch(() => {});
  const switchAccount = async () => { setConfirmRevoke(false); try { await api.gmailDisconnect(); await refresh(); connect(""); } catch (e) { fail(e); } };
  const disconnect = async () => { setConfirmRevoke(false); try { await api.gmailDisconnect(); await refresh(); toast("Email reading turned off and access revoked at Google"); useApp.getState().bumpApps(); } catch (e) { fail(e); } };
  const sync = () => { setBusy("sync"); void api.gmailSync().then(() => { onSynced(); useApp.getState().bumpApps(); }).catch(fail).finally(() => { setBusy(null); void refresh(); }); };
  const pickClientFile = () => {
    const input = document.createElement("input");
    input.type = "file"; input.accept = "application/json,.json";
    input.onchange = async () => {
      const f = input.files?.[0];
      if (!f) return;
      setBusy("client");
      try { await api.gmailSetClient(await f.text()); await refresh(); toast("Using your own Google client"); } catch (e) { fail(e); } finally { setBusy(null); }
    };
    input.click();
  };
  const useBuiltIn = async () => { setBusy("client"); try { await api.gmailClearClient(); await refresh(); toast("Using Career Agent's Google client"); } catch (e) { fail(e); } finally { setBusy(null); } };
  const signInGoogle = () => goGoogle(GOOGLE_SIGN_IN);
  const unclear = st?.unclear ?? "ask";
  const anyBusy = !!busy || !!gmailBusy;
  const waiting = gmailBusy === "connect";
  const state = st?.state ?? "off";
  const reading = gmailOn(st) ? (st?.email || "").toLowerCase() : "";

  const googleRow = (
    <section className="acct-card">
      <div className="acct-head"><b>Google accounts in Career Agent's browser</b><span className="small sub">For “Sign in with Google” on career sites</span></div>
      {accounts == null ? <div className="small sub row" style={{ gap: 6, padding: "8px 0" }}><span className="spinner" />Checking…</div>
        : accounts.length === 0 ? <div className="small sub" style={{ padding: "6px 0 2px" }}>Not signed in. Signing in here makes career sites that offer “Sign in with Google” one click while you apply. Passkeys don't work in this browser: choose <b>Try another way → Enter your password</b>.</div>
        : <ul className="acct-list">{accounts.map((e) => (
            <li key={e || "signed-in"}><span className="acct-avatar">{e ? e[0].toUpperCase() : "G"}</span><span className="grow ellipsis">{e || "Signed in to Google"}</span>{reading && reading === e ? <span className="tag tag-green">Reads job emails</span> : <span className="small sub">Signed in</span>}</li>
          ))}</ul>}
      <div className="row" style={{ gap: 8, marginTop: 8 }}>
        {accounts?.length ? <button className="btn btn-sm" onClick={() => goGoogle(GOOGLE_ADD)}><Icon name="plus" size={13} />Add another account</button> : <button className="btn btn-sm btn-primary" onClick={signInGoogle}><Icon name="lock" size={13} />Sign in to Google</button>}
        <span className="grow" />
        {!!accounts?.length && <button className="btn btn-sm btn-quiet" title="Signs every Google account out of Career Agent's browser. Email reading is separate and stays as it is." onClick={() => goGoogle(GOOGLE_SIGN_OUT)}>Sign out here</button>}
        <button className="btn btn-sm btn-quiet" aria-label="Check again" title="Check again" onClick={() => { setAccounts(null); void checkGoogle(); }}><Icon name="refresh" size={13} /></button>
      </div>
    </section>
  );

  const promise = (
    <ul className="gm-promise">
      <li><Icon name="check" size={14} /><span><b>Only job emails.</b> Application confirmations, assessments, interviews, offers and rejections. Nothing else in your inbox is opened.</span></li>
      <li><Icon name="check" size={14} /><span><b>Read-only.</b> Career Agent can't send, delete, label or change anything.</span></li>
      <li><Icon name="check" size={14} /><span><b>Straight to this computer.</b> No Career Agent server. Nothing goes to the AI unless you press Ask AI.</span></li>
      <li><Icon name="check" size={14} /><span><b>Yours to stop.</b> Turn it off here and access is revoked at Google too.</span></li>
    </ul>
  );

  const readingCard = waiting ? (
    <section className="acct-card gm-wait">
      <div className="row" style={{ gap: 12, alignItems: "flex-start" }}>
        <span className="spinner" style={{ marginTop: 3 }} />
        <div className="grow">
          <b>Finish in your browser</b>
          <ol className="gm-steps small">
            <li>Choose your Gmail account.</li>
            {st?.unverified && <li>If Google says it hasn't verified Career Agent yet, choose <b>Advanced</b>, then <b>Go to Career Agent</b>.</li>}
            <li>Leave <b>“View your email messages and settings”</b> ticked and press <b>Continue</b>.</li>
            <li>Come back here. It finishes by itself.</li>
          </ol>
        </div>
      </div>
      <div className="row" style={{ gap: 8, marginTop: 10 }}><span className="grow" /><button className="btn btn-sm" onClick={cancel}>Cancel</button></div>
    </section>
  ) : gmailBusy === "sync" ? (
    <section className="acct-card on"><div className="row" style={{ gap: 10 }}><span className="spinner" /><b>Connected. Reading your job emails…</b></div></section>
  ) : state === "on" || state === "reconnect" ? (
    <section className={`acct-card ${state === "on" ? "on" : ""}`}>
      <div className="acct-head"><b>Job email reading</b>{state === "on" ? <span className="tag tag-green"><span className="gmail-dot" style={{ marginRight: 6 }} />On</span> : <span className="tag tag-yellow">Needs you</span>}</div>
      {state === "reconnect" && (
        <div className="banner banner-yellow small stack" style={{ gap: 8, alignItems: "stretch", margin: "6px 0" }}>
          <span>Google stopped Career Agent's access. This happens if access was removed in your Google account, your password changed, or Google expired it. Reconnect to keep applications up to date.</span>
          <div><button className="btn btn-sm btn-primary" disabled={anyBusy} onClick={() => connect(st?.email)}>Reconnect {st?.email}</button></div>
        </div>
      )}
      <div className="row" style={{ gap: 10, padding: "6px 0" }}>
        <span className="acct-avatar">{(st?.email || "G")[0].toUpperCase()}</span>
        <div className="grow" style={{ minWidth: 0 }}>
          <div className="ellipsis" style={{ fontWeight: 600 }}>{st?.email}</div>
          <div className="small sub">{st?.lastSync ? `Checked ${ago(st.lastSync)}` : "Not checked yet"}{st?.read ? ` · ${st.read} job emails read` : ""}{st?.state === "on" ? " · checks every 15 minutes" : ""}</div>
          {st?.lastError && <div className="small" style={{ color: "var(--danger, #c0392b)" }}>Last sync failed{st.lastAttempt ? ` ${ago(st.lastAttempt)}` : ""}: {st.lastError}</div>}
        </div>
        {state === "on" && <button className="btn btn-sm btn-primary" disabled={anyBusy} onClick={sync}>{busy === "sync" ? <><span className="spinner" />Checking…</> : <><Icon name="refresh" size={13} />Check now</>}</button>}
      </div>
      {confirmRevoke ? (
        <div className="banner banner-yellow small stack" style={{ gap: 8, alignItems: "stretch" }}>
          <span>Turn off email reading and revoke Career Agent's access at Google? Applications and emails already read stay on this computer.</span>
          <div className="row" style={{ gap: 8 }}><button className="btn btn-sm btn-danger" onClick={() => void disconnect()}>Turn off and revoke</button><button className="btn btn-sm" onClick={() => setConfirmRevoke(false)}>Cancel</button></div>
        </div>
      ) : (
        <div className="row" style={{ gap: 8 }}>
          <button className="btn btn-sm" disabled={anyBusy} onClick={() => void switchAccount()}>Use a different account</button>
          <span className="grow" />
          <button className="btn btn-sm btn-quiet" onClick={() => setConfirmRevoke(true)}>Turn off</button>
        </div>
      )}
    </section>
  ) : state === "setup" ? (
    <section className="acct-card">
      <div className="acct-head"><b>Job email reading</b><span className="tag">Not available</span></div>
      <p className="small sub" style={{ margin: "6px 0 0" }}>This build of Career Agent doesn't include a Google client. You can use your own under Advanced below.</p>
    </section>
  ) : (
    <section className="acct-card">
      <div className="acct-head"><b>Job email reading</b><span className="tag">Off</span></div>
      {promise}
      {!!accounts?.length && (
        <div className="gm-pick">
          <div className="small sub" style={{ marginBottom: 6 }}>Which inbox?</div>
          <div className="seg seg-wrap" role="radiogroup" aria-label="Gmail account">
            {accounts.map((e) => <button key={e} role="radio" aria-checked={hint === e} onClick={() => setHint(e)}>{e}</button>)}
            <button role="radio" aria-checked={hint === ""} onClick={() => setHint("")}>Another account</button>
          </div>
        </div>
      )}
      <button className="btn btn-primary btn-lg gm-cta" disabled={anyBusy} onClick={() => connect(hint)}><Icon name="mail" size={15} />Continue with Google</button>
      <p className="small sub" style={{ margin: "8px 0 0", textAlign: "center" }}>Opens Google in your browser, the way Google requires for desktop apps.{st?.unverified ? " Google may show “Google hasn't verified this app” until Career Agent's review is done." : ""}</p>
    </section>
  );

  return (
    <Sheet title="Gmail" onCancel={onClose} cancelLabel="Done" width={620}>
      <div className="stack" style={{ gap: 14 }}>
        {readingCard}
        {state === "on" && (
          <div>
            <div className="cfield-label">Emails Career Agent isn't sure about</div>
            <div className="seg" role="radiogroup" aria-label="Unclear emails">
              <button role="radio" aria-checked={unclear !== "never"} onClick={() => void update((s) => ({ ...s, gmail: { ...s.gmail, unclear: "ask" } })).then(refresh)}>Hold them; I can ask the AI</button>
              <button role="radio" aria-checked={unclear === "never"} onClick={() => void update((s) => ({ ...s, gmail: { ...s.gmail, unclear: "never" } })).then(refresh)}>Never send to the AI</button>
            </div>
          </div>
        )}
        {googleRow}
        <details className="gm-adv">
          <summary className="small">Advanced: use your own Google client</summary>
          <div className="small sub stack" style={{ gap: 8, marginTop: 8 }}>
            {st?.client === "own" ? (
              <><span>Using your own Google client.</span><div><button className="btn btn-sm" disabled={anyBusy} onClick={() => void useBuiltIn()}>Use Career Agent's client</button></div></>
            ) : (
              <>
                <span>For developers or organizations that want their own Google project. In Google Cloud, turn on the Gmail API, set the consent screen's publishing status to <b>In production</b>, create an OAuth client of type <b>Desktop app</b>, and download its JSON file.</span>
                <div className="row" style={{ gap: 8 }}>
                  <button className="btn btn-sm" disabled={anyBusy} onClick={pickClientFile}>{busy === "client" ? <span className="spinner" /> : <Icon name="upload" size={13} />}Choose client JSON file</button>
                  <button className="btn btn-sm btn-quiet" onClick={() => void openUrl("https://console.cloud.google.com/apis/credentials")}><Icon name="external" size={13} />Google Cloud credentials</button>
                </div>
              </>
            )}
          </div>
        </details>
      </div>
    </Sheet>
  );
}

function AddSheet({ onClose }: { onClose: (added: boolean) => void }) {
  const { fail } = useApp();
  const [company, setCompany] = useState("");
  const [title, setTitle] = useState("");
  const [url, setUrl] = useState("");
  const [status, setStatus] = useState("applied");
  const save = async () => { try { await api.addApplication(company, title, url, status); onClose(true); } catch (e) { fail(e); } };
  return (
    <Sheet title="Add an application" onCancel={() => onClose(false)} onSave={() => void save()} saveLabel="Add" canSave={!!company.trim() && !!title.trim()}>
      <div className="stack" style={{ gap: 12 }}>
        <label className="stack" style={{ gap: 4 }}><span className="cfield-label">Company</span><input className="input" value={company} onChange={(e) => setCompany(e.target.value)} placeholder="Stripe" /></label>
        <label className="stack" style={{ gap: 4 }}><span className="cfield-label">Role</span><input className="input" value={title} onChange={(e) => setTitle(e.target.value)} placeholder="Software Engineer, New Grad" /></label>
        <label className="stack" style={{ gap: 4 }}><span className="cfield-label">Posting link (optional)</span><input className="input" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://" /></label>
        <div><div className="cfield-label">Where it stands</div>
          <div className="seg" role="radiogroup" aria-label="Status">{["applied", "assessment", "interviewing", "offer"].map((k) => <button key={k} role="radio" aria-checked={status === k} onClick={() => setStatus(k)}>{STATUS_LABEL[k]}</button>)}</div>
        </div>
      </div>
    </Sheet>
  );
}
