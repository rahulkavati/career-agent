import { useEffect, useState } from "react";
import { useApp } from "../lib/store";
import { Mark } from "./Onboarding";

export default function Splash({ error = false }: { error?: boolean }) {
  const bootError = useApp((s) => s.bootError);
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    const t = setTimeout(() => setSlow(true), 1000);
    return () => clearTimeout(t);
  }, []);
  return (
    <div className="stack" style={{ height: "100%", alignItems: "center", justifyContent: "center", gap: 22 }} data-tauri-drag-region>
      <div className="row" style={{ gap: 10, fontWeight: 600, fontSize: 20, letterSpacing: "-0.02em" }}>
        <Mark size={30} /> Career Agent
      </div>
      {error ? (
        <div className="stack" style={{ alignItems: "center", gap: 12, maxWidth: 420, textAlign: "center" }}>
          <p className="sub">Your data could not be opened. {bootError}</p>
          <button className="btn" onClick={() => location.reload()}>Try again</button>
        </div>
      ) : (
        <div className="progress" style={{ width: 120, visibility: slow ? "visible" : "hidden" }} role="progressbar" aria-label="Opening your data">
          <div style={{ width: "60%" }} />
        </div>
      )}
    </div>
  );
}
