import { useEffect, useState } from "react";
import { Icon } from "../components/ui";
import { useApp } from "../lib/store";
import { ThemePicker } from "../components/Appearance";

export function Mark({ size = 20 }: { size?: number }) {
  return (
    <span className="brand-mark" style={{ width: size, height: size, borderRadius: size / 4 }} aria-hidden="true">
      <svg width={size * 0.62} height={size * 0.62} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="3" strokeLinecap="round">
        <path d="M18 7.5A8 8 0 1 0 18 16.5" />
        <circle cx="15.5" cy="12" r="1.6" fill="currentColor" stroke="none" />
      </svg>
    </span>
  );
}

const STEPS = 4;

export default function Onboarding() {
  const [i, setI] = useState(0);
  const [dir, setDir] = useState(1);
  const { update, setPhase } = useApp();
  const next = async () => {
    if (i < STEPS - 1) { setDir(1); setI(i + 1); return; }
    await update((s) => ({ ...s, onboardingDone: true, ui: { ...s.ui, appearanceChosen: true } }));
    setPhase("setup");
  };
  const back = () => { if (i > 0) { setDir(-1); setI(i - 1); } };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Enter" && !(e.target as HTMLElement).closest?.("[role=radiogroup]")) { e.preventDefault(); void next(); }
      if (e.key === "Escape") back();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  return (
    <div className="stack" style={{ height: "100%" }}>
      <div className="row" style={{ height: 56, padding: "0 32px" }} data-tauri-drag-region>
        <div className="brand" style={{ marginLeft: "var(--mac-inset, 0)" }}><Mark /> Career Agent</div>
      </div>
      <div className="grow stack" style={{ justifyContent: "center", padding: "0 max(80px, 12vw)" }}>
        <div key={i} style={{ animation: `${dir > 0 ? "rise" : "rise"} 220ms var(--ease)`, maxWidth: 860 }}>
          {i === 0 && (
            <>
              <h1 style={{ fontSize: 40, fontWeight: 600, letterSpacing: "-0.03em", lineHeight: 1.1, maxWidth: "16ch" }}>Your job search, run from your own computer.</h1>
              <p style={{ marginTop: 18, fontSize: 16, color: "var(--text-2)", maxWidth: "54ch" }}>
                Career Agent finds roles that fit you, tailors your resume, and keeps your applications organized. Nothing is sent without your approval.
              </p>
              <p className="small sub" style={{ marginTop: 28 }}>Setup takes about 5 minutes. Press <kbd>Enter</kbd> to continue.</p>
            </>
          )}
          {i === 1 && (
            <>
              <h1 className="h1" style={{ fontSize: 30 }}>How it works</h1>
              <ol className="row" style={{ listStyle: "none", padding: 0, margin: "28px 0 0", gap: 14, alignItems: "stretch" }}>
                {[
                  ["1", "It finds jobs", "Checks company career pages on a schedule you choose."],
                  ["2", "It prepares", "Scores each match and tailors your resume to the job."],
                  ["3", "You approve", "Nothing is submitted or sent until you say yes."],
                ].map(([n, t, d], k) => (
                  <li key={n} className="card stack" style={{ flex: "1 1 0", padding: "22px 20px", gap: 8, border: k === 2 ? "2px solid var(--brand)" : undefined }}>
                    <span className="num small sub">{n}</span>
                    <span style={{ fontSize: 17, fontWeight: 600, letterSpacing: "-0.01em" }}>{t}</span>
                    <span style={{ fontSize: 13.5, color: "var(--text-2)" }}>{d}</span>
                  </li>
                ))}
              </ol>
            </>
          )}
          {i === 2 && (
            <>
              <h1 className="h1" style={{ fontSize: 30 }}>Your data stays on this computer</h1>
              <p style={{ marginTop: 10, color: "var(--text-2)" }}>There is no Career Agent account and no Career Agent server.</p>
              <div className="row" style={{ gap: 14, marginTop: 26, alignItems: "stretch" }}>
                <section className="card card-pad grow">
                  <h2 className="h2" style={{ fontSize: 14, marginBottom: 6 }}>Stored here</h2>
                  {["Profile and resumes", "Jobs and applications", "Your AI key, in the system keychain"].map((t) => (
                    <div key={t} className="row" style={{ padding: "6px 0", alignItems: "flex-start" }}><span style={{ color: "var(--green)", paddingTop: 2 }}><Icon name="check" size={14} stroke={2} /></span>{t}</div>
                  ))}
                </section>
                <section className="card card-pad grow">
                  <h2 className="h2" style={{ fontSize: 14, marginBottom: 6 }}>Sent to your AI provider</h2>
                  {["Only the text each task needs", "Using your own key, billed to you", "Every request is in the activity log"].map((t) => (
                    <div key={t} className="row" style={{ padding: "6px 0", alignItems: "flex-start" }}><span style={{ color: "var(--blue)", paddingTop: 2 }}><Icon name="arrow" size={14} stroke={2} /></span>{t}</div>
                  ))}
                </section>
              </div>
            </>
          )}
          {i === 3 && (
            <>
              <h1 className="h1" style={{ fontSize: 30 }}>Pick how Career Agent looks</h1>
              <p style={{ marginTop: 10, color: "var(--text-2)" }}>You can change this any time in Settings.</p>
              <div style={{ marginTop: 26, maxWidth: 640 }}><ThemePicker /></div>
            </>
          )}
        </div>
      </div>
      <div className="row" style={{ padding: "20px 32px", borderTop: "1px solid var(--line)" }}>
        <div className="row" style={{ gap: 6 }} aria-label={`Step ${i + 1} of ${STEPS}`}>
          {Array.from({ length: STEPS }, (_, k) => (
            <span key={k} style={{ width: k === i ? 18 : 6, height: 6, borderRadius: 3, background: k <= i ? "var(--brand)" : "var(--line-strong)", transition: "width 200ms var(--ease)" }} />
          ))}
        </div>
        <span className="grow" />
        {i > 0 && <button className="btn" onClick={back}>Back</button>}
        <button className="btn btn-primary" onClick={() => void next()} autoFocus>
          {i === 0 ? "Get started" : i === STEPS - 1 ? "Set up" : "Continue"} <Icon name="arrow" size={14} />
        </button>
      </div>
    </div>
  );
}
