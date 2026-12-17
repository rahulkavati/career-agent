import { useEffect, useRef, useState } from "react";
import { api, errorText, type AiDetected, type AiProvider } from "../lib/api";
import { openUrl } from "../lib/native";
import { Icon } from "./ui";

export interface Connection extends AiDetected { key: string }

/** Paste any provider's key: Career Agent recognizes the provider from the key, confirms it by listing the key's models
 *  there, and fills in the address. When a key can't be told apart, or you want a local or custom server, pick it. */
export function ProviderConnect({ hasKey, savedBaseUrl, onConnected, autoCheckSaved = false }: { hasKey: boolean; savedBaseUrl?: string; onConnected: (c: Connection | null) => void; autoCheckSaved?: boolean }) {
  const [key, setKey] = useState("");
  const [show, setShow] = useState(false);
  const [phase, setPhase] = useState<"idle" | "checking" | "ok" | "error">("idle");
  const [err, setErr] = useState("");
  const [found, setFound] = useState<AiDetected | null>(null);
  const [chosen, setChosen] = useState(false);
  const [manual, setManual] = useState(false);
  const [providers, setProviders] = useState<AiProvider[]>([]);
  const [pick, setPick] = useState("");
  const [custom, setCustom] = useState("");
  const seq = useRef(0);
  useEffect(() => { void api.aiProviders().then(setProviders).catch(() => {}); }, []);

  const run = async (k: string, baseUrl?: string) => {
    const n = ++seq.current;
    setPhase("checking"); setErr("");
    try {
      const d = await api.aiDetect(k || undefined, baseUrl);
      if (n !== seq.current) return;
      setFound(d); setChosen(!!baseUrl); setPhase("ok"); setManual(false);
      onConnected({ ...d, key: k });
    } catch (e) {
      if (n !== seq.current) return;
      setFound(null); setPhase("error"); setErr(errorText(e)); setManual(true);
      onConnected(null);
    }
  };
  // With a saved key, show which provider it's connected to.
  useEffect(() => { if (autoCheckSaved && hasKey) void run("", savedBaseUrl); }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const tryPicked = () => {
    const url = pick === "custom" ? custom.trim() : providers.find((p) => p.id === pick)?.baseUrl;
    if (url) void run(key.trim(), url);
  };
  const p = found?.provider;
  const helpFor = providers.find((x) => x.id === (pick || p?.id));

  return (
    <div className="stack" style={{ gap: 10 }}>
      <div>
        <label className="label" htmlFor="ai-key">API key</label>
        <div className="row" style={{ gap: 8 }}>
          <input id="ai-key" className="input num" style={{ fontSize: 13 }} type={show ? "text" : "password"} value={key} autoComplete="off" spellCheck={false}
            placeholder={hasKey ? "Saved in your keychain. Paste a new key to switch." : "Paste a key from NVIDIA, OpenAI, Anthropic, Gemini, Groq…"}
            onChange={(e) => { setKey(e.target.value); if (phase !== "checking") { setPhase("idle"); setFound(null); onConnected(null); } }}
            onPaste={(e) => { const v = e.clipboardData.getData("text").trim(); if (v.length > 12) setTimeout(() => void run(v), 0); }}
            onKeyDown={(e) => { if (e.key === "Enter" && key.trim()) void run(key.trim()); }} />
          <button className="btn" onClick={() => setShow(!show)}>{show ? "Hide" : "Show"}</button>
          <button className="btn" disabled={(!key.trim() && !hasKey) || phase === "checking"} onClick={() => void run(key.trim())}>{phase === "checking" ? <span className="spinner" /> : null}{key.trim() ? "Connect" : "Check"}</button>
        </div>
      </div>

      {phase === "checking" && <div className="small sub row" style={{ gap: 8 }} role="status"><span className="spinner" />Recognizing your key and asking the provider which models it can use…</div>}

      {phase === "ok" && found && (
        <div className="prov-card" role="status">
          <span className="prov-mark">{(p?.name ?? "C")[0]}</span>
          <div className="grow" style={{ minWidth: 0 }}>
            <div className="row" style={{ gap: 8 }}><b>{p?.name ?? "Custom server"}</b><span className="tag tag-green"><Icon name="check" size={11} stroke={2.6} />{chosen ? "Connected" : key.trim() ? "Detected from your key" : "Connected"}</span></div>
            <div className="small sub num ellipsis" title={found.baseUrl}>{found.baseUrl}</div>
            <div className="small sub">{found.models.length} chat {found.models.length === 1 ? "model" : "models"} available{found.recommended ? ` · recommended: ${found.recommended}` : ""}</div>
          </div>
          <button className="link small" onClick={() => { setManual(!manual); setPick(p?.id ?? "custom"); setCustom(p ? "" : found.baseUrl); }}>{manual ? "Close" : `Not ${p?.name ?? "this"}?`}</button>
        </div>
      )}
      {phase === "error" && <div className="error-text" role="alert">{err}</div>}

      {manual && (
        <div className="prov-pick">
          <div className="small sub">Choose the provider this key is for, or any OpenAI-compatible address (for example a local Ollama or LM Studio server).</div>
          <div className="row" style={{ gap: 8 }}>
            <select className="input" style={{ maxWidth: 240 }} value={pick} onChange={(e) => setPick(e.target.value)} aria-label="Provider">
              <option value="" disabled>Choose a provider</option>
              {providers.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
              <option value="custom">Other address…</option>
            </select>
            {pick === "custom" && <input className="input num" style={{ fontSize: 13 }} placeholder="http://localhost:11434/v1" value={custom} onChange={(e) => setCustom(e.target.value)} aria-label="API address" />}
            <button className="btn" disabled={!pick || (pick === "custom" && !custom.trim()) || phase === "checking"} onClick={tryPicked}>Try</button>
          </div>
        </div>
      )}

      {helpFor && phase !== "ok" && <div className="small sub">Need a key? <button className="link small" onClick={() => void openUrl(helpFor.keyUrl)}>Create a {helpFor.name} key</button> ({helpFor.keyHint})</div>}
    </div>
  );
}
