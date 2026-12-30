import { useState } from "react";
import type { Experience, Profile } from "../lib/api";
import { Chips, Icon } from "../components/ui";
import { AutoTextarea, LocationField } from "../components/fields";

const DATE_RE = /^(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Sept|Oct|Nov|Dec)[a-z]* \d{4}$|^\d{4}$|^Present$/i;

export function ProfileEditor({ value: p, onChange, only }: { value: Profile; onChange: (p: Profile) => void; only?: "experience" }) {
  const [open, setOpen] = useState<number | null>(null);
  const set = (patch: Partial<Profile>) => onChange({ ...p, ...patch });
  const setExp = (i: number, patch: Partial<Experience>) => set({ experience: p.experience.map((e, k) => (k === i ? { ...e, ...patch } : e)) });
  const field = (id: keyof Profile, label: string) => (
    <div className="grow">
      <label className="label" htmlFor={`p-${id}`}>{label}</label>
      <input id={`p-${id}`} className="input" value={String(p[id] ?? "")} onChange={(e) => set({ [id]: e.target.value } as Partial<Profile>)} />
    </div>
  );
  return (
    <div className="stack" style={{ gap: 20 }}>
      {!only && <>
      <div className="row" style={{ gap: 12 }}>{field("name", "Name")}{field("email", "Email")}{field("phone", "Phone")}</div>
      <div className="row" style={{ gap: 12 }}>{field("headline", "Current title")}<div className="grow"><label className="label">Location</label><LocationField label="Location" value={p.location} onChange={(location) => set({ location })} /></div></div>
      <div className="row" style={{ gap: 12 }}>
        <div className="grow" style={{ flex: 3 }}><label className="label" htmlFor="p-address">Street address <span className="sub">(only for forms that ask)</span></label><input id="p-address" className="input" autoComplete="street-address" value={p.address ?? ""} onChange={(e) => set({ address: e.target.value })} /></div>
        <div className="grow" style={{ flex: 1 }}><label className="label" htmlFor="p-postal">ZIP / postal code</label><input id="p-postal" className="input" autoComplete="postal-code" value={p.postal ?? ""} onChange={(e) => set({ postal: e.target.value })} /></div>
      </div>
      <div>
        <label className="label" htmlFor="p-summary">Summary</label>
        <AutoTextarea id="p-summary" minRows={2} value={p.summary} onChange={(e) => set({ summary: e.target.value })} />
      </div>
      </>}
      <section className="card" style={{ padding: "12px 18px 4px" }}>
        <div className="row" style={{ marginBottom: 4 }}><h2 className="h2" style={{ fontSize: 14 }}>Experience</h2><span className="grow" /><span className="small sub">{p.experience.length} roles</span></div>
        <div className="divide">
          {p.experience.map((e, i) => {
            const badDates = !DATE_RE.test(e.start.trim()) || !DATE_RE.test(e.end.trim());
            return (
              <div key={i} style={{ padding: "10px 0" }}>
                <div className="row">
                  <div className="grow">
                    <div style={{ fontWeight: 500, fontSize: 13.5 }}>{e.title || "Untitled role"}</div>
                    <div className="small sub">{e.company} · {e.start} – {e.end}</div>
                  </div>
                  {badDates && <span className="row small" style={{ gap: 5, color: "var(--yellow)" }}><Icon name="alert" size={12} />Check dates</span>}
                  <button className="btn btn-sm" aria-expanded={open === i} onClick={() => setOpen(open === i ? null : i)}>{open === i ? "Done" : "Edit"}</button>
                </div>
                {open === i && (
                  <div className="stack enter" style={{ gap: 10, marginTop: 12 }}>
                    <div className="row" style={{ gap: 10 }}>
                      <input aria-label="Title" className="input" value={e.title} onChange={(x) => setExp(i, { title: x.target.value })} />
                      <input aria-label="Company" className="input" value={e.company} onChange={(x) => setExp(i, { company: x.target.value })} />
                      <input aria-label="Start" className="input" style={{ width: 130 }} value={e.start} placeholder="Mar 2023" onChange={(x) => setExp(i, { start: x.target.value })} />
                      <input aria-label="End" className="input" style={{ width: 130 }} value={e.end} placeholder="Present" onChange={(x) => setExp(i, { end: x.target.value })} />
                    </div>
                    <label className="small sub" htmlFor={`b-${i}`}>Bullets, one per line</label>
                    <AutoTextarea id={`b-${i}`} minRows={3} value={e.bullets.join("\n")} onChange={(x) => setExp(i, { bullets: x.target.value.split("\n") })} onBlur={() => setExp(i, { bullets: e.bullets.map((b) => b.trim()).filter(Boolean) })} />
                    <div><button className="btn btn-sm" onClick={() => { set({ experience: p.experience.filter((_, k) => k !== i) }); setOpen(null); }}>Remove role</button></div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
        <div style={{ padding: "8px 0 12px" }}>
          <button className="btn btn-sm" onClick={() => { set({ experience: [...p.experience, { title: "", company: "", location: "", start: "", end: "Present", bullets: [] }] }); setOpen(p.experience.length); }}><Icon name="plus" size={12} />Add role</button>
        </div>
      </section>
      {!only && <section>
        <h2 className="label">Skills</h2>
        <Chips label="Add a skill" values={p.skills} onChange={(skills) => set({ skills })} placeholder="Add skill" />
      </section>}
    </div>
  );
}
