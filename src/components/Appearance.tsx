import { useApp } from "../lib/store";
import { api, type UiSettings } from "../lib/api";
import { isMac } from "../lib/native";
import { Icon, Switch, type IconName } from "./ui";

const L = { bg: "#fafaf8", side: "#f3f2ef", surf: "#ffffff", line: "#e9e7e3", text: "#1a1918", btn: "#c8410a", brand: "#f2622a" };
const D = { bg: "#141312", side: "#1a1918", surf: "#201f1d", line: "#2f2d2a", text: "#f2f0ec", btn: "#f2692b", brand: "#f2692b" };

function Mini({ c }: { c: typeof L }) {
  return (
    <div style={{ height: "100%", display: "flex", background: c.bg }}>
      <div style={{ width: "30%", background: c.side, borderRight: `1px solid ${c.line}`, padding: "8px 6px", display: "flex", flexDirection: "column", gap: 5 }}>
        <span style={{ height: 6, width: "70%", borderRadius: 3, background: c.brand }} />
        <span style={{ height: 5, borderRadius: 3, background: c.line }} /><span style={{ height: 5, width: "80%", borderRadius: 3, background: c.line }} />
      </div>
      <div style={{ flexGrow: 1, padding: 8, display: "flex", flexDirection: "column", gap: 6 }}>
        <span style={{ height: 7, width: "60%", borderRadius: 3, background: c.text, opacity: 0.8 }} />
        <span style={{ flexGrow: 1, borderRadius: 5, background: c.surf, border: `1px solid ${c.line}` }} />
        <span style={{ height: 12, width: "45%", borderRadius: 4, background: c.btn }} />
      </div>
    </div>
  );
}

const THEMES: { id: UiSettings["theme"]; label: string; icon: IconName }[] = [
  { id: "system", label: "System", icon: "monitor" }, { id: "light", label: "Light", icon: "sun" }, { id: "dark", label: "Dark", icon: "moon" },
];

export function ThemePicker() {
  const { settings, update } = useApp();
  const cur = settings?.ui.theme ?? "system";
  return (
    <div className="row" style={{ gap: 14, alignItems: "stretch" }} role="radiogroup" aria-label="Theme">
      {THEMES.map((t) => (
        <button key={t.id} type="button" role="radio" aria-checked={cur === t.id} className="theme-card" onClick={() => void update((s) => ({ ...s, ui: { ...s.ui, theme: t.id, appearanceChosen: true } }))}>
          <div style={{ height: 110, borderBottom: "1px solid var(--line)" }}>
            {t.id === "light" ? <Mini c={L} /> : t.id === "dark" ? <Mini c={D} /> : <div style={{ display: "flex", height: "100%" }}><div style={{ width: "50%", overflow: "hidden" }}><Mini c={L} /></div><div style={{ width: "50%", overflow: "hidden" }}><Mini c={D} /></div></div>}
          </div>
          <div className="row" style={{ gap: 8, padding: "10px 12px", fontSize: 13.5, fontWeight: 600 }}>
            <span className={`radio ${cur === t.id ? "on" : ""}`} /><Icon name={t.icon} size={15} />{t.label}
          </div>
        </button>
      ))}
    </div>
  );
}

const ACCENTS = [["orange", "#F2622A"], ["blue", "#3B7BF0"], ["green", "#26965A"], ["violet", "#7F55E6"], ["graphite", "#55524D"]] as const;

export function AppearanceSection() {
  const { settings, update } = useApp();
  const ui = settings!.ui;
  const set = (patch: Partial<UiSettings>) => void update((s) => ({ ...s, ui: { ...s.ui, ...patch } }));
  return (
    <>
      <section className="card card-pad stack" style={{ gap: 14 }}>
        <div><h2 className="h2">Theme</h2><p className="small sub">System follows your {navigator.userAgent.includes("Mac") ? "Mac" : "Windows"} setting.</p></div>
        <ThemePicker />
      </section>
      <section className="card card-pad row" style={{ gap: 16 }}>
        <div className="grow"><h2 className="h2">Accent color</h2><p className="small sub">Orange is the default.</p></div>
        <div className="row" style={{ gap: 10 }} role="radiogroup" aria-label="Accent color">
          {ACCENTS.map(([id, c]) => (
            <button key={id} type="button" role="radio" aria-checked={ui.accent === id} aria-label={id} title={id[0].toUpperCase() + id.slice(1)} onClick={() => set({ accent: id })}
              style={{ width: 28, height: 28, borderRadius: "50%", border: 0, cursor: "pointer", background: c, boxShadow: ui.accent === id ? `0 0 0 2px var(--surface), 0 0 0 4px ${c}` : undefined }} />
          ))}
        </div>
      </section>
      <section className="card card-pad row" style={{ gap: 16 }}>
        <div className="grow">
          <h2 className="h2">Floating button</h2>
          <p className="small sub">The small Career Agent button that floats above other windows. Drop a job link on it to apply. {isMac ? "⌘⇧J" : "Ctrl+Shift+J"} opens it.</p>
        </div>
        <Switch on={!ui.hideBubble} label="Show the floating button" onChange={(on) => { void api.bubbleShow(on).then(() => set({ hideBubble: !on })); }} />
      </section>
      <section className="card card-pad row" style={{ gap: 16 }}>
        <div className="grow"><h2 className="h2">Density</h2><p className="small sub">Compact fits more on small laptop screens.</p></div>
        <div className="seg" role="radiogroup" aria-label="Density">
          {["comfortable", "compact"].map((d) => <button key={d} role="radio" aria-checked={ui.density === d} onClick={() => set({ density: d })}>{d[0].toUpperCase() + d.slice(1)}</button>)}
        </div>
      </section>
    </>
  );
}
