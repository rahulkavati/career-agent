import { useEffect } from "react";
import { listen, type ScanProgress, type Settings } from "./lib/api";
import { useApp } from "./lib/store";
import { applyUi, watchSystemTheme } from "./lib/theme";
import Splash from "./screens/Splash";
import Onboarding from "./screens/Onboarding";
import Setup from "./screens/Setup";
import Shell from "./screens/Shell";

export default function App() {
  const { phase, boot, setScan, toasts } = useApp();
  const ui = useApp((s) => s.settings?.ui);
  useEffect(() => { applyUi(ui); }, [ui]);
  useEffect(() => watchSystemTheme(() => useApp.getState().settings?.ui), []);

  useEffect(() => {
    // The splash only becomes visible if startup takes longer than a second.
    void boot();
    const subs = [
      listen<ScanProgress>("scan-progress", (p) => setScan(p)),
      listen<Settings>("settings-changed", (s) => useApp.setState({ settings: s })),
      listen<null>("jobs-changed", () => useApp.setState((st) => ({ jobsRev: st.jobsRev + 1 }))),
    ];
    return () => subs.forEach((p) => p.then((u) => u()));
  }, [boot, setScan]);

  return (
    <>
      {phase === "splash" && <Splash />}
      {phase === "error" && <Splash error />}
      {phase === "onboarding" && <Onboarding />}
      {phase === "setup" && <Setup />}
      {phase === "app" && <Shell />}
      <div className="toasts" role="status" aria-live="polite">
        {toasts.map((t) => (
          <div key={t.id} className={`toast ${t.tone === "error" ? "error" : ""}`}>
            <span>{t.text}</span>
            {t.action && <button className="toast-action" onClick={() => { t.action!.run(); useApp.getState().dismissToast(t.id); }}>{t.action.label}</button>}
          </div>
        ))}
      </div>
    </>
  );
}
