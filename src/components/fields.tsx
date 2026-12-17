import { useEffect, useId, useLayoutEffect, useRef, useState, type TextareaHTMLAttributes } from "react";
import { suggestPlaces } from "../lib/places";
import { api, type RoleSuggestion } from "../lib/api";
import { useApp } from "../lib/store";
import { Icon, useChipBackspace } from "./ui";

/** A textarea that grows with its text, so long summaries and bullets are never cut off. */
export function AutoTextarea({ value, minRows = 2, style, ...rest }: TextareaHTMLAttributes<HTMLTextAreaElement> & { value: string; minRows?: number }) {
  const ref = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight + 2}px`;
  }, [value]);
  return <textarea ref={ref} rows={minRows} value={value} className="input" style={{ resize: "vertical", overflow: "hidden", lineHeight: 1.55, ...style }} {...rest} />;
}

/** Suggestion list under a text box. Arrow keys move, Enter or Tab picks, Escape closes. */
function useSuggest(text: string, exclude: string[], onPick: (v: string) => void) {
  const [open, setOpen] = useState(false);
  const [i, setI] = useState(0);
  const items = open ? suggestPlaces(text, exclude) : [];
  useEffect(() => setI(0), [text]);
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (!items.length) return false;
    if (e.key === "ArrowDown") { e.preventDefault(); setI((i + 1) % items.length); return true; }
    if (e.key === "ArrowUp") { e.preventDefault(); setI((i - 1 + items.length) % items.length); return true; }
    if ((e.key === "Enter" || e.key === "Tab") && items[i]) { e.preventDefault(); onPick(items[i]); setOpen(false); return true; }
    if (e.key === "Escape") { e.preventDefault(); setOpen(false); return true; }
    return false;
  };
  return { items, i, setI, open, setOpen, onKeyDown };
}

function Menu({ id, items, active, onPick, onHover }: { id: string; items: string[]; active: number; onPick: (v: string) => void; onHover: (i: number) => void }) {
  if (!items.length) return null;
  return (
    <ul id={id} role="listbox" className="suggest">
      {items.map((p, k) => (
        <li key={p} role="option" aria-selected={k === active} onMouseDown={(e) => { e.preventDefault(); onPick(p); }} onMouseEnter={() => onHover(k)}>
          <Icon name={p.startsWith("Remote") ? "globe" : "pin"} size={13} />{p}
        </li>
      ))}
    </ul>
  );
}

/** Several places as chips, with suggestions while typing. Anything typed can still be added as is. */
export function LocationPicker({ values, onChange, placeholder = "Type a city, state or Remote" }: { values: string[]; onChange: (v: string[]) => void; placeholder?: string }) {
  const id = useId();
  const [draft, setDraft] = useState("");
  const add = (v: string) => {
    const x = v.trim().replace(/,$/, "");
    if (x && !values.some((y) => y.toLowerCase() === x.toLowerCase())) onChange([...values, x]);
    setDraft("");
  };
  const s = useSuggest(draft, values, add);
  const bs = useChipBackspace(draft, values, onChange);
  return (
    <div className="row wrap" style={{ gap: 6 }}>
      {values.map((v, i) => (
        <span className={`chip ${bs.armed && i === values.length - 1 ? "armed" : ""}`} key={v}><Icon name={v.toLowerCase().includes("remote") ? "globe" : "pin"} size={12} />{v}<button type="button" aria-label={`Remove ${v}`} onClick={() => onChange(values.filter((x) => x !== v))}>×</button></span>
      ))}
      <div style={{ position: "relative" }}>
        <input className="chip-input" style={{ minWidth: 240 }} aria-label="Add a location" aria-autocomplete="list" aria-controls={id} aria-expanded={s.items.length > 0}
          placeholder={placeholder} value={draft}
          onChange={(e) => { setDraft(e.target.value); s.setOpen(true); }} onFocus={() => s.setOpen(true)} onBlur={() => { s.setOpen(false); bs.disarm(); if (draft.trim()) add(draft); }}
          onKeyDown={(e) => {
            if (s.onKeyDown(e)) return;
            if (e.key === "Enter" || e.key === ",") { e.preventDefault(); add(draft); }
            bs.onKey(e);
          }} />
        <Menu id={id} items={s.items} active={s.i} onPick={add} onHover={s.setI} />
      </div>
    </div>
  );
}

/** One place, with suggestions while typing. */
export function LocationField({ value, onChange, label }: { value: string; onChange: (v: string) => void; label: string }) {
  const id = useId();
  const s = useSuggest(value, [], onChange);
  return (
    <div style={{ position: "relative" }}>
      <input className="input" aria-label={label} aria-autocomplete="list" aria-controls={id} aria-expanded={s.items.length > 0} value={value} placeholder="City, State"
        onChange={(e) => { onChange(e.target.value); s.setOpen(true); }} onBlur={() => s.setOpen(false)} onKeyDown={(e) => void s.onKeyDown(e)} />
      <Menu id={id} items={s.items} active={s.i} onPick={(v) => { onChange(v); s.setOpen(false); }} onHover={s.setI} />
    </div>
  );
}

/** Target roles as chips. Suggests real titles from postings on this computer and common roles while typing;
 *  anything else can be added as the user's own role, which is then suggested first next time. */
export function RolePicker({ values, onChange, placeholder = "Add a role, e.g. Backend Engineer" }: { values: string[]; onChange: (v: string[]) => void; placeholder?: string }) {
  const id = useId();
  const [draft, setDraft] = useState("");
  const [open, setOpen] = useState(false);
  const [items, setItems] = useState<RoleSuggestion[]>([]);
  const [i, setI] = useState(0);
  const bs = useChipBackspace(draft, values, onChange);
  useEffect(() => {
    if (!open) return;
    const t = setTimeout(() => { void api.roleSuggest(draft, values).then((r) => { setItems(r); setI(0); }).catch(() => setItems([])); }, draft ? 90 : 0);
    return () => clearTimeout(t);
  }, [draft, open, values]);
  const typed = draft.trim().replace(/,$/, "");
  const exact = items.some((x) => x.name.toLowerCase() === typed.toLowerCase());
  const options: (RoleSuggestion | { custom: string })[] = [...items, ...(typed && !exact && !values.some((v) => v.toLowerCase() === typed.toLowerCase()) ? [{ custom: typed }] : [])];
  const add = (name: string, custom: boolean) => {
    const x = name.trim();
    if (x && !values.some((y) => y.toLowerCase() === x.toLowerCase())) onChange([...values, x]);
    if (custom && x) {
      // Remembered for next time.
      void useApp.getState().update((s) => (s.prefs.customRoles?.some((r) => r.toLowerCase() === x.toLowerCase()) ? s : { ...s, prefs: { ...s.prefs, customRoles: [...(s.prefs.customRoles ?? []), x] } }));
    }
    setDraft("");
  };
  const pick = (o: RoleSuggestion | { custom: string }) => ("custom" in o ? add(o.custom, true) : add(o.name, o.kind === "mine"));
  const fmt = (n: number) => (n >= 1000 ? `${(n / 1000).toFixed(n >= 10000 ? 0 : 1)}k` : String(n));
  return (
    <div className="row wrap" style={{ gap: 6 }}>
      {values.map((v, k) => (
        <span className={`chip ${bs.armed && k === values.length - 1 ? "armed" : ""}`} key={v}>{v}<button type="button" aria-label={`Remove ${v}`} onClick={() => onChange(values.filter((x) => x !== v))}>×</button></span>
      ))}
      <div style={{ position: "relative" }}>
        <input className="chip-input" style={{ minWidth: 260 }} aria-label="Add a role" aria-autocomplete="list" aria-controls={id} aria-expanded={open && options.length > 0}
          placeholder={placeholder} value={draft}
          onChange={(e) => { setDraft(e.target.value); setOpen(true); }} onFocus={() => setOpen(true)}
          onBlur={() => { setOpen(false); bs.disarm(); }}
          onKeyDown={(e) => {
            if (open && options.length) {
              if (e.key === "ArrowDown") { e.preventDefault(); setI((i + 1) % options.length); return; }
              if (e.key === "ArrowUp") { e.preventDefault(); setI((i - 1 + options.length) % options.length); return; }
              if (e.key === "Escape") { e.preventDefault(); setOpen(false); return; }
              if ((e.key === "Enter" || e.key === "Tab") && options[i] && (typed || e.key === "Enter")) { if (e.key === "Tab" && !typed) return; e.preventDefault(); pick(options[i]); return; }
            }
            if ((e.key === "Enter" || e.key === ",") && typed) { e.preventDefault(); add(typed, !exact); }
            bs.onKey(e);
          }} />
        {open && options.length > 0 && (
          <ul id={id} role="listbox" className="suggest role-suggest">
            {!typed && <li className="suggest-head" aria-hidden>Suggested for you</li>}
            {options.map((o, k) => "custom" in o ? (
              <li key="__custom" role="option" aria-selected={k === i} className="suggest-custom" onMouseDown={(e) => { e.preventDefault(); pick(o); }} onMouseEnter={() => setI(k)}>
                <Icon name="plus" size={13} /><span className="grow">Add “{o.custom}” as your own role</span><span className="suggest-tag">Saved for next time</span>
              </li>
            ) : (
              <li key={o.name} role="option" aria-selected={k === i} onMouseDown={(e) => { e.preventDefault(); pick(o); }} onMouseEnter={() => setI(k)}>
                <Icon name={o.kind === "mine" ? "star" : "jobs"} size={13} /><span className="grow">{o.name}</span>
                {o.kind === "mine" ? <span className="suggest-tag">Yours</span> : o.postings > 0 ? <span className="suggest-n" title={`${o.postings} open postings on this computer use this title`}>{fmt(o.postings)} postings</span> : null}
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
