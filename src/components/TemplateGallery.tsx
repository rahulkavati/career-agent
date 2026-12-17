import { useEffect, useMemo, useState } from "react";
import type { DocTemplate } from "../vendor/resume-docs";
import { DOMAINS, OWN_FILE, templates, thumb } from "../lib/resumeDoc";
import { Icon, Tag } from "./ui";

/** Picks a resume design: the professional templates by field, plus "use my own file as-is". */
export function TemplateGallery({ value, onPick, onClose, title, ownFile }: { value: string; onPick: (id: string) => void; onClose: () => void; title: string; ownFile: string | null }) {
  const [list, setList] = useState<DocTemplate[]>([]);
  const [domain, setDomain] = useState("all");
  const [atsOnly, setAtsOnly] = useState(false);
  const [sel, setSel] = useState(value);
  useEffect(() => { void templates().then(setList); }, []);
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose]);
  const shown = useMemo(() => list.filter((t) => (domain === "all" || t.domains.includes(domain)) && (!atsOnly || t.ats)), [list, domain, atsOnly]);
  const count = (d: string) => list.filter((t) => d === "all" || t.domains.includes(d)).length;

  return (
    <div className="modal-back" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal" role="dialog" aria-modal="true" aria-label="Choose a template">
        <div className="row" style={{ padding: "18px 24px", borderBottom: "1px solid var(--line)", gap: 12 }}>
          <div className="grow">
            <h2 style={{ fontSize: 20, fontWeight: 700, letterSpacing: "-0.02em" }}>Choose a template</h2>
            <div className="small sub">For <b style={{ color: "var(--text)" }}>{title}</b> · professional designs from your resume builder</div>
          </div>
          <button className="btn" onClick={onClose}>Cancel</button>
          <button className="btn btn-primary" onClick={() => onPick(sel)}><Icon name="check" size={14} />Use {sel === OWN_FILE ? "my own file" : list.find((t) => t.id === sel)?.name ?? "template"}</button>
        </div>
        <div className="row wrap" style={{ padding: "14px 24px", gap: 8, borderBottom: "1px solid var(--line-soft)" }}>
          {DOMAINS.filter((d) => count(d.id) > 0).map((d) => <button key={d.id} className="fchip" aria-pressed={domain === d.id} onClick={() => setDomain(d.id)}>{d.label}<span className="n">{count(d.id)}</span></button>)}
          <span style={{ width: 1, height: 20, background: "var(--line)", margin: "0 4px" }} />
          <button className="fchip" aria-pressed={atsOnly} onClick={() => setAtsOnly(!atsOnly)}><Icon name="check" size={12} />ATS-safe only</button>
        </div>
        <div className="pane grow" style={{ padding: 24 }}>
          <div className="tgrid" role="radiogroup" aria-label="Templates">
            <button type="button" role="radio" aria-checked={sel === OWN_FILE} className="tcard" onClick={() => setSel(OWN_FILE)} disabled={!ownFile} title={ownFile ? undefined : "Re-import your resume to keep the original file"}>
              <div className="own-file"><Icon name="file" size={36} stroke={1.4} /><span style={{ fontWeight: 600 }}>Use my own file as-is</span><span className="small" style={{ maxWidth: 170, textAlign: "center", opacity: 0.85 }}>{ownFile ?? "Not available. Re-import your resume to keep the original."}</span></div>
              <div className="row" style={{ padding: "12px 14px", gap: 8 }}><div className="grow"><div style={{ fontWeight: 600 }}>My own file</div><div className="small sub">Sent exactly as you made it</div></div><Tag tone="orange">Default</Tag></div>
            </button>
            {shown.map((t) => (
              <button key={t.id} type="button" role="radio" aria-checked={sel === t.id} className="tcard" onClick={() => setSel(t.id)} onDoubleClick={() => onPick(t.id)} title={t.intendedUse}>
                <div className="shot">
                  <img src={thumb(t.id)} alt="" loading="lazy" />
                  {sel === t.id && <span style={{ position: "absolute", top: 10, right: 10, width: 24, height: 24, borderRadius: "50%", background: "var(--brand)", color: "#fff", display: "inline-flex", alignItems: "center", justifyContent: "center" }}><Icon name="check" size={14} stroke={2.6} /></span>}
                </div>
                <div style={{ padding: "12px 14px" }}>
                  <div className="row" style={{ gap: 8 }}><span className="grow" style={{ fontWeight: 600 }}>{t.name}</span>{t.ats ? <Tag tone="green">ATS-safe</Tag> : <Tag>{t.columns === 2 ? "Two-column" : "Styled"}</Tag>}</div>
                  <div className="small sub" style={{ marginTop: 2, lineHeight: 1.4 }}>{t.intendedUse}</div>
                </div>
              </button>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
