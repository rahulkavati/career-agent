import { useEffect, useState, type ReactNode } from "react";
import { QUESTIONS, suggestion } from "../lib/questions";
import { api, errorText, listen, type AtsReport, type Company, type Profile, type ResumeRow } from "../lib/api";
import { OWN_FILE, templateName, thumb } from "../lib/resumeDoc";
import { TemplateGallery } from "../components/TemplateGallery";
import { LocationPicker, RolePicker } from "../components/fields";
import { useApp } from "../lib/store";
import { ProviderConnect, type Connection } from "../components/ProviderConnect";
import { pickResume } from "../lib/native";
import { Chips, Icon, Segmented, Tag, severityLabel, severityTone } from "../components/ui";
import { Mark } from "./Onboarding";
import { ProfileEditor } from "./ProfileEditor";

type StepKey = "key" | "resume" | "profile" | "ats" | "prefs" | "answers" | "companies" | "rules" | "scan";
const GROUPS: { name: string; steps: { key: StepKey; label: string; optional?: boolean }[] }[] = [
  { name: "Basics", steps: [{ key: "key", label: "AI provider" }, { key: "resume", label: "Resume" }, { key: "profile", label: "Profile" }] },
  { name: "Job search", steps: [{ key: "ats", label: "ATS check", optional: true }, { key: "prefs", label: "Preferences" }, { key: "answers", label: "Application answers", optional: true }] },
  { name: "Agent", steps: [{ key: "companies", label: "Companies to watch" }, { key: "rules", label: "Agent rules" }] },
  { name: "Finish", steps: [{ key: "scan", label: "First scan" }] },
];
const ORDER = GROUPS.flatMap((g) => g.steps);

export interface StepNav { next: () => Promise<void>; back: () => void; skip: () => Promise<void>; optional: boolean; first: boolean }

export default function Setup() {
  const { settings, update } = useApp();
  const current = (ORDER.find((s) => s.key === settings?.setupStep)?.key ?? "key") as StepKey;
  const idx = ORDER.findIndex((s) => s.key === current);
  const skipped = settings?.skippedSteps ?? [];
  const goTo = (k: StepKey) => update((s) => ({ ...s, setupStep: k }));
  const nav: StepNav = {
    first: idx === 0,
    optional: !!ORDER[idx].optional,
    next: async () => { if (idx < ORDER.length - 1) await update((s) => ({ ...s, setupStep: ORDER[idx + 1].key, skippedSteps: s.skippedSteps.filter((x) => x !== current) })); },
    skip: async () => { await update((s) => ({ ...s, setupStep: ORDER[idx + 1].key, skippedSteps: [...new Set([...s.skippedSteps, current])] })); },
    back: () => { if (idx > 0) void goTo(ORDER[idx - 1].key); },
  };

  return (
    <div className="setup">
      <nav className="setup-side" aria-label="Setup steps" data-tauri-drag-region>
        <div className="brand" style={{ padding: "4px 10px" }}><Mark /> Career Agent</div>
        {GROUPS.map((g) => (
          <div key={g.name}>
            <div className="tiny" style={{ padding: "16px 10px 6px" }}>{g.name}</div>
            {g.steps.map((s) => {
              const i = ORDER.findIndex((o) => o.key === s.key);
              const state = s.key === current ? "now" : skipped.includes(s.key) ? "skip" : i < idx ? "done" : "next";
              return (
                <button key={s.key} className={`step-link ${state}`} disabled={i > idx} aria-current={state === "now" ? "step" : undefined} onClick={() => void goTo(s.key)}>
                  <span className={`mark ${state}`}>{state === "done" && <Icon name="check" size={11} stroke={2.5} />}</span>
                  {s.label}
                  {state === "skip" && <span className="small sub" style={{ marginLeft: "auto" }}>Later</span>}
                </button>
              );
            })}
          </div>
        ))}
        <div className="row small sub" style={{ marginTop: "auto", padding: 10, gap: 6 }}><Icon name="lock" size={12} /> Saved on this computer as you go</div>
      </nav>
      <div className="setup-main" key={current}>
        {current === "key" && <KeyStep nav={nav} />}
        {current === "resume" && <ResumeStep nav={nav} />}
        {current === "profile" && <ProfileStep nav={nav} />}
        {current === "ats" && <AtsStep nav={nav} />}
        {current === "prefs" && <PrefsStep nav={nav} />}
        {current === "answers" && <AnswersStep nav={nav} />}
        {current === "companies" && <CompaniesStep nav={nav} />}
        {current === "rules" && <RulesStep nav={nav} />}
        {current === "scan" && <ScanStep />}
      </div>
    </div>
  );
}

function Frame({ title, why, children, nav, canContinue = true, reason, onContinue, cta = "Continue", busy }: {
  title: string; why: string; children: ReactNode; nav?: StepNav; canContinue?: boolean; reason?: string; onContinue?: () => Promise<boolean | void>; cta?: string; busy?: boolean;
}) {
  const fail = useApp((s) => s.fail);
  const [saving, setSaving] = useState(false);
  const go = async () => {
    if (!nav) return;
    setSaving(true);
    try {
      if (onContinue && (await onContinue()) === false) return;
      await nav.next();
    } catch (e) { fail(e); } finally { setSaving(false); }
  };
  return (
    <>
      <div className="setup-body pane">
        <div className="setup-inner enter">
          <div>
            <h1 className="h1" style={{ fontSize: 24 }}>{title}</h1>
            <p className="sub" style={{ marginTop: 6, maxWidth: "62ch" }}>{why}</p>
          </div>
          {children}
        </div>
      </div>
      {nav && (
        <div className="setup-foot">
          {!nav.first && <button className="btn" onClick={nav.back}>Back</button>}
          <span className="grow" />
          {!canContinue && reason && <span className="small sub">{reason}</span>}
          {nav.optional && <button className="btn" onClick={() => void nav.skip()}>Skip for now</button>}
          <button className="btn btn-primary" disabled={!canContinue || saving || busy} onClick={() => void go()}>
            {saving && <span className="spinner" style={{ borderTopColor: "var(--on-primary)" }} />} {cta} <Icon name="arrow" size={14} />
          </button>
        </div>
      )}
    </>
  );
}

function KeyStep({ nav }: { nav: StepNav }) {
  const { settings, update, hasKey, setFlags } = useApp();
  const ai = settings!.ai;
  const [conn, setConn] = useState<Connection | null>(null);
  const [model, setModel] = useState(ai.model);
  const [limit, setLimit] = useState(String(ai.monthlyTokenLimit / 1_000_000));
  const [err, setErr] = useState("");
  const onConnected = (c: Connection | null) => {
    setConn(c); setErr("");
    // A model from another provider would never work here: keep the current one only if this key offers it.
    if (c) setModel(c.models.includes(model) ? model : c.recommended ?? c.models[0] ?? "");
  };
  const save = async () => {
    if (!conn) return false;
    setErr("");
    try {
      await api.checkModel(conn.baseUrl, model, conn.key || undefined);
    } catch (e) { setErr(errorText(e)); return false; }
    if (conn.key) await api.setAiKey(conn.key);
    setFlags({ hasKey: true });
    await update((s) => ({ ...s, ai: { ...s.ai, provider: conn.provider?.id ?? "custom", baseUrl: conn.baseUrl, model, monthlyTokenLimit: Math.max(0, Math.round(parseFloat(limit || "0") * 1_000_000)) } }));
  };
  return (
    <Frame nav={nav} title="Connect your AI provider" why="Career Agent uses your own AI key to read resumes and rank jobs. You pay the provider directly." canContinue={!!conn && !!model} reason="Paste your key first" onContinue={save}>
      <ProviderConnect hasKey={hasKey} savedBaseUrl={ai.baseUrl} autoCheckSaved onConnected={onConnected} />
      <div className="row" style={{ gap: 16, alignItems: "flex-start" }}>
        <div style={{ flex: 2 }}>
          <label className="label" htmlFor="model">Model</label>
          {conn && conn.models.length ? (
            <select id="model" className="input" value={model} onChange={(e) => setModel(e.target.value)}>{conn.models.map((m) => <option key={m} value={m}>{m === conn.recommended ? `${m} (recommended)` : m}</option>)}</select>
          ) : (
            <input id="model" className="input" value={model} disabled={!conn} onChange={(e) => setModel(e.target.value)} placeholder="Appears after your key connects" />
          )}
          <div className="hint">Only chat models are listed. We check the model with one small request before you continue.</div>
        </div>
        <div style={{ flex: 1 }}>
          <label className="label" htmlFor="limit">Monthly limit, million tokens</label>
          <input id="limit" className="input num" inputMode="decimal" value={limit} onChange={(e) => setLimit(e.target.value)} />
          <div className="hint">AI features pause when reached.</div>
        </div>
      </div>
      {err && <div className="error-text" role="alert">{err}</div>}
      <div className="banner banner-gray"><Icon name="lock" size={14} /><span>Your key is stored in your system keychain, never in a file, and is sent only to the provider it belongs to.</span></div>
    </Frame>
  );
}

function ResumeStep({ nav }: { nav: StepNav }) {
  const { hasProfile, setFlags, fail } = useApp();
  const [file, setFile] = useState<string | null>(null);
  const [steps, setSteps] = useState<{ step: string; done: boolean }[]>([]);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const [aiNote, setAiNote] = useState("");
  const [done, setDone] = useState(hasProfile);
  const [over, setOver] = useState(false);
  const [chars, setChars] = useState(0);
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const [, tick] = useState(0);

  useEffect(() => {
    const subs = [
      listen<{ step: string; done: boolean }>("resume-progress", (s) =>
        setSteps((prev) => (s.done && prev.length && !prev[prev.length - 1].done ? [...prev.slice(0, -1), s] : [...prev, s]))),
      listen<{ chars: number }>("resume-ai-progress", (p) => setChars(p.chars)),
    ];
    return () => subs.forEach((p) => void p.then((u) => u()));
  }, []);
  // A visible clock while the AI works, so a slow provider never looks frozen.
  useEffect(() => {
    if (!busy) return;
    const t = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, [busy]);
  // Files dropped onto the window arrive as native paths.
  useEffect(() => {
    let un: (() => void) | undefined;
    import("@tauri-apps/api/webview").then(({ getCurrentWebview }) =>
      getCurrentWebview().onDragDropEvent((e) => {
        if (e.payload.type === "over" || e.payload.type === "enter") setOver(true);
        else if (e.payload.type === "leave") setOver(false);
        else if (e.payload.type === "drop") { setOver(false); const p = e.payload.paths[0]; if (p && !busy) void run(p); }
      }).then((u) => (un = u))).catch(() => {});
    return () => un?.();
  });

  const run = async (path: string) => {
    setFile(path.split(/[\\/]/).pop() ?? path); setBusy(true); setErr(""); setAiNote(""); setSteps([]); setChars(0); setDone(false); setStartedAt(Date.now());
    try {
      const r = await api.importResume(path);
      // The import can fill in target roles; reload settings so later steps don't overwrite them.
      const b = await api.bootstrap();
      useApp.setState({ settings: b.settings });
      setFlags({ hasProfile: true }); setDone(true);
      if (r.aiError) setAiNote(r.aiError);
    } catch (e) {
      const m = errorText(e);
      if (m !== "Import cancelled.") setErr(m);
    } finally { setBusy(false); setStartedAt(null); }
  };
  const cancel = async () => { await api.cancelImport().catch(() => {}); setBusy(false); setStartedAt(null); setSteps([]); setFile(null); };
  const browse = async () => { try { const p = await pickResume(); if (p) await run(p); } catch (e) { fail(e); } };
  const secs = startedAt ? Math.floor((Date.now() - startedAt) / 1000) : 0;
  const last = steps[steps.length - 1];
  const thinking = busy && last && !last.done && last.step.startsWith("Understanding");

  return (
    <Frame nav={nav} title="Add your resume" why="We read it once to build your profile. The file stays on this computer." canContinue={done && !busy} reason={busy ? "Reading your resume" : "Add a resume to continue"}>
      {!file && (
        <button className="card stack" onClick={() => void browse()} style={{ alignItems: "center", gap: 10, padding: "48px 24px", borderStyle: "dashed", borderWidth: 1.5, borderColor: over ? "var(--focus)" : "var(--line-strong)", background: over ? "var(--blue-bg)" : "var(--surface)", cursor: "pointer" }}>
          <Icon name="file" size={28} stroke={1.5} />
          <span style={{ fontWeight: 500 }}>{hasProfile ? "Replace your resume" : "Drop your resume here"}</span>
          <span className="small sub">PDF or DOCX · or click to choose a file</span>
        </button>
      )}
      {file && (
        <div className="card card-pad row" style={{ gap: 14 }}>
          <span className="num tiny" style={{ width: 40, height: 48, border: "1px solid var(--line-strong)", borderRadius: 4, display: "inline-flex", alignItems: "flex-end", justifyContent: "center", paddingBottom: 6, background: "var(--sunken)" }}>{file.split(".").pop()?.toUpperCase()}</span>
          <div className="grow"><div style={{ fontWeight: 500 }} className="ellipsis">{file}</div></div>
          {busy ? <button className="btn" onClick={() => void cancel()}>Cancel</button> : <button className="btn" onClick={() => void browse()}>Replace file</button>}
        </div>
      )}
      {steps.length > 0 && (
        <section className="card" style={{ padding: "14px 20px 6px" }} aria-live="polite">
          <h2 className="h2" style={{ fontSize: 14, marginBottom: 6 }}>Reading your resume</h2>
          <ul className="divide" style={{ listStyle: "none", margin: 0, padding: 0, fontSize: 13.5 }}>
            {steps.map((s, i) => (
              <li key={i} className="row" style={{ padding: "9px 0" }}>
                {s.done ? <span style={{ color: "var(--green)" }}><Icon name="check" size={14} stroke={2} /></span> : busy ? <span className="spinner" /> : <span style={{ color: "var(--yellow)" }}><Icon name="alert" size={14} /></span>}
                <span className="grow">{s.step}</span>
                {!s.done && i === steps.length - 1 && thinking && (
                  <span className="small sub num">{chars > 0 ? `${chars.toLocaleString()} characters · ` : "waiting for AI · "}{secs}s</span>
                )}
              </li>
            ))}
          </ul>
          {thinking && secs >= 45 && <p className="small sub" style={{ padding: "0 0 10px" }}>Large models can take a minute or two on a long resume. You can keep waiting or cancel and pick a faster model.</p>}
        </section>
      )}
      {aiNote && (
        <div className="banner banner-yellow" role="status" style={{ alignItems: "flex-start" }}><Icon name="alert" size={16} />
          <span>The AI could not finish ({aiNote}). We filled in your name, contact details and skills. Add your roles on the next screen, or try again later from Settings.</span>
        </div>
      )}
      {err && <div className="banner banner-yellow" role="alert"><Icon name="alert" size={16} /><span className="grow">{err}</span>{file && <button className="btn btn-sm" onClick={() => void browse()}>Try another file</button>}</div>}
      <p className="small sub">Scanned image or locked file? Upload a DOCX or a plain text file instead.</p>
    </Frame>
  );
}

function ProfileStep({ nav }: { nav: StepNav }) {
  const [p, setP] = useState<Profile | null>(null);
  useEffect(() => { void api.getProfile().then(setP); }, []);
  return (
    <Frame nav={nav} title="Check your profile" why="Here is what we found. Fix anything that looks wrong. Everything the agent writes comes from this profile." canContinue={!!p?.name} reason="Add your name" onContinue={async () => { if (p) await api.saveProfile(p); }}>
      {p ? <ProfileEditor value={p} onChange={setP} /> : <div className="skeleton" style={{ height: 240 }} />}
    </Frame>
  );
}

function AtsStep({ nav }: { nav: StepNav }) {
  const { update, fail } = useApp();
  const [r, setR] = useState<AtsReport | null>(null);
  const [master, setMaster] = useState<ResumeRow | null>(null);
  const [own, setOwn] = useState<string | null>(null);
  useEffect(() => {
    void api.atsMaster().then(setR);
    void api.resumes().then((rs) => setMaster(rs.find((x) => x.kind === "master" && x.status === "approved") ?? null));
    void api.originalResume().then((o) => setOwn(o?.fileName ?? null)).catch(() => {});
  }, []);
  const pick = async (t: string) => {
    if (!master) return;
    setMaster({ ...master, template: t });
    try { await api.updateResume(master.id, { template: t }); if (t !== OWN_FILE) await update((s) => ({ ...s, template: t })); } catch (e) { fail(e); }
  };
  return (
    <Frame nav={nav} title="Make your resume easy to read" why="Most companies run resumes through an applicant tracking system (ATS) first. Here is how yours scores." onContinue={() => update((s) => s)}>
      <div className="row" style={{ gap: 20, alignItems: "flex-start" }}>
        <section className="card" style={{ flex: 3, padding: "16px 20px 8px" }}>
          <div className="row" style={{ alignItems: "baseline" }}>
            <h2 className="h2" style={{ fontSize: 14 }}>ATS score</h2>
            <span className="grow" />
            <span className="num" style={{ fontSize: 28, fontWeight: 500, lineHeight: 1 }}>{r?.score ?? "–"}</span><span className="small sub">of 100</span>
          </div>
          <ul className="divide" style={{ listStyle: "none", margin: "10px 0 0", padding: 0 }}>
            {r?.issues.length === 0 && <li style={{ padding: "10px 0" }} className="ok-text"><Icon name="check" size={14} />No problems found.</li>}
            {r?.issues.map((i) => (
              <li key={i.title} className="row" style={{ padding: "10px 0", alignItems: "flex-start", gap: 12 }}>
                <span style={{ width: 70, flexShrink: 0 }}><Tag tone={severityTone(i.severity)}>{severityLabel(i.severity)}</Tag></span>
                <span><span style={{ display: "block", fontSize: 13.5 }}>{i.title}</span><span className="small sub">{i.detail}</span></span>
              </li>
            ))}
          </ul>
        </section>
        <section className="stack" style={{ flex: 2, gap: 12 }}>
          <h2 className="h2" style={{ fontSize: 14 }}>Resume design for applications</h2>
          <TemplatePicker value={master?.template ?? OWN_FILE} onChange={(t) => void pick(t)} ownFile={own} />
          <p className="small sub">Keep your own file exactly as it is, or use a professional template. You can make more versions later in Profile & resumes.</p>
        </section>
      </div>
    </Frame>
  );
}

export function TemplatePicker({ value, onChange, ownFile }: { value: string; onChange: (t: string) => void; ownFile: string | null }) {
  const [more, setMore] = useState(false);
  const picks = [OWN_FILE, "jake", "r26-ledger", "rr-onyx"].filter((k) => k !== OWN_FILE || ownFile);
  const shown = picks.includes(value) || !value ? picks : [...picks.slice(0, 3), value];
  return (
    <>
      <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }} role="radiogroup" aria-label="Resume design">
        {shown.map((k) => (
          <button key={k} type="button" role="radio" aria-checked={value === k} className="tcard" onClick={() => onChange(k)}>
            {k === OWN_FILE
              ? <div className="own-file" style={{ height: 120 }}><Icon name="file" size={24} stroke={1.4} /><span className="small" style={{ fontWeight: 600 }}>My own file</span></div>
              : <div className="shot" style={{ height: 120, paddingTop: 10 }}><img src={thumb(k)} alt="" style={{ width: 96 }} /></div>}
            <div style={{ padding: "8px 10px", fontSize: 12.5, fontWeight: 600 }}>{k === OWN_FILE ? "Use as uploaded" : templateName(k, null)}</div>
          </button>
        ))}
      </div>
      <button className="btn btn-sm" onClick={() => setMore(true)}><Icon name="grid" size={13} />More templates</button>
      {more && <TemplateGallery value={value} title="Your resume" ownFile={ownFile} onClose={() => setMore(false)} onPick={(t) => { onChange(t); setMore(false); }} />}
    </>
  );
}

const LEVELS = ["Junior", "Mid", "Senior", "Staff", "Principal"] as const;

export function PrefsFields() {
  const { settings, update } = useApp();
  const p = settings!.prefs;
  const set = (patch: Partial<typeof p>) => void update((s) => ({ ...s, prefs: { ...s.prefs, ...patch } }));
  return (
    <>
      <section><h2 className="label">Roles</h2><RolePicker values={p.roles} onChange={(roles) => set({ roles })} /><div className="hint">Jobs are ranked by how closely their titles match these.</div></section>
      <section>
        <h2 className="label">Where</h2>
        <LocationPicker values={p.locations} onChange={(locations) => set({ locations })} />
        <div className="row wrap" style={{ marginTop: 10, gap: 18 }}>
          <label className="check small"><input type="checkbox" checked={p.remoteOk} onChange={(e) => set({ remoteOk: e.target.checked })} />Include remote jobs</label>
          <label className="row small" style={{ gap: 8 }}>Can work in
            <select className="input" style={{ width: 170, height: 30, fontSize: 13 }} value={p.country || "US"} onChange={(e) => set({ country: e.target.value })}>
              <option value="US">United States</option><option value="CA">Canada</option><option value="UK">United Kingdom</option>
              <option value="IN">India</option><option value="DE">Germany</option><option value="any">Any country</option>
            </select>
          </label>
        </div>
        <div className="hint">Remote jobs limited to other countries are hidden.</div>
      </section>
      <div className="row wrap" style={{ gap: 24, alignItems: "flex-end" }}>
        <div style={{ width: 220 }}>
          <label className="label" htmlFor="pay">Minimum base pay, per year</label>
          <input id="pay" className="input num" inputMode="numeric" value={p.minPay ?? ""} placeholder="Any" onChange={(e) => { const n = parseInt(e.target.value.replace(/\D/g, ""), 10); set({ minPay: Number.isFinite(n) ? n : null }); }} />
        </div>
        <div>
          <div className="label">Level</div>
          <Segmented label="Level" options={LEVELS.map((l) => ({ value: l, label: l }))} value={p.levels} onChange={(l) => set({ levels: p.levels.includes(l) ? p.levels.filter((x) => x !== l) : [...p.levels, l] })} />
        </div>
      </div>
      <section><h2 className="label">Never show me jobs that mention</h2><Chips label="Add an exclusion" values={p.exclude} onChange={(exclude) => set({ exclude })} placeholder="e.g. crypto" /></section>
    </>
  );
}

function PrefsStep({ nav }: { nav: StepNav }) {
  const settings = useApp((s) => s.settings);
  return (
    <Frame nav={nav} title="What are you looking for?" why="The agent uses this to find and rank jobs. You can change it any time." canContinue={settings!.prefs.roles.length > 0} reason="Add at least one role">
      <PrefsFields />
    </Frame>
  );
}

function AnswersStep({ nav }: { nav: StepNav }) {
  const workAuth = useApp((s) => s.settings?.prefs.workAuth ?? "");
  const [values, setValues] = useState<Record<string, string>>({});
  useEffect(() => { void api.listAnswers().then((a) => setValues(Object.fromEntries(a.map((x) => [x.key, x.value])))); }, []);
  const core = QUESTIONS.filter((q) => q.section === "Work authorization" || ["start_date", "relocate", "salary"].includes(q.key));
  const val = (k: string) => values[k] ?? suggestion(k, workAuth) ?? "";
  return (
    <Frame nav={nav} title="Answer common questions once" why="Most applications ask these. Auto-apply reuses your answers and leaves anything empty for you to answer on the form." onContinue={() => api.saveAnswers(core.filter((q) => val(q.key)).map((q) => ({ key: q.key, question: q.question, value: val(q.key) })))}>
      <section className="card divide" style={{ padding: "4px 20px" }}>
        {core.map((q) => (
          <div key={q.key} className="row" style={{ padding: "12px 0", gap: 16 }}>
            <div className="grow"><label htmlFor={q.key} style={{ fontSize: 13.5, fontWeight: 500 }}>{q.question}</label>{q.note && <div className="small sub">{q.note}</div>}</div>
            {q.kind === "choice" ? (
              <select id={q.key} className="input" style={{ width: 230, height: 34, fontSize: 13.5 }} value={val(q.key)} onChange={(e) => setValues({ ...values, [q.key]: e.target.value })}>
                <option value="">Ask me on each form</option>
                {q.options!.map((o) => <option key={o}>{o}</option>)}
              </select>
            ) : (
              <input id={q.key} className="input" style={{ width: 230, height: 34, fontSize: 13.5 }} placeholder={q.placeholder} value={val(q.key)} onChange={(e) => setValues({ ...values, [q.key]: e.target.value })} />
            )}
          </div>
        ))}
      </section>
      <p className="small sub">More questions, like education and voluntary self-identification, are in Profile › Application answers.</p>
    </Frame>
  );
}

export function CompaniesFields() {
  const fail = useApp((s) => s.fail);
  const [list, setList] = useState<Company[]>([]);
  const [url, setUrl] = useState("");
  const [err, setErr] = useState("");
  const load = () => api.companies().then(setList);
  useEffect(() => { void load(); }, []);
  const add = async () => {
    setErr("");
    try { await api.addCompany(url); setUrl(""); await load(); } catch (e) { setErr(errorText(e)); }
  };
  const on = list.filter((c) => c.enabled).length;
  return (
    <>
      <div>
        <label className="label" htmlFor="careers">Add a company by its careers link</label>
        <div className="row" style={{ gap: 8 }}>
          <input id="careers" className="input" placeholder="jobs.lever.co/company, boards.greenhouse.io/company or jobs.ashbyhq.com/company" value={url} onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => e.key === "Enter" && void add()} />
          <button className="btn" disabled={!url.trim()} onClick={() => void add()}><Icon name="plus" size={14} />Add</button>
        </div>
        {err && <div className="error-text" role="alert">{err}</div>}
      </div>
      <section className="card">
        <div className="card-head"><h2 className="h2" style={{ fontSize: 14 }}>Watching {on} companies</h2><span className="grow" /><span className="small sub">Greenhouse, Lever and Ashby boards · no sign-in needed</span></div>
        <div className="pane divide" style={{ maxHeight: 300 }}>
          {list.map((c) => (
            <label key={c.id} className="row" style={{ padding: "9px 18px", cursor: "pointer" }}>
              <input type="checkbox" checked={c.enabled} style={{ accentColor: "var(--primary)" }} onChange={async (e) => { try { await api.toggleCompany(c.id, e.target.checked); await load(); } catch (x) { fail(x); } }} />
              <span className="grow">{c.name}</span>
              {c.status === "not_found" && <Tag tone="yellow">Board not found</Tag>}
              {c.status === "error" && <Tag tone="red">Could not reach</Tag>}
              <span className="small sub">{c.ats}</span>
            </label>
          ))}
        </div>
      </section>
    </>
  );
}

function CompaniesStep({ nav }: { nav: StepNav }) {
  return (
    <Frame nav={nav} title="Companies to watch" why="The agent checks these companies' public job boards. Add the companies you care about; boards that no longer exist are turned off automatically.">
      <CompaniesFields />
    </Frame>
  );
}

export const FREQUENCIES = [
  { value: "1h", title: "Every hour", desc: "For an urgent search" },
  { value: "3h", title: "Every 3 hours", desc: "Recommended" },
  { value: "6h", title: "Every 6 hours", desc: "Passive search" },
  { value: "2d", title: "Twice a day", desc: "About every 12 hours" },
  { value: "1d", title: "Daily", desc: "Lowest cost" },
  { value: "manual", title: "Only when I ask", desc: "Use Find jobs now" },
];

export function RulesFields() {
  const { settings, update } = useApp();
  const a = settings!.agent;
  return (
    <>
      <section className="callout" style={{ alignItems: "flex-start", gap: 12, padding: 14 }}>
        <Icon name="search" size={16} />
        <div className="stack" style={{ gap: 4 }}>
          <b>Searches run only when you start one</b>
          <span className="small sub">Nothing runs in the background or on a schedule. Press Search on the Jobs page, choose your options, and Career Agent checks career pages once and shows the jobs that fit you.</span>
        </div>
      </section>
      <div>
        <div className="label">When a search finishes</div>
        <div className="seg" role="radiogroup" aria-label="When a search finishes">
          {[["every", "Notify me"], ["digest", "Don't notify"]].map(([v, l]) => <button key={v} role="radio" aria-checked={a.notify === v} onClick={() => void update((s) => ({ ...s, agent: { ...s.agent, notify: v } }))}>{l}</button>)}
        </div>
        <div className="hint">Useful when you switch to another app while it runs.</div>
      </div>
    </>
  );
}

function RulesStep({ nav }: { nav: StepNav }) {
  return (
    <Frame nav={nav} title="Set how the agent works" why="These defaults suit most people. Change them any time in Settings." cta="Start first scan">
      <RulesFields />
    </Frame>
  );
}

function ScanStep() {
  const { scan, update, setPhase, fail } = useApp();
  const [started, setStarted] = useState(false);
  const [today, setToday] = useState<Awaited<ReturnType<typeof api.today>> | null>(null);
  useEffect(() => {
    if (started) return;
    setStarted(true);
    api.scanNow().then((p) => useApp.getState().setScan(p)).catch(fail);
  }, [started, fail]);
  useEffect(() => { void api.today().then(setToday); }, [scan?.companiesChecked, scan?.running]);
  const finish = async () => { await update((s) => ({ ...s, setupComplete: true })); setPhase("app"); };
  const pct = scan && scan.companiesTotal ? Math.round((scan.companiesChecked / scan.companiesTotal) * 100) : 0;
  const stat = (n: number | undefined, l: string) => (
    <div className="grow" style={{ padding: "14px 16px", borderLeft: "1px solid var(--line-soft)" }}>
      <div className="num" style={{ fontSize: 24, fontWeight: 500, lineHeight: 1.1 }}>{(n ?? 0).toLocaleString()}</div>
      <div className="small sub" style={{ marginTop: 4 }}>{l}</div>
    </div>
  );
  return (
    <>
      <div className="setup-body pane">
        <div className="setup-inner enter">
          <div>
            <h1 className="h1" style={{ fontSize: 24 }}>{scan?.running === false ? "Your first matches are ready" : "Finding your first matches"}</h1>
            <p className="sub" style={{ marginTop: 6 }}>{scan?.message || "Starting"}</p>
          </div>
          <section className="card" style={{ overflow: "hidden" }}>
            <div className="row" style={{ gap: 0 }}>
              <div className="grow" style={{ padding: "14px 16px" }}>
                <div className="num" style={{ fontSize: 24, fontWeight: 500, lineHeight: 1.1 }}>{scan?.companiesChecked ?? 0}<span style={{ color: "var(--faint)" }}>/{scan?.companiesTotal ?? 0}</span></div>
                <div className="small sub" style={{ marginTop: 4 }}>Companies checked</div>
              </div>
              {stat(scan?.jobsFound, "Jobs found")}{stat(scan?.matched, "Matched to you")}{stat(scan?.strong, "Strong matches")}
            </div>
            <div className="progress" style={{ borderRadius: 0 }} role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100} aria-label="First scan"><div style={{ width: `${scan?.running === false ? 100 : pct}%` }} /></div>
          </section>
          {scan?.error && <div className="banner banner-yellow" role="alert"><Icon name="alert" size={16} />{scan.error}</div>}
          <section className="card" aria-live="polite">
            <div className="card-head"><h2 className="h2" style={{ fontSize: 14 }}>Top matches so far</h2></div>
            {today?.strong.length ? today.strong.slice(0, 4).map((j) => (
              <div key={j.id} className="list-row" style={{ cursor: "default" }}>
                <span className="score">{Math.round(j.aiScore ?? j.localScore)}</span>
                <span className="grow"><span style={{ display: "block", fontWeight: 500 }}>{j.title}</span><span className="small sub">{j.company} · {j.location}</span></span>
                <Tag tone="blue">New</Tag>
              </div>
            )) : <p className="small sub" style={{ padding: "0 18px 16px" }}>Matches appear here as they are scored.</p>}
          </section>
          <p className="small sub">You can leave this screen. The scan keeps running and results appear on Today.</p>
        </div>
      </div>
      <div className="setup-foot"><span className="grow" /><button className="btn btn-primary" onClick={() => void finish()}>Go to Today <Icon name="arrow" size={14} /></button></div>
    </>
  );
}
