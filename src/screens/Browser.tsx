import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText, inTauri, listen, type ApplyRun, type FillField, type FillReport, type Job } from "../lib/api";
import { useApp } from "../lib/store";
import { pay, score } from "../lib/format";
import { openUrl } from "../lib/native";
import { Icon, Logo, MatchRing, Tag } from "../components/ui";

type Phase = "loading" | "ready" | "filling" | "filled" | "error";
const WORKING = new Set(["checking", "filling", "continuing"]);
const WATCHING = new Set(["needs_login", "waiting_form"]);

/** The in-app browser: the posting on the left (a real web page, drawn by the system), the agent's panel on the right.
 *  For a job, the panel drives Career Agent's multi-page apply run: it fills each step, pauses for the user, and stops at
 *  the employer's Review page. The user presses the employer's Submit button; nothing here can. */
export default function BrowserView() {
  const { browse, back, go } = useApp();
  const slot = useRef<HTMLDivElement>(null);
  const [url, setUrl] = useState("");
  const [loading, setLoading] = useState(true);
  const [job, setJob] = useState<Job | null>(null);
  const [phase, setPhase] = useState<Phase>("loading");
  const [report, setReport] = useState<FillReport | null>(null);
  const [run, setRun] = useState<ApplyRun | null>(null);
  const [err, setErr] = useState("");
  const [confirm, setConfirm] = useState(false);
  const [unsure, setUnsure] = useState(false);
  // Starts the run once, after the first page load, and only for a job with no draft yet. Stop and Resume are the user's.
  const autoStart = useRef(false);
  const jobId = browse?.jobId ?? null;

  const rect = () => {
    const r = slot.current!.getBoundingClientRect();
    return { x: r.left, y: r.top, w: r.width, h: r.height };
  };

  // ---- the run ----
  const start = useCallback(async (clearPending = false) => {
    setErr(""); setConfirm(false); setUnsure(false);
    try { setRun(await api.applyStart(clearPending)); } catch (e) { setErr(errorText(e)); }
  }, []);
  // The user says the page open now is this job's application: tie the application to it and carry on.
  const rightPage = useCallback(async () => {
    try { await api.applyRebind(); await start(); } catch (e) { setErr(errorText(e)); }
  }, [start]);
  useEffect(() => {
    if (!browse) return;
    autoStart.current = false;
    setReport(null); setPhase("loading"); setErr(""); setRun(null); setConfirm(false); setUnsure(false);
    if (browse.jobId) void api.job(browse.jobId).then(setJob).catch(() => setJob(null));
    let alive = true;
    const t = setTimeout(async () => {
      if (!alive || !slot.current) return;
      // A draft reopens on the page it was last on; the run inspects that page before doing anything.
      const last = browse.jobId ? await api.applyRunForJob(browse.jobId).catch(() => null) : null;
      if (!alive) return;
      setRun(last);
      const draft = last && last.status !== "confirmed" ? last : null;
      autoStart.current = !!browse.auto && !!browse.jobId && !last;
      api.browserOpen(rect(), browse.jobId, draft?.lastUrl || browse.url).then((u) => {
        setUrl(u);
        // Outside the app there are no page-load events to start from.
        if (!inTauri && autoStart.current) { autoStart.current = false; void start(); }
      }).catch((e) => { setErr(errorText(e)); setPhase("error"); });
    }, 30);
    return () => { alive = false; clearTimeout(t); };
  }, [browse, start]);

  useEffect(() => {
    const el = slot.current;
    if (!el) return;
    const ro = new ResizeObserver(() => void api.browserBounds(rect()).catch(() => {}));
    ro.observe(el);
    const onResize = () => void api.browserBounds(rect()).catch(() => {});
    window.addEventListener("resize", onResize);
    return () => { ro.disconnect(); window.removeEventListener("resize", onResize); void api.browserVisible(false).catch(() => {}); };
  }, []);

  // The page is a native view drawn above the app, so any dialog (search, sheets, editors) would open underneath it.
  // While a dialog is open the page steps aside, and it comes back where it was when the dialog closes.
  useEffect(() => {
    let covered = false;
    const check = () => {
      const open = !!document.querySelector(".modal-back");
      if (open === covered) return;
      covered = open;
      void api.browserVisible(!open).catch(() => {});
      if (!open) void api.browserBounds(rect()).catch(() => {});
    };
    const mo = new MutationObserver(check);
    mo.observe(document.body, { childList: true, subtree: true });
    check();
    return () => mo.disconnect();
  }, []);

  const stop = async () => { await api.applyStop().catch(() => {}); await api.autofillStop().catch(() => {}); };
  useEffect(() => {
    const sub = listen<ApplyRun>("apply-run", (r) => { if (r.jobId === jobId) setRun(r); });
    return () => { void sub.then((u) => u()); };
  }, [jobId]);

  // The page fills one field at a time; poll its progress while a step is being filled, and once when the run pauses
  // so the fields that need the user can be answered here.
  const pollOnce = useCallback(async () => {
    try { const r = await api.autofillPoll(); if (r) setReport(r); } catch { /* the page may be navigating */ }
  }, []);
  const status = run?.status;
  useEffect(() => {
    if (!status) return;
    if (status === "filling") { const t = window.setInterval(() => void pollOnce(), 300); return () => clearInterval(t); }
    if (status === "continuing" || status === "checking") return;
    void pollOnce();
  }, [status, pollOnce]);

  // A page that isn't a job's (opened from a link): fill just this page, without the run.
  const poller = useRef<number | null>(null);
  const stopPoll = () => { if (poller.current) { clearInterval(poller.current); poller.current = null; } };
  useEffect(() => stopPoll, []);
  const fillPage = useCallback(async () => {
    setPhase("filling"); setErr(""); setReport(null); stopPoll();
    try {
      const r = await api.autofill();
      if (r === "none") { setPhase("ready"); setErr("No application form on this page yet. Press the page's Apply button, then Fill again."); return; }
      if (r.startsWith("frame:")) { setPhase("ready"); setErr("This form is embedded from the job system's site. Open the job from Jobs so Career Agent can check it belongs to this employer before filling."); return; }
      poller.current = window.setInterval(async () => {
        const x = await api.autofillPoll().catch(() => null);
        if (x) { setReport(x); if (x.state !== "running") { stopPoll(); setPhase("filled"); } }
      }, 300);
    } catch (e) { setErr(errorText(e)); setPhase("ready"); }
  }, []);

  const answer = async (fld: FillField, value: string, remember: boolean) => {
    try {
      await api.autofillSet(fld.id, value);
      if (remember && fld.kind !== "consent" && value) {
        const key = "custom:" + fld.label.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 60);
        await api.saveAnswers([{ key, question: fld.label, value }]);
      }
      setTimeout(() => void pollOnce(), 700);
    } catch (e) { setErr(errorText(e)); }
  };

  useEffect(() => {
    const sub = listen<{ url: string; title: string; loading: boolean }>("browser-state", (s) => {
      if (s.url) setUrl(s.url);
      setLoading(s.loading);
      if (!s.loading) {
        setPhase((p) => (p === "loading" ? "ready" : p));
        // No waiting here: the run itself waits for the form, a sign-in, or the next step.
        if (autoStart.current) { autoStart.current = false; void start(); }
        // Not working on it right now? See whether this is the employer's "application submitted" page.
        else if (browse?.jobId) void api.applyCheckPage().then((r) => { if (r) setRun(r); }).catch(() => {});
      }
    });
    if (!inTauri) { setLoading(false); setPhase("ready"); }
    return () => { void sub.then((u) => u()); };
  }, [browse, start]);

  const aiMode = useApp((s) => s.settings?.apply?.aiAnswers ?? "ask");
  const [aiBusy, setAiBusy] = useState(false);
  const answerWithAi = async () => {
    setAiBusy(true); setErr("");
    try {
      const n = await api.applyAiAnswer();
      await new Promise((r) => setTimeout(r, 600));
      await pollOnce();
      useApp.getState().toast(n ? `AI answered ${n}. Read ${n === 1 ? "it" : "them"} on the page, then press Resume.` : "The AI didn't have enough from your résumé to answer. Answer these yourself.");
    } catch (e) { setErr(errorText(e)); } finally { setAiBusy(false); }
  };
  const confirmSubmitted = async () => {
    if (!jobId) return;
    if (await useApp.getState().markApplied(jobId, "confirm")) setConfirm(false);
  };
  // Undo (here, from the toast, or in Applications) puts the draft back at Review: re-read it whenever applications change.
  const appsRev = useApp((s) => s.appsRev);
  useEffect(() => { if (jobId && appsRev) void api.applyRunForJob(jobId).then((r) => r && setRun(r)).catch(() => {}); }, [appsRev, jobId]);
  const close = () => { void stop(); void api.browserClose().catch(() => {}); useApp.setState({ browse: null }); go(back === "browser" ? "jobs" : back); };

  const f = report?.fields ?? [];
  const filled = f.filter((x) => x.status === "filled" || x.status === "uploaded" || x.status === "kept").length;
  const needs = f.filter((x) => x.status === "needs");
  const total = f.filter((x) => x.status !== "skipped").length;
  const filling = jobId ? status === "filling" : report?.state === "running";
  const paused = !!status && !WORKING.has(status) && !WATCHING.has(status);
  const showNeeds = jobId ? status === "needs_input" : !!report && report.state !== "running";
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => { if (list.current) list.current.scrollTop = filling ? list.current.scrollHeight : 0; }, [f.length, filling]);
  const secure = url.startsWith("https://") || /^http:\/\/(127\.0\.0\.1|localhost)[:/]/.test(url);
  const working = !!status && (WORKING.has(status) || WATCHING.has(status));
  const onGoogle = /^https:\/\/(accounts|myaccount)\.google\.com\//.test(url);
  const [google, setGoogle] = useState<boolean | null>(null);
  const [googleEmails, setGoogleEmails] = useState<string[]>([]);
  useEffect(() => {
    if (loading) return;
    const ask = onGoogle ? api.googleNotePage() : status === "needs_login" ? api.googleAccounts() : null;
    if (ask) void ask.then((a) => { setGoogleEmails(a.map((x) => x.email).filter(Boolean)); setGoogle(a.length > 0); }).catch(() => setGoogle(null));
  }, [status, onGoogle, url, loading]);

  return (
    <div className="row" style={{ height: "100%", alignItems: "stretch", gap: 0 }}>
      <div className="stack grow" style={{ minWidth: 0 }}>
        <div className="row" style={{ height: 46, padding: "0 10px", gap: 6, borderBottom: "1px solid var(--line)", background: "var(--side)" }}>
          <button className="btn btn-sm btn-quiet" onClick={close}><Icon name="back" size={14} />{back === "today" ? "Today" : back === "applications" ? "Applications" : "Jobs"}</button>
          <span style={{ width: 1, height: 20, background: "var(--line)" }} />
          <button className="btn btn-sm btn-icon btn-quiet" aria-label="Back" onClick={() => void api.browserGo("back")}><Icon name="back" size={14} /></button>
          <button className="btn btn-sm btn-icon btn-quiet" aria-label="Forward" onClick={() => void api.browserGo("forward")}><Icon name="forward" size={14} /></button>
          <button className="btn btn-sm btn-icon btn-quiet" aria-label="Reload" onClick={() => void api.browserGo("reload")}>{loading ? <span className="spinner" /> : <Icon name="refresh" size={14} />}</button>
          <div className="row grow" style={{ height: 30, borderRadius: 8, background: "var(--surface)", border: "1px solid var(--line)", padding: "0 10px", gap: 8, minWidth: 0 }}>
            <span style={{ color: secure ? "var(--green)" : "var(--muted)", display: "flex" }}><Icon name="lock" size={13} /></span>
            <span className="ellipsis num small grow selectable" title={url}>{url.replace(/^https?:\/\//, "")}</span>
            {working && <span className="tag tag-orange"><span className="dot running" style={{ width: 6, height: 6, marginRight: 6 }} />{WATCHING.has(status!) ? "Agent is waiting" : "Agent is working"}</span>}
          </div>
          <button className="btn btn-sm btn-icon" aria-label="Open in your web browser" title="Open in your web browser" onClick={() => url && void openUrl(url)}><Icon name="external" size={14} /></button>
        </div>
        <div ref={slot} className="grow" style={{ position: "relative", background: "#fff" }}>
          {!inTauri && <div className="stack" style={{ position: "absolute", inset: 0, alignItems: "center", justifyContent: "center", color: "#666", gap: 6 }}><Icon name="globe" size={28} /><span className="small">The posting opens here in the app.</span></div>}
          {phase === "error" && <div className="banner banner-yellow" style={{ position: "absolute", top: 16, left: 16, right: 16 }}><Icon name="alert" size={16} />{err}</div>}
        </div>
      </div>

      <aside className="stack" aria-label="Auto-apply" style={{ width: 380, flexShrink: 0, borderLeft: "1px solid var(--line)", background: "var(--bg)" }}>
        <div className="stack" style={{ padding: "16px 18px", gap: 12, borderBottom: "1px solid var(--line)" }}>
          <div className="row" style={{ gap: 10 }}>
            {job ? <Logo name={job.company} size={36} /> : <span className="avatar"><Icon name="globe" size={15} /></span>}
            <div className="grow" style={{ minWidth: 0 }}>
              <div style={{ fontWeight: 650 }} className="ellipsis">{job ? `Auto-apply · ${job.company}` : "Browser"}</div>
              <div className="small sub ellipsis">{job ? [job.title, pay(job)].filter(Boolean).join(" · ") : "Any page"}</div>
            </div>
            {job && <MatchRing value={score(job)} size={40} />}
          </div>
          {jobId && <Phases status={status} />}
          {jobId && run && <RunCard run={run} report={report} needs={needs.length} filled={filled} total={total} onStop={() => void stop()} onRightPage={() => void rightPage()} />}
          {jobId && status === "needs_input" && aiMode !== "off" && f.some((x) => aiOk(x)) && (
            <button className="btn ai-btn" disabled={aiBusy} onClick={() => void answerWithAi()}>
              {aiBusy ? <><span className="spinner" />Writing answers…</> : <><Icon name="spark" size={14} />Fill {f.filter(aiOk).length === 1 ? "the blank" : `${f.filter(aiOk).length} blanks`} with AI</>}
            </button>
          )}
          {jobId && status === "needs_input" && aiMode === "off" && f.some((x) => aiOk(x)) && <button className="link small" style={{ alignSelf: "flex-start" }} onClick={() => go("settings")}>Let AI answer questions like these</button>}
          {jobId && status === "needs_login" && google && <div className="small sub row" style={{ gap: 6 }}><Icon name="check" size={13} />If the page offers “Sign in with Google”, you're already signed in to Google here.</div>}
          {!jobId && report && report.state !== "running" && total > 0 && (
            <div className={`fill-status ${needs.length ? "needs" : "ok"}`} role="status">
              <span className="fill-status-icon">{needs.length ? needs.length : <Icon name="check" size={16} stroke={2.6} />}</span>
              <div className="grow"><div style={{ fontWeight: 650 }}>{needs.length ? `${needs.length} ${needs.length === 1 ? "field needs" : "fields need"} you` : "Page filled"}</div><div className="small">{filled} of {total} filled.</div></div>
            </div>
          )}
        </div>

        <div ref={list} className="pane grow" style={{ padding: "6px 18px" }}>
          {phase === "loading" && <p className="small sub" style={{ padding: "12px 0" }}>Opening the posting…</p>}
          {err && phase !== "error" && <div className="banner banner-yellow small" style={{ margin: "10px 0" }}><Icon name="alert" size={14} /><span>{err}</span></div>}
          {jobId && !run && phase !== "loading" && (
            <div className="stack" style={{ gap: 10, padding: "12px 0" }}>
              <p className="small sub">Sign in on the page if the employer asks; that's yours to do. Career Agent then fills each step from your profile, saved answers and the resume set for this role, checks every answer, presses Continue once per step, and stops at the employer's Review page.</p>
              <button className="btn btn-primary" onClick={() => void start()}><Icon name="bolt" size={14} />Start this application</button>
              {confirm
                ? <div className="row" style={{ gap: 8 }}><button className="btn btn-primary grow" onClick={() => void confirmSubmitted()}><Icon name="check" size={14} />Yes, I submitted it</button><button className="btn" onClick={() => setConfirm(false)}>Not yet</button></div>
                : <button className="link small" style={{ alignSelf: "flex-start" }} onClick={() => setConfirm(true)}>I already applied to this job</button>}
            </div>
          )}
          {!jobId && onGoogle && (
            <div className="stack" style={{ gap: 10, padding: "12px 0" }}>
              <div className={`gsession ${google ? "on" : ""}`}>
                <span className="gsession-icon"><Icon name={google ? "check" : "lock"} size={15} /></span>
                <div className="grow" style={{ minWidth: 0 }}><b>{google ? "Signed in to Google here" : "Sign in to Google on the page"}</b>{google && googleEmails.length > 0 && <div className="small ellipsis" style={{ fontWeight: 600 }}>{googleEmails.join(", ")}</div>}<div className="small sub">{google ? "Career sites that offer “Sign in with Google” are one click while you apply." : "Type your Google password on Google's page. Career Agent never sees it, and the sign-in stays on this computer."}</div>{!google && <div className="small sub" style={{ marginTop: 6 }}>Passkeys don't work in this built-in browser. If Google asks for one, choose <b>Try another way</b>, then <b>Enter your password</b>. 2-Step codes and phone prompts work.</div>}</div>
              </div>
              <button className={`btn ${google ? "btn-primary" : ""}`} onClick={close}><Icon name="check" size={14} />{google ? "Done" : "Back to Career Agent"}</button>
            </div>
          )}
          {!jobId && !onGoogle && !report && phase === "ready" && (
            <div className="stack" style={{ gap: 10, padding: "12px 0" }}>
              <p className="small sub">When an application form is on screen, Career Agent fills this page from your profile and saved answers. It never submits.</p>
              <button className="btn btn-primary" onClick={() => void fillPage()}><Icon name="bolt" size={14} />Fill this page</button>
            </div>
          )}
          {report && (filling || showNeeds || status === "review") && (
            <ul style={{ listStyle: "none", margin: 0, padding: 0 }}>
              {(filling ? f.filter((x) => x.status !== "skipped") : [...needs, ...f.filter((x) => x.status !== "needs" && x.status !== "skipped")]).map((x) => (
                x.status === "needs" && showNeeds
                  ? <NeedRow key={x.id} f={x} onFocus={() => void api.autofillFocus(x.id)} onAnswer={(v, r) => answer(x, v, r)} />
                  : <FieldRow key={x.id} f={x} onFocus={() => void api.autofillFocus(x.id)} />
              ))}
              {filling && report.current && <li className="field-row"><span style={{ width: 16, display: "flex", justifyContent: "center" }}><span className="spinner" /></span><div className="small sub ellipsis">{report.current}</div></li>}
              {!filling && f.some((x) => x.status === "skipped") && <li className="small sub" style={{ padding: "10px 0" }}>{f.filter((x) => x.status === "skipped").length} optional fields left empty.</li>}
            </ul>
          )}
        </div>

        <div className="stack" style={{ padding: "14px 18px", borderTop: "1px solid var(--line)", gap: 8 }}>
          {report?.resumeName && <div className="row small sub" style={{ gap: 6 }}><Icon name="file" size={13} />Resume: {report.resumeName}</div>}
          <div className="row small sub" style={{ gap: 6 }}><Icon name="lock" size={13} />Career Agent never presses Submit. You do, on the page.</div>
          {jobId && run && (
            <div className="stack" style={{ gap: 8 }}>
              {working && <button className="btn" onClick={() => void stop()}><Icon name="pause" size={14} />Stop</button>}
              {paused && status !== "review" && status !== "submitted_on_page" && status !== "confirmed" && (
                <div className="row" style={{ gap: 8 }}>
                  <button className="btn btn-primary grow" onClick={() => void start()}><Icon name="play" size={14} />Resume</button>
                  {run.pending && status === "attention" && !unsure && <button className="btn" onClick={() => setUnsure(true)}>Continue from here</button>}
                </div>
              )}
              {unsure && (
                <div className="banner banner-yellow small stack" style={{ gap: 8, alignItems: "stretch" }}>
                  <span>Only if the page did <b>not</b> save “{pendingTitle(run)}”. Career Agent will fill what's empty and press Continue once.</span>
                  <div className="row" style={{ gap: 8 }}><button className="btn btn-sm btn-primary" onClick={() => void start(true)}>Yes, continue from here</button><button className="btn btn-sm" onClick={() => setUnsure(false)}>Cancel</button></div>
                </div>
              )}
              {confirm && status !== "confirmed" && (
                <div className="stack" style={{ gap: 8 }}>
                  <span className="small">Did you press {job?.company ?? "the employer"}'s Submit button, and did the page confirm it?</span>
                  <div className="row" style={{ gap: 8 }}><button className="btn btn-primary grow" onClick={() => void confirmSubmitted()}><Icon name="check" size={14} />Yes, I submitted it</button><button className="btn" onClick={() => setConfirm(false)}>Not yet</button></div>
                </div>
              )}
              {!confirm && (status === "review" || status === "submitted_on_page") && (
                <div className="row" style={{ gap: 8 }}>
                  <button className="btn btn-primary grow" onClick={() => setConfirm(true)}><Icon name="check" size={14} />I pressed Submit</button>
                  {status === "review" && <button className="btn" title="Check the page again" onClick={() => void start()}><Icon name="refresh" size={14} /></button>}
                </div>
              )}
              {!confirm && status !== "review" && status !== "submitted_on_page" && status !== "confirmed" && (
                <button className="link small" style={{ alignSelf: "flex-start" }} onClick={() => { void stop(); setConfirm(true); }}>I already submitted it myself</button>
              )}
              {status === "confirmed" && (
                <div className="row" style={{ gap: 8 }}>
                  <button className="btn grow" onClick={() => go("applications", jobId)}><Icon name="apps" size={14} />Open in Applications</button>
                  <button className="btn btn-quiet" title="Marked by mistake? Put it back at Review" onClick={() => void useApp.getState().undoApplied(jobId)}><Icon name="back" size={14} />Undo</button>
                </div>
              )}
            </div>
          )}
          {!jobId && !onGoogle && <button className="btn" disabled={report?.state === "running" || phase === "loading"} onClick={() => void fillPage()}><Icon name="refresh" size={14} />{report ? "Fill again" : "Fill"}</button>}
        </div>
      </aside>
    </div>
  );
}

const NEVER_AI = /race|ethnic|hispanic|latin[oax]|gender|\bsex\b|sexual|orientation|transgender|pronoun|veteran|disab|religio|criminal|convict|felon|arrest|ssn|social security|date of birth|birth ?date|\bage\b|sponsor|visa|authori[sz]|citizen|immigration|work permit|right to work|salary|compensation|pay (expect|range|requirement)|desired pay|wage|signature|sign here|certify|attest|acknowledg|i agree|consent|terms|privacy policy|password/i;
/** Mirrors the app's rule: questions the AI may answer (never identity, legal status, pay or consent). */
const aiOk = (f: FillField) => (f.status === "needs" || (f.status === "skipped" && !!f.label.trim())) && !["consent", "file", "check"].includes(f.kind) && !NEVER_AI.test(f.label) && !/extension|\bext\b|country code|phone code|dial(l)?ing code/i.test(f.label);

function pendingTitle(run: ApplyRun) {
  try { return (JSON.parse(run.pending ?? "{}") as { fromTitle?: string }).fromTitle ?? "the last step"; } catch { return "the last step"; }
}

/** Where the application stands, in the three states that matter to the user. */
function Phases({ status }: { status?: string }) {
  const input = status === "needs_input" || status === "needs_login" || status === "waiting_form" || status === "attention" || status === "blocked";
  const review = status === "review" || status === "submitted_on_page";
  const done = status === "confirmed";
  return (
    <div className="apply-phases" role="list" aria-label="Application progress">
      <span role="listitem" className={`apply-phase ${input ? "on" : review || done ? "done" : ""}`}><span className="pdot" />Needs input</span>
      <span role="listitem" className={`apply-phase ${review ? "on" : done ? "done" : ""}`}><span className="pdot" />Ready for review</span>
      <span role="listitem" className={`apply-phase ${done ? "done on" : ""}`}><span className="pdot" />You submitted</span>
    </div>
  );
}

function RunCard({ run, report, needs, filled, total, onStop, onRightPage }: { run: ApplyRun; report: FillReport | null; needs: number; filled: number; total: number; onStop: () => void; onRightPage: () => void }) {
  const step = run.stepNo > 0 ? `Step ${run.stepNo}${run.stepTitle ? ` · ${run.stepTitle}` : ""}` : run.stepTitle;
  const by: Record<string, { tone: string; icon: React.ReactNode; title: string; sub?: string }> = {
    checking: { tone: "work", icon: <span className="spinner" style={{ borderTopColor: "#fff" }} />, title: "Checking the page", sub: "Making sure it's this employer's application" },
    filling: { tone: "work", icon: <span className="spinner" style={{ borderTopColor: "#fff" }} />, title: step || "Filling", sub: report?.state === "running" ? `Field ${Math.min(report.i + 1, report.total)} of ${report.total}${report.current ? ` · ${report.current}` : ""}` : "Reading the form" },
    continuing: { tone: "work", icon: <span className="spinner" style={{ borderTopColor: "#fff" }} />, title: step || "Continuing", sub: "Pressed Continue once · waiting for the next step" },
    needs_login: { tone: "warn", icon: <Icon name="lock" size={15} />, title: "Sign in on the page", sub: run.attention },
    waiting_form: { tone: "idle", icon: <Icon name="clock" size={15} />, title: "Open the application", sub: run.attention },
    needs_input: { tone: "needs", icon: needs || "!", title: "Needs your input", sub: run.attention },
    blocked: { tone: "bad", icon: <Icon name="alert" size={15} />, title: `Is this the ${run.employer} application?`, sub: run.attention },
    attention: { tone: "warn", icon: <Icon name="alert" size={15} />, title: "Check the page", sub: run.attention },
    stopped: { tone: "idle", icon: <Icon name="pause" size={15} />, title: "Stopped", sub: run.attention },
    review: { tone: "ok", icon: <Icon name="check" size={16} stroke={2.6} />, title: "Ready for review", sub: run.attention },
    submitted_on_page: { tone: "ok", icon: <Icon name="check" size={16} stroke={2.6} />, title: "Submitted on the page?", sub: run.attention },
    confirmed: { tone: "ok", icon: <Icon name="check" size={16} stroke={2.6} />, title: "You submitted it", sub: "Tracked in Applications." },
  };
  const v = by[run.status] ?? by.checking;
  return (
    <div className={`fill-status ${v.tone}`} role="status" aria-live="polite">
      <span className="fill-status-icon">{v.icon}</span>
      <div className="grow" style={{ minWidth: 0 }}>
        <div className="row" style={{ justifyContent: "space-between", gap: 8 }}>
          <span style={{ fontWeight: 650 }}>{v.title}</span>
          {(run.status === "filling" || run.status === "continuing" || run.status === "checking") && <button className="link small" onClick={onStop}>Stop</button>}
        </div>
        {v.sub && <div className="small">{v.sub}</div>}
        {run.status === "blocked" && <div className="row" style={{ gap: 8, marginTop: 8 }}><button className="btn btn-sm btn-primary" onClick={onRightPage}>This is the right application</button></div>}
        {run.status === "filling" && report?.state === "running" && <div className="progress" style={{ height: 4, marginTop: 6, borderRadius: 2 }}><div style={{ width: `${(report.i / Math.max(1, report.total)) * 100}%`, borderRadius: 2, transition: "width .3s" }} /></div>}
        {run.status === "needs_input" && total > 0 && <div className="small" style={{ marginTop: 2 }}>{filled} of {total} filled on this step.</div>}
        {run.continues > 0 && run.status !== "confirmed" && <div className="small" style={{ marginTop: 2, opacity: .7 }}>{run.continues} {run.continues === 1 ? "step" : "steps"} done · draft saved on {run.employer}'s portal</div>}
      </div>
    </div>
  );
}

function FieldRow({ f, onFocus }: { f: FillField; onFocus: () => void }) {
  const icon = f.status === "needs"
    ? <span style={{ color: "var(--accent-text)", fontWeight: 700, width: 14, textAlign: "center" }}>!</span>
    : <span style={{ color: "var(--green)", display: "flex" }}><Icon name="check" size={14} stroke={2.4} /></span>;
  return (
    <li className="field-row field-in">
      <button className="field-btn" onClick={onFocus} title="Show on the page">
        <span style={{ width: 16, paddingTop: 2, display: "flex", justifyContent: "center" }}>{icon}</span>
        <div className="grow" style={{ minWidth: 0, textAlign: "left" }}>
          <div className="small sub ellipsis">{f.label}{f.required && <span style={{ color: "var(--accent-text)" }}> *</span>}</div>
          <div className="ellipsis" style={{ fontSize: 13, fontWeight: 500 }}>{f.value || (f.status === "needs" ? <span style={{ color: "var(--accent-text)" }}>{f.note ?? "Needs your answer"}</span> : "—")}</div>
        </div>
        {f.by === "ai" && <Tag tone="blue">AI</Tag>}
        {f.status === "uploaded" && <Tag tone="orange">Attached</Tag>}
        {f.status === "kept" && <Tag>Already filled</Tag>}
      </button>
    </li>
  );
}

/** A field the agent couldn't fill: answer it right here, and optionally keep the answer for next time. */
function NeedRow({ f, onFocus, onAnswer }: { f: FillField; onFocus: () => void; onAnswer: (v: string, remember: boolean) => Promise<void> }) {
  const [v, setV] = useState("");
  const [remember, setRemember] = useState(true);
  const [busy, setBusy] = useState(false);
  const go = async (val: string) => { setBusy(true); await onAnswer(val, remember); setBusy(false); };
  const opts = f.options?.filter(Boolean) ?? [];
  return (
    <li className="need-row">
      <button className="field-btn" onClick={onFocus} title="Show on the page">
        <span style={{ color: "var(--accent-text)", fontWeight: 700, width: 16, textAlign: "center" }}>!</span>
        <div className="grow" style={{ minWidth: 0, textAlign: "left" }}>
          <div style={{ fontSize: 13, fontWeight: 600 }}>{f.label}{f.required && <span style={{ color: "var(--accent-text)" }}> *</span>}</div>
          {f.note && <div className="small sub">{f.note}</div>}
        </div>
        <Icon name="external" size={13} />
      </button>
      <div style={{ paddingLeft: 26 }} className="stack">
        {f.kind === "file" ? <span className="small sub">Use the page to attach the file.</span>
          : f.kind === "consent" ? <div><button className="btn btn-sm" disabled={busy} onClick={() => void go("yes")}>{busy ? <span className="spinner" /> : <Icon name="check" size={13} />}I agree, tick it</button></div>
          : opts.length > 0 && opts.length <= 12 ? (
            <div className="row" style={{ gap: 6, flexWrap: "wrap" }}>
              {opts.map((o) => <button key={o} className="chip-btn" disabled={busy} onClick={() => void go(o)}>{o}</button>)}
            </div>
          ) : (
            <form className="row" style={{ gap: 6 }} onSubmit={(e) => { e.preventDefault(); if (v.trim()) void go(v.trim()); }}>
              {f.note === "Written answer"
                ? <textarea className="input" rows={3} style={{ fontSize: 13 }} value={v} onChange={(e) => setV(e.target.value)} placeholder="Your answer" aria-label={f.label} />
                : <input className="input" style={{ height: 32, fontSize: 13 }} value={v} onChange={(e) => setV(e.target.value)} placeholder={opts.length ? `Type one of ${opts.length} choices` : "Your answer"} aria-label={f.label} list={opts.length ? `o-${f.id}` : undefined} />}
              {opts.length > 0 && <datalist id={`o-${f.id}`}>{opts.map((o) => <option key={o} value={o} />)}</datalist>}
              <button className="btn btn-sm" disabled={!v.trim() || busy}>{busy ? <span className="spinner" /> : "Fill"}</button>
            </form>
          )}
        {f.kind !== "file" && f.kind !== "consent" && <label className="row small sub" style={{ gap: 6, cursor: "pointer" }}><input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />Save for next time</label>}
      </div>
    </li>
  );
}
