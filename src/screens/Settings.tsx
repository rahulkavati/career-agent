import { useEffect, useState } from "react";
import { api, errorText, type Activity, type AiProvider, type DataStats } from "../lib/api";
import { useApp } from "../lib/store";
import { ProviderConnect, type Connection } from "../components/ProviderConnect";
import { ago, tokens } from "../lib/format";
import { isMac, pickSavePath, reveal } from "../lib/native";
import { Icon, Switch } from "../components/ui";
import { RulesFields } from "./Setup";
import { AppearanceSection } from "../components/Appearance";
import { useSectionScroll } from "../lib/scroll";

const SECTIONS = [["appearance", "Appearance"], ["ai", "AI provider"], ["apply", "Auto-apply"], ["agent", "Search"], ["data", "Data and privacy"]] as const;
type Section = (typeof SECTIONS)[number][0];

export default function SettingsView() {
  const [s, setS] = useState<Section>("appearance");
  // Each section opens at its top, not wherever the previous section was scrolled to.
  const body = useSectionScroll<HTMLDivElement>(s);
  return (
    <div className="page enter" style={{ maxWidth: 1080 }}>
      <h1 className="h1" style={{ marginBottom: 20 }}>Settings</h1>
      <div className="settings-layout">
        <nav className="stack settings-nav" aria-label="Settings sections">
          {SECTIONS.map(([k, l]) => <button key={k} className="nav" aria-current={s === k ? "page" : undefined} onClick={() => setS(k)}>{l}</button>)}
        </nav>
        <div className="stack grow settings-body" style={{ gap: 22, maxWidth: 720, minWidth: 0 }} key={s} ref={body}>
          {s === "ai" && <AiSection />}
          {s === "apply" && <ApplySection />}
          {s === "appearance" && <AppearanceSection />}
          {s === "agent" && <><Head title="Search" why="How job searches run." /><RulesFields /></>}
          {s === "data" && <DataSection />}
          {s === "data" && <p className="small sub settings-about">Career Agent 0.1.0 · created by Rahul Kavati · open source under the Apache License 2.0 · github.com/rahulkavati/career-agent</p>}
        </div>
      </div>
    </div>
  );
}

function Head({ title, why }: { title: string; why: string }) {
  return <div><h2 className="h2" style={{ fontSize: 18 }}>{title}</h2><p className="sub small" style={{ marginTop: 4 }}>{why}</p></div>;
}

function AiSection() {
  const { settings, update, hasKey, setFlags, fail, toast } = useApp();
  const ai = settings!.ai;
  const [changing, setChanging] = useState(!hasKey);
  const [conn, setConn] = useState<Connection | null>(null);
  const [model, setModel] = useState("");
  const [saving, setSaving] = useState(false);
  const [err, setErr] = useState("");
  const [providers, setProviders] = useState<AiProvider[]>([]);
  const [usage, setUsage] = useState<{ tokensThisMonth: number; limit: number } | null>(null);
  useEffect(() => { void api.aiUsage().then(setUsage).catch(() => {}); void api.aiProviders().then(setProviders).catch(() => {}); }, []);
  const current = providers.find((p) => p.baseUrl === ai.baseUrl.replace(/\/+$/, "")) ?? null;
  const onConnected = (c: Connection | null) => { setConn(c); setErr(""); if (c) setModel(c.baseUrl === ai.baseUrl && c.models.includes(ai.model) ? ai.model : c.recommended ?? c.models[0] ?? ""); };
  const use = async () => {
    if (!conn || !model) return;
    setSaving(true); setErr("");
    try {
      // Checked with the new key before anything is saved: a failure leaves the working setup untouched.
      await api.checkModel(conn.baseUrl, model, conn.key || undefined);
      if (conn.key) { await api.setAiKey(conn.key); setFlags({ hasKey: true }); }
      await update((s) => ({ ...s, ai: { ...s.ai, provider: conn.provider?.id ?? "custom", baseUrl: conn.baseUrl, model } }));
      toast(`Using ${conn.provider?.name ?? "your server"} · ${model}`);
      setChanging(false); setConn(null);
    } catch (e) { setErr(`${errorText(e)} Nothing was changed.`); } finally { setSaving(false); }
  };
  const pct = usage && usage.limit ? Math.min(100, Math.round((usage.tokensThisMonth / usage.limit) * 100)) : 0;
  return (
    <>
      <Head title="AI provider" why="Your own key, stored in the system keychain and sent only to its provider. Used for reading resumes, ranking jobs and tailoring." />
      {hasKey && !changing && (
        <section className="prov-card" style={{ borderColor: "var(--line)" }}>
          <span className="prov-mark">{(current?.name ?? "C")[0]}</span>
          <div className="grow" style={{ minWidth: 0 }}>
            <b>{current?.name ?? "Custom server"}</b>
            <div className="small sub num ellipsis" title={ai.baseUrl}>{ai.baseUrl}</div>
            <div className="small sub">Model: <span className="num" style={{ color: "var(--text)" }}>{ai.model || "none"}</span></div>
          </div>
          <button className="btn btn-sm" onClick={() => setChanging(true)}>Change key or provider</button>
          <button className="btn btn-sm btn-quiet" onClick={async () => { try { await api.clearAiKey(); setFlags({ hasKey: false }); setChanging(true); toast("Key removed"); } catch (e) { fail(e); } }}>Remove key</button>
        </section>
      )}
      {changing && (
        <section className="card card-pad stack" style={{ gap: 12 }}>
          <ProviderConnect hasKey={hasKey} savedBaseUrl={ai.baseUrl} onConnected={onConnected} />
          {conn && (
            <div className="row" style={{ gap: 10, alignItems: "flex-end" }}>
              <div className="grow">
                <label className="label" htmlFor="s-model">Model</label>
                <select id="s-model" className="input" value={model} onChange={(e) => setModel(e.target.value)}>{conn.models.map((m) => <option key={m} value={m}>{m === conn.recommended ? `${m} (recommended)` : m}</option>)}</select>
              </div>
              <button className="btn btn-primary" disabled={saving || !model} onClick={() => void use()}>{saving ? <span className="spinner" style={{ borderTopColor: "var(--on-primary)" }} /> : <Icon name="check" size={14} />}Use {conn.provider?.name ?? "this server"}</button>
            </div>
          )}
          {err && <div className="error-text" role="alert">{err}</div>}
          {hasKey && <div><button className="link small" onClick={() => { setChanging(false); setConn(null); setErr(""); }}>Cancel, keep {current?.name ?? "the current provider"}</button></div>}
        </section>
      )}
      {hasKey && !changing && <ModelPicker />}
      <section className="card card-pad stack" style={{ gap: 10 }}>
        <div>
          <h3 className="h2" style={{ fontSize: 14 }}>Answer length limit</h3>
          <p className="small sub" style={{ marginTop: 4 }}>How Career Agent tells the model the longest answer it wants. Providers name this differently, and some newer models refuse one name or the other.</p>
        </div>
        <div className="seg" role="radiogroup" aria-label="Answer length limit" style={{ alignSelf: "flex-start" }}>
          {([["auto", "Automatic"], ["max_tokens", "max_tokens"], ["max_completion_tokens", "max_completion_tokens"], ["none", "Don't send"]] as const).map(([k, l]) => (
            <button key={k} role="radio" aria-checked={(ai.tokenParam ?? "auto") === k} onClick={() => void update((s) => ({ ...s, ai: { ...s.ai, tokenParam: k } })).then(() => toast(k === "auto" ? "Answer limit: automatic" : k === "none" ? "No answer limit will be sent" : `Answer limit sent as ${k}`))}>{k === "auto" || k === "none" ? l : <span className="num" style={{ fontSize: 12 }}>{l}</span>}</button>
          ))}
        </div>
        <p className="small sub">{(ai.tokenParam ?? "auto") === "auto"
          ? "Recommended. Starts with max_tokens; if the model says it wants max_completion_tokens (GPT-5 and o-series do), or takes neither, Career Agent switches on its own and remembers it for that model. It also stops sending temperature to models that refuse it."
          : (ai.tokenParam === "none" ? "No limit is sent. The model decides how long to answer, which can cost more tokens on long tasks." : `Always sent as ${ai.tokenParam}. Choose Automatic if your provider rejects it.`)}</p>
      </section>
      <section className="card card-pad stack" style={{ gap: 10 }}>
        <div className="row"><h3 className="h2" style={{ fontSize: 14 }}>This month</h3><span className="grow" /><span className="num small">{usage ? `${tokens(usage.tokensThisMonth)} of ${usage.limit ? tokens(usage.limit) : "no limit"} tokens` : "–"}</span></div>
        <div className="progress"><div style={{ width: `${pct}%` }} /></div>
        <div className="row" style={{ gap: 10 }}>
          <label className="small" htmlFor="s-limit">Monthly limit, million tokens</label>
          <input id="s-limit" className="input num" style={{ width: 100, height: 32 }} defaultValue={ai.monthlyTokenLimit / 1_000_000} onBlur={(e) => void update((s) => ({ ...s, ai: { ...s.ai, monthlyTokenLimit: Math.max(0, Math.round(parseFloat(e.target.value || "0") * 1_000_000)) } }))} />
          <span className="small sub">0 means no limit</span>
        </div>
      </section>
    </>
  );
}

function ApplySection() {
  const { settings, update, hasKey, go } = useApp();
  const a = settings?.apply ?? { aiAnswers: "ask", speed: "watch" };
  const set = (patch: Partial<NonNullable<typeof settings>["apply"]>) => void update((s) => ({ ...s, apply: { ...(s.apply ?? { aiAnswers: "ask", speed: "watch" }), ...patch } as NonNullable<typeof s.apply> }));
  const MODES = [
    ["off", "Leave them for me", "Fully offline. Questions the rules can't answer wait for you."],
    ["ask", "Ask me first", "An “Answer with AI” button appears when a page has open questions. One request per page, only when you press it."],
    ["auto", "Let AI answer", "AI answers them and the application keeps going. Its answers are marked, and Review reminds you to read them."],
  ] as const;
  return (
    <>
      <Head title="Auto-apply" why="How Career Agent fills employer application forms. It never presses Submit: you do." />
      <section className="card card-pad row" style={{ gap: 12, alignItems: "center" }}>
        <div className="grow">
          <h3 className="h2" style={{ fontSize: 14 }}>Floating button</h3>
          <p className="small sub" style={{ marginTop: 4 }}>A small Career Agent button that stays on top of other windows. Drop or paste any job link on it, or pick the page open in your browser, and Career Agent adds the job and starts applying. Shortcut: {isMac ? "⌘⇧J" : "Ctrl+Shift+J"} (in a browser, it applies to the page you're on).</p>
        </div>
        <Switch on={!settings?.ui?.hideBubble} label="Show the floating button" onChange={(on) => { void api.bubbleShow(on).then(() => update((s) => ({ ...s, ui: { ...s.ui, hideBubble: !on } }))); }} />
      </section>
      <section className="card card-pad stack" style={{ gap: 12 }}>
        <div><h3 className="h2" style={{ fontSize: 14 }}>Questions the rules can't fill</h3><p className="small sub" style={{ marginTop: 4 }}>Your profile, saved answers and resume fill everything they can, on this computer. What's left is usually open questions like “Why do you want to work here?”.</p></div>
        <div className="stack" role="radiogroup" aria-label="Questions the rules can't fill" style={{ gap: 8 }}>
          {MODES.map(([k, t, d]) => (
            <button key={k} role="radio" aria-checked={a.aiAnswers === k} className={`mode-row ${a.aiAnswers === k ? "on" : ""}`} onClick={() => set({ aiAnswers: k })}>
              <span className={`radio ${a.aiAnswers === k ? "on" : ""}`} />
              <span className="grow" style={{ textAlign: "left" }}><b>{t}</b>{k === "auto" && <span className="tag tag-orange" style={{ marginLeft: 8 }}>Fastest</span>}<span className="small sub" style={{ display: "block", marginTop: 2 }}>{d}</span></span>
            </button>
          ))}
        </div>
        {a.aiAnswers !== "off" && !hasKey && <div className="banner banner-yellow small"><Icon name="alert" size={14} /><span className="grow">This needs an AI key.</span><button className="btn btn-sm" onClick={() => go("settings")}>Add key</button></div>}
        {a.aiAnswers !== "off" && (
          <div className="small sub stack" style={{ gap: 4, padding: "10px 12px", borderRadius: 10, background: "var(--sunken)" }}>
            <span><b style={{ color: "var(--text)" }}>Sent to your AI provider:</b> the open questions and their choices, the job's title and description, and a short résumé summary (headline, skills, roles, education). Not your name, email, phone or address.</span>
            <span><b style={{ color: "var(--text)" }}>Never answered by AI:</b> gender, race, veteran and disability status, work authorization and sponsorship, salary, date of birth, signatures and consent. These come only from your saved answers or from you.</span>
            <span><b style={{ color: "var(--text)" }}>Efficient:</b> one request per page for all its open questions. An answer that fits any employer, like years of experience with a tool, is reused from this computer next time instead of asked again.</span>
          </div>
        )}
      </section>
      <section className="card card-pad stack" style={{ gap: 10 }}>
        <div><h3 className="h2" style={{ fontSize: 14 }}>Fill speed</h3><p className="small sub" style={{ marginTop: 4 }}>Watch scrolls to each field and pauses so you can follow along. Fast fills a page in a second or two.</p></div>
        <div className="seg" role="radiogroup" aria-label="Fill speed" style={{ alignSelf: "flex-start" }}>
          <button role="radio" aria-checked={a.speed !== "fast"} onClick={() => set({ speed: "watch" })}><Icon name="clock" size={13} />Watch it fill</button>
          <button role="radio" aria-checked={a.speed === "fast"} onClick={() => set({ speed: "fast" })}><Icon name="bolt" size={13} />Fast</button>
        </div>
      </section>
    </>
  );
}

function DataSection() {
  const { fail, toast } = useApp();
  const [stats, setStats] = useState<DataStats | null>(null);
  const [log, setLog] = useState<Activity[]>([]);
  useEffect(() => { api.dataStats().then(setStats).catch(fail); api.activity(60).then(setLog).catch(() => {}); }, [fail]);
  const exportAll = async () => {
    try {
      const path = await pickSavePath(`Career Agent export ${new Date().toISOString().slice(0, 10)}.json`, "json", "JSON");
      if (!path) return;
      const out = await api.exportData(path);
      toast("Exported");
      void reveal(out);
    } catch (e) { fail(e); }
  };
  return (
    <>
      <Head title="Data and privacy" why="Everything is stored on this computer. There is no Career Agent account or server." />
      <section className="card card-pad stack" style={{ gap: 8 }}>
        {[["Stored locally", stats ? `${stats.jobs.toLocaleString()} jobs, ${stats.applications} applications, ${stats.resumes} resumes · ${(stats.bytes / 1e6).toFixed(1)} MB` : "–"], ["Location", stats?.path ?? "–"], ["Secrets", "AI key in the system keychain"]].map(([k, v]) => (
          <div key={k} className="row" style={{ alignItems: "flex-start", fontSize: 13 }}><span className="sub" style={{ width: 120, flexShrink: 0 }}>{k}</span><span className="selectable" style={{ wordBreak: "break-all" }}>{v}</span></div>
        ))}
        <div className="row wrap" style={{ gap: 8, marginTop: 8 }}>
          <button className="btn" onClick={() => void exportAll()}><Icon name="download" size={14} />Export all data</button>
          {stats && <button className="btn" onClick={() => void reveal(stats.path)}>Show data folder</button>}
          {stats && <button className="btn" onClick={() => void reveal(stats.logPath)}>Show log file</button>}
        </div>
      </section>
      <DevCard />
      <EraseCard />
      <section className="card">
        <div className="card-head"><h3 className="h2" style={{ fontSize: 14 }}>Activity log</h3><span className="grow" /><span className="small sub">What the agent did, newest first</span></div>
        <div className="divide pane" style={{ maxHeight: 360 }}>
          {log.length === 0 && <p className="small sub" style={{ padding: "0 18px 16px" }}>Nothing yet.</p>}
          {log.map((a, i) => (
            <div key={i} className="row small" style={{ padding: "9px 18px", alignItems: "flex-start" }}>
              <span className="sub" style={{ width: 80, flexShrink: 0 }}>{ago(a.ts)}</span><span className="selectable">{a.message}</span>
            </div>
          ))}
        </div>
      </section>
    </>
  );
}

/** Developer builds only: the local test portal for the multi-page apply workflow. */
function DevCard() {
  const { fail, toast } = useApp();
  const [on, setOn] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => { void api.devTools().then(setOn).catch(() => setOn(false)); }, []);
  if (!on) return null;
  const seed = async () => {
    setBusy(true);
    try { await api.devSeedPortal(); toast("Added 5 test-portal jobs to Saved"); } catch (e) { fail(e); } finally { setBusy(false); }
  };
  return (
    <section className="card" style={{ padding: 18, marginBottom: 16 }}>
      <div className="row" style={{ gap: 12, alignItems: "flex-start" }}>
        <div className="grow stack" style={{ gap: 4 }}>
          <h3 className="h2" style={{ fontSize: 14 }}>Developer: local test portal</h3>
          <p className="small sub">Adds synthetic jobs from the test portal at 127.0.0.1:47811 (Acme Robotics, Globex Labs, Initech) to Saved, to try multi-page Auto-apply end to end. The portal runs on this computer only.</p>
        </div>
        <button className="btn" disabled={busy} onClick={() => void seed()}>{busy ? <span className="spinner" /> : <Icon name="plus" size={14} />}Add test jobs</button>
      </div>
    </section>
  );
}

function EraseCard() {
  const fail = useApp((s) => s.fail);
  const [open, setOpen] = useState(false);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const ok = text.trim().toLowerCase() === "erase";
  const erase = async () => {
    setBusy(true);
    try {
      await api.eraseAll();
      try { localStorage.clear(); } catch { /* storage unavailable */ }
      window.location.reload();
    } catch (e) { setBusy(false); fail(e); }
  };
  return (
    <section className="card card-pad stack danger-card" style={{ gap: 10 }}>
      <div className="row" style={{ gap: 12, alignItems: "flex-start" }}>
        <div className="grow">
          <h3 className="h2" style={{ fontSize: 14 }}>Erase all data and start fresh</h3>
          <p className="small sub" style={{ marginTop: 4 }}>Deletes your profile, resumes, saved jobs, applications, application answers, settings, activity log and the AI key from this computer, then starts setup again. Applications you already sent to companies aren't affected. This can't be undone, so export first if you want a copy.</p>
        </div>
        {!open && <button className="btn btn-danger" onClick={() => setOpen(true)}>Erase all data…</button>}
      </div>
      {open && (
        <div className="stack" style={{ gap: 8 }}>
          <label className="small" htmlFor="erase-confirm">Type <b>erase</b> to confirm</label>
          <div className="row" style={{ gap: 8 }}>
            <input id="erase-confirm" className="input" style={{ maxWidth: 220 }} autoFocus value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter" && ok && !busy) void erase(); if (e.key === "Escape") { setOpen(false); setText(""); } }} />
            <button className="btn btn-danger" disabled={!ok || busy} onClick={() => void erase()}>{busy ? <span className="spinner" /> : <Icon name="trash" size={14} />}Erase everything</button>
            <button className="btn btn-quiet" onClick={() => { setOpen(false); setText(""); }}>Cancel</button>
          </div>
        </div>
      )}
    </section>
  );
}

/** Pick the AI model from the ones your key can use. Each pick is checked with one small request, and timed. */
function ModelPicker() {
  const { settings, update, hasKey, toast } = useApp();
  const ai = settings!.ai;
  const [models, setModels] = useState<string[] | null>(null);
  const [rec, setRec] = useState<string | null>(null);
  const [err, setErr] = useState("");
  const [q, setQ] = useState("");
  const [checking, setChecking] = useState<string | null>(null);
  const [result, setResult] = useState<{ model: string; ok: boolean; text: string } | null>(null);
  const [manual, setManual] = useState(false);
  const load = () => {
    setErr(""); setModels(null);
    api.listChatModels(ai.baseUrl).then((r) => { setModels(r.models); setRec(r.recommended); }).catch((e) => { setErr(errorText(e)); setModels([]); });
  };
  useEffect(() => { if (hasKey) load(); }, [hasKey, ai.baseUrl]); // eslint-disable-line react-hooks/exhaustive-deps
  const choose = async (m: string) => {
    m = m.trim();
    if (!m || checking) return;
    setChecking(m); setResult(null);
    const t0 = performance.now();
    try {
      await api.checkModel(ai.baseUrl, m);
      const secs = (performance.now() - t0) / 1000;
      await update((s) => ({ ...s, ai: { ...s.ai, model: m } }));
      setResult({ model: m, ok: true, text: `Works. Answered a small test in ${secs.toFixed(1)} s${secs > 8 ? ", which is slow; ranking many jobs will take a while" : ""}.` });
      toast("Model changed");
    } catch (e) {
      setResult({ model: m, ok: false, text: `${errorText(e)} Your model wasn't changed.` });
    } finally { setChecking(null); }
  };
  const ql = q.trim().toLowerCase();
  const list = (models ?? []).filter((m) => !ql || m.toLowerCase().includes(ql))
    .sort((a, b) => Number(b === ai.model) - Number(a === ai.model) || Number(b === rec) - Number(a === rec) || a.localeCompare(b));
  return (
    <section className="card">
      <div className="card-head" style={{ gap: 10 }}>
        <div className="grow" style={{ minWidth: 0 }}>
          <h3 className="h2" style={{ fontSize: 14 }}>Model</h3>
          <div className="small sub ellipsis">In use: <b className="num" style={{ color: "var(--text)" }}>{ai.model || "none"}</b></div>
        </div>
        {models && models.length > 0 && <div className="row" style={{ position: "relative", width: 220 }}>
          <span style={{ position: "absolute", left: 9, color: "var(--muted)", display: "flex" }}><Icon name="search" size={13} /></span>
          <input className="input" style={{ height: 30, paddingLeft: 28, fontSize: 13 }} placeholder={`Search ${models.length} models`} aria-label="Search models" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>}
        <button className="btn btn-sm btn-icon btn-quiet" aria-label="Reload models" title="Reload the list" onClick={load}><Icon name="refresh" size={14} /></button>
      </div>
      {!hasKey && <p className="small sub" style={{ padding: "0 18px 16px" }}>Add your API key above to see the models it can use.</p>}
      {hasKey && models === null && <div className="row small sub" style={{ padding: "0 18px 16px", gap: 8 }}><span className="spinner" />Loading models from your provider…</div>}
      {err && <div className="error-text" style={{ padding: "0 18px 12px" }}>{err}</div>}
      {models && models.length > 0 && (
        <div className="pane divide" role="radiogroup" aria-label="Model" style={{ maxHeight: 300 }}>
          {list.map((m) => (
            <button key={m} role="radio" aria-checked={m === ai.model} className="model-row" disabled={!!checking} onClick={() => m !== ai.model && void choose(m)}>
              <span className={`radio ${m === ai.model ? "on" : ""}`} />
              <span className="num grow ellipsis" style={{ textAlign: "left" }}>{m}</span>
              {m === rec && <span className="tag tag-orange">Recommended</span>}
              {checking === m && <span className="spinner" />}
            </button>
          ))}
          {list.length === 0 && <p className="small sub" style={{ padding: "12px 18px" }}>No model matches “{q}”.</p>}
        </div>
      )}
      {result && <div className={result.ok ? "ok-text" : "error-text"} role="status" style={{ padding: "10px 18px" }}>{result.ok && <Icon name="check" size={14} stroke={2} />}<span><b className="num">{result.model}</b>: {result.text}</span></div>}
      <div style={{ padding: "10px 18px 14px", borderTop: "1px solid var(--line-soft)" }}>
        {manual ? (
          <form className="row" style={{ gap: 8 }} onSubmit={(e) => { e.preventDefault(); const v = new FormData(e.currentTarget).get("m") as string; void choose(v); }}>
            <input name="m" className="input num" style={{ height: 32, fontSize: 13 }} placeholder="provider/model-name" autoFocus />
            <button className="btn btn-sm" disabled={!!checking}>Check and use</button>
            <button type="button" className="btn btn-sm btn-quiet" onClick={() => setManual(false)}>Cancel</button>
          </form>
        ) : <button className="link small" onClick={() => setManual(true)}>Type a model name instead</button>}
      </div>
    </section>
  );
}

