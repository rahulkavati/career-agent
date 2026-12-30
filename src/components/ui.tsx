import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";

const PATHS = {
  today: <path d="M4 11l8-7 8 7v9h-5v-6H9v6H4z" />,
  jobs: <><rect x="3" y="7" width="18" height="13" rx="2" /><path d="M9 7V5h6v2M3 13h18" /></>,
  resumes: <><path d="M6 3h8l4 4v14H6z" /><path d="M14 3v4h4M9 12h6M9 16h6" /></>,
  apps: <path d="M4 6h16M4 12h16M4 18h10" />,
  assistant: <path d="M4 5h16v11H9l-5 4z" />,
  settings: <><path d="M4 7h9M17 7h3M4 17h3M11 17h9" /><circle cx="15" cy="7" r="2" /><circle cx="9" cy="17" r="2" /></>,
  search: <><circle cx="11" cy="11" r="6" /><path d="M20 20l-4.5-4.5" /></>,
  lock: <><rect x="5" y="11" width="14" height="9" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></>,
  check: <path d="M5 12.5l4.5 4.5L19 7.5" />,
  arrow: <path d="M5 12h14M13 6l6 6-6 6" />,
  back: <path d="M15 6l-6 6 6 6" />,
  pause: <path d="M9 6v12M15 6v12" />,
  play: <path d="M8 5l11 7-11 7z" />,
  mail: <><rect x="3" y="5" width="18" height="14" rx="2" /><path d="M3 7l9 6 9-6" /></>,
  spark: <path d="M12 3v4M12 17v4M3 12h4M17 12h4M6 6l2.5 2.5M15.5 15.5L18 18M6 18l2.5-2.5M15.5 8.5L18 6" />,
  alert: <><path d="M12 4l9 16H3z" /><path d="M12 10v4M12 17.5v.5" /></>,
  plus: <path d="M12 5v14M5 12h14" />,
  external: <><path d="M14 4h6v6M20 4l-9 9" /><path d="M18 14v5H5V6h5" /></>,
  download: <><path d="M12 4v11M7 10l5 5 5-5" /><path d="M5 20h14" /></>,
  x: <path d="M6 6l12 12M18 6L6 18" />,
  refresh: <><path d="M20 11a8 8 0 1 0-2.3 5.7" /><path d="M20 5v6h-6" /></>,
  file: <><path d="M6 3h8l4 4v14H6z" /><path d="M14 3v4h4" /></>,
  profile: <><circle cx="12" cy="8" r="4" /><path d="M4 20c1.5-4 5-5.5 8-5.5s6.5 1.5 8 5.5" /></>,
  prefs: <><path d="M4 7h9M17 7h3M4 17h3M11 17h9" /><circle cx="15" cy="7" r="2" /><circle cx="9" cy="17" r="2" /></>,
  companies: <path d="M4 21V5l8-2v18M12 9h8v12M7 8h2M7 12h2M7 16h2M15 13h2M15 17h2" />,
  gear: <><circle cx="12" cy="12" r="3" /><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1" /></>,
  grid: <><rect x="4" y="4" width="7" height="7" rx="1.5" /><rect x="13" y="4" width="7" height="7" rx="1.5" /><rect x="4" y="13" width="7" height="7" rx="1.5" /><rect x="13" y="13" width="7" height="7" rx="1.5" /></>,
  list: <path d="M9 6h11M9 12h11M9 18h11M4 6h1M4 12h1M4 18h1" />,
  bookmark: <path d="M6 3h12v18l-6-4-6 4z" />,
  pin: <><path d="M12 21s7-6.2 7-11.5A7 7 0 0 0 5 9.5C5 14.8 12 21 12 21z" /><circle cx="12" cy="9.5" r="2.5" /></>,
  dollar: <path d="M12 3v18M16.5 7.5c-.8-1.3-2.5-2-4.5-2-2.5 0-4 1.2-4 3s1.5 2.6 4 3.2 4.5 1.4 4.5 3.3-1.8 3.3-4.5 3.3c-2.2 0-4-.8-4.8-2.3" />,
  clock: <><circle cx="12" cy="12" r="9" /><path d="M12 7v5l3 2" /></>,
  bolt: <path d="M13 3L5 14h6l-1 7 8-11h-6z" />,
  star: <path d="M12 3l2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1L3.2 9.5l6.1-.9z" />,
  edit: <path d="M4 20h4L19 9l-4-4L4 16z" />,
  sun: <><circle cx="12" cy="12" r="4" /><path d="M12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.5 1.5M17.5 17.5L19 19M5 19l1.5-1.5M17.5 6.5L19 5" /></>,
  moon: <path d="M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5z" />,
  monitor: <><rect x="3" y="4" width="18" height="12" rx="2" /><path d="M8 20h8M12 16v4" /></>,
  forward: <path d="M9 6l6 6-6 6" />,
  chev: <path d="M6 9l6 6 6-6" />,
  up: <path d="M6 15l6-6 6 6" />,
  phone: <path d="M5 4h4l2 5-2.5 1.5a11 11 0 0 0 5 5L15 13l5 2v4a2 2 0 0 1-2 2A16 16 0 0 1 3 6a2 2 0 0 1 2-2" />,
  filter: <path d="M4 5h16l-6 8v6l-4-2v-4z" />,
  sidebar: <><rect x="3" y="4" width="18" height="16" rx="2" /><path d="M9 4v16" /></>,
  trash: <><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" /></>,
  copy: <><rect x="8" y="8" width="12" height="12" rx="2" /><path d="M16 8V4H4v12h4" /></>,
  print: <><path d="M7 9V3h10v6" /><rect x="3" y="9" width="18" height="8" rx="2" /><path d="M7 14h10v7H7z" /></>,
  globe: <><circle cx="12" cy="12" r="9" /><path d="M3 12h18M12 3c3 3.5 3 14.5 0 18M12 3c-3 3.5-3 14.5 0 18" /></>,
  flame: <path d="M12 3c1 4 5 5.5 5 10a5 5 0 0 1-10 0c0-2.5 1.5-4 2.5-5 .3 2 1.5 3 2.5 3 0-3-1-5 0-8z" />,
  upload: <><path d="M12 16V5M7 10l5-5 5 5" /><path d="M5 20h14" /></>,
} as const;

export type IconName = keyof typeof PATHS;

export function Icon({ name, size = 16, stroke = 1.75, fill = "none" }: { name: IconName; size?: number; stroke?: number; fill?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill={fill} stroke="currentColor" strokeWidth={stroke} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {PATHS[name]}
    </svg>
  );
}

export function Tag({ tone = "gray", children }: { tone?: "gray" | "green" | "blue" | "yellow" | "red" | "orange"; children: ReactNode }) {
  return <span className={`tag tag-${tone}`}>{children}</span>;
}

export function Segmented<T extends string>({ label, options, value, onChange }: { label: string; options: { value: T; label: string }[]; value: T[]; onChange: (v: T) => void }) {
  return (
    <div className="seg" role="group" aria-label={label}>
      {options.map((o) => (
        <button key={o.value} type="button" role="checkbox" aria-checked={value.includes(o.value)} onClick={() => onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

/**
 * Backspace in an empty chip field: the first press only marks the last chip, a second separate press removes it.
 * Holding Backspace down while deleting text never removes chips.
 */
export function useChipBackspace(draft: string, values: string[], onChange: (v: string[]) => void) {
  const [armed, setArmed] = useState(false);
  const onKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "Backspace") { if (armed) setArmed(false); return; }
    if (draft || !values.length || e.repeat) return;
    if (armed) { onChange(values.slice(0, -1)); setArmed(false); } else setArmed(true);
  };
  return { armed: armed && !draft, onKey, disarm: () => setArmed(false) };
}

/** Editable list of short values. Enter or comma adds; Backspace twice on an empty field removes the last one. */
export function Chips({ label, values, onChange, placeholder = "Add" }: { label: string; values: string[]; onChange: (v: string[]) => void; placeholder?: string }) {
  const [draft, setDraft] = useState("");
  const bs = useChipBackspace(draft, values, onChange);
  const add = () => {
    const v = draft.trim().replace(/,$/, "");
    if (v && !values.some((x) => x.toLowerCase() === v.toLowerCase())) onChange([...values, v]);
    setDraft("");
  };
  return (
    <div className="row wrap" style={{ gap: 6 }}>
      {values.map((v, i) => (
        <span className={`chip ${bs.armed && i === values.length - 1 ? "armed" : ""}`} key={v}>
          {v}
          <button type="button" aria-label={`Remove ${v}`} onClick={() => onChange(values.filter((x) => x !== v))}>×</button>
        </span>
      ))}
      <input
        className="chip-input"
        aria-label={label}
        placeholder={placeholder}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => { add(); bs.disarm(); }}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === ",") { e.preventDefault(); add(); }
          bs.onKey(e);
        }}
      />
    </div>
  );
}

export function Option({ name, value, checked, onChange, title, desc }: { name: string; value: string; checked: boolean; onChange: (v: string) => void; title: string; desc?: string }) {
  return (
    <label className="option">
      <input type="radio" name={name} value={value} checked={checked} onChange={() => onChange(value)} />
      <span>
        <span className="option-title">{title}</span>
        {desc && <span className="option-desc">{desc}</span>}
      </span>
    </label>
  );
}

export function Empty({ title, children, action }: { title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="stack" style={{ alignItems: "flex-start", gap: 8, padding: "28px 20px" }}>
      <div className="h2">{title}</div>
      {children && <p className="sub" style={{ maxWidth: "60ch" }}>{children}</p>}
      {action && <div style={{ marginTop: 6 }}>{action}</div>}
    </div>
  );
}

export function SkeletonRows({ n = 4 }: { n?: number }) {
  return (
    <div className="stack" style={{ gap: 14, padding: 18 }} aria-hidden="true">
      {Array.from({ length: n }, (_, i) => (
        <div key={i} className="row" style={{ gap: 14 }}>
          <div className="skeleton" style={{ width: 32, height: 16 }} />
          <div className="stack grow" style={{ gap: 6 }}>
            <div className="skeleton" style={{ width: "45%", height: 12 }} />
            <div className="skeleton" style={{ width: "30%", height: 10 }} />
          </div>
        </div>
      ))}
    </div>
  );
}

export function severityTone(s: string) {
  return s === "fix" ? "red" : s === "improve" ? "yellow" : "gray";
}
export const severityLabel = (s: string) => (s === "fix" ? "Fix" : s === "improve" ? "Improve" : "Optional");

/** A soft, consistent company mark (no real logos are fetched). */
export function Logo({ name, size = 40 }: { name: string; size?: number }) {
  const letters = name.replace(/[^A-Za-z0-9 ]/g, "").split(/\s+/).filter(Boolean);
  const ab = (letters.length > 1 ? letters[0][0] + letters[1][0] : (letters[0] ?? "?").slice(0, 2)).toUpperCase();
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) % 360;
  return (
    <span className="logo" aria-hidden="true" style={{ width: size, height: size, borderRadius: size / 4, fontSize: size * 0.36, background: `hsl(${h} 55% var(--logo-l, 92%))`, color: `hsl(${h} 50% var(--logo-t, 32%))` }}>{ab}</span>
  );
}

export function MatchRing({ value, size = 44 }: { value: number; size?: number }) {
  const r = (size - 6) / 2;
  const c = 2 * Math.PI * r;
  const col = value >= 85 ? "var(--brand)" : value >= 70 ? "var(--green)" : "var(--faint)";
  return (
    <span role="img" aria-label={`${value}% match`} style={{ position: "relative", width: size, height: size, flexShrink: 0, display: "inline-flex", alignItems: "center", justifyContent: "center" }}>
      <svg width={size} height={size} style={{ position: "absolute", inset: 0, transform: "rotate(-90deg)" }}>
        <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="var(--line-soft)" strokeWidth="4" />
        <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke={col} strokeWidth="4" strokeLinecap="round" strokeDasharray={c} strokeDashoffset={c * (1 - Math.max(0, Math.min(100, value)) / 100)} />
      </svg>
      <span className="num" style={{ fontSize: size < 48 ? 11.5 : 13, fontWeight: 600 }}>{value}</span>
    </span>
  );
}

export function Switch({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return <button type="button" role="switch" aria-checked={on} aria-label={label} className="switch" onClick={() => onChange(!on)} />;
}

/**
 * A section people can fold away to shorten a long page. Its content stays in the page while closed (so forms keep
 * their values and checks): when a field inside fails validation, or `error` is set, the section opens and the first
 * problem gets focus. The open state is remembered per `id`.
 */
export function Collapsible({ id, title, summary, defaultOpen = true, error, actions, children, className = "" }: {
  id: string; title: ReactNode; summary?: ReactNode; defaultOpen?: boolean; error?: boolean; actions?: ReactNode; children: ReactNode; className?: string;
}) {
  const key = `fold.${id}`;
  const [open, setOpenRaw] = useState<boolean>(() => { try { const v = localStorage.getItem(key); return v == null ? defaultOpen : v === "1"; } catch { return defaultOpen; } });
  const setOpen = (v: boolean) => { setOpenRaw(v); try { localStorage.setItem(key, v ? "1" : "0"); } catch { /* storage unavailable */ } };
  const body = useRef<HTMLDivElement>(null);
  const reveal = (target?: Element | null) => {
    setOpenRaw(true);
    requestAnimationFrame(() => {
      const el = (target ?? body.current?.querySelector('[aria-invalid="true"], .error-text, :invalid')) as HTMLElement | null;
      if (!el) return;
      el.scrollIntoView({ block: "center" });
      if (typeof el.focus === "function") el.focus({ preventScroll: true });
    });
  };
  // A problem present when the page opens only unfolds its section; one that appears later (a failed save) also
  // moves focus to it.
  const mounted = useRef(false);
  useEffect(() => {
    if (error) { if (mounted.current) reveal(); else setOpenRaw(true); }
    mounted.current = true;
  }, [error]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const el = body.current;
    if (!el) return;
    const onInvalid = (e: Event) => reveal(e.target as Element);
    el.addEventListener("invalid", onInvalid, true);
    return () => el.removeEventListener("invalid", onInvalid, true);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const bodyId = `fold-${id}`;
  return (
    <section className={`fold ${open ? "open" : ""} ${className}`}>
      <div className="fold-head">
        <button type="button" className="fold-toggle" aria-expanded={open} aria-controls={bodyId} onClick={() => setOpen(!open)}>
          <span className="fold-chev"><Icon name="chev" size={14} /></span>
          <span className="fold-title">{title}</span>
          {!open && summary != null && <span className="fold-summary small sub ellipsis">{summary}</span>}
        </button>
        {actions && <div className="fold-actions">{actions}</div>}
      </div>
      <div id={bodyId} ref={body} className="fold-body" hidden={!open}>{children}</div>
    </section>
  );
}
