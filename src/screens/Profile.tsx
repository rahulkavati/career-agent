import { useCallback, useEffect, useLayoutEffect, useMemo, useState } from "react";
import { useSectionScroll } from "../lib/scroll";
import { api, type AtsReport, type Change, type Education, type Experience, type OriginalFile, type Profile, type Project, type Publication, type ResumeRow } from "../lib/api";
import { useApp } from "../lib/store";
import { ago } from "../lib/format";
import { OWN_FILE, templateName, templates, thumb } from "../lib/resumeDoc";
import type { DocTemplate } from "../vendor/resume-docs";
import { Chips, Collapsible, Empty, Icon, Logo, Tag, severityLabel, severityTone, type IconName } from "../components/ui";
import { AnswersTab } from "../components/Answers";
import { ResumeEditor } from "../components/ResumeEditor";
import { TemplateGallery } from "../components/TemplateGallery";
import { AutoTextarea, LocationField } from "../components/fields";
import { FormGroup, FormRow, Sheet } from "../components/Sheet";

type Tab = "profile" | "resumes" | "answers";

const EXP_PREVIEW = 3, CONTACT_PREVIEW = 3, SKILL_PREVIEW = 24;

function strength(p: Profile): { pct: number; tips: { done: boolean; text: string; fix: string }[] } {
  const tips = [
    { done: !!p.name && !!p.email, text: "Name and email", fix: "basics" },
    { done: !!p.phone, text: "Phone number", fix: "basics" },
    { done: p.links.length > 0, text: "LinkedIn or portfolio link", fix: "basics" },
    { done: p.summary.trim().split(/\s+/).length >= 20, text: "A short summary", fix: "summary" },
    { done: p.experience.length > 0 && p.experience.every((e) => e.bullets.length >= 2), text: "Two or more bullets per role", fix: "experience" },
    { done: p.skills.length >= 6, text: "Six or more skills", fix: "skills" },
    { done: p.education.length > 0, text: "Education", fix: "education" },
  ];
  return { pct: Math.round((tips.filter((t) => t.done).length / tips.length) * 100), tips };
}

const linkIcon = (l: string): IconName => (/linkedin/i.test(l) ? "profile" : /github/i.test(l) ? "file" : "globe");
const isPresent = (end: string) => /present|current|now/i.test(end);

export default function ProfileView() {
  const { update, fail, toast, setPhase } = useApp();
  const [tab, setTab] = useState<Tab>("profile");
  const [expAll, setExpAll] = useState(false);
  const [doneShown, setDoneShown] = useState(false);
  const [contactsAll, setContactsAll] = useState(false);
  const [skillsAll, setSkillsAll] = useState(false);
  // Each tab keeps its own place: coming back to a tab returns to where it was left.
  const tabBody = useSectionScroll<HTMLDivElement>(tab, { remember: true });
  const [p, setP] = useState<Profile | null>(null);
  const [rows, setRows] = useState<ResumeRow[] | null>(null);
  const [original, setOriginal] = useState<OriginalFile | null>(null);
  const [ats, setAts] = useState<AtsReport | null>(null);
  const [list, setList] = useState<DocTemplate[] | null>(null);
  const [sheet, setSheet] = useState<{ kind: "basics" | "summary" | "skills" } | { kind: "exp" | "edu" | "proj" | "pub"; index: number } | null>(null);

  const load = useCallback(async () => {
    const [prof, r, o] = await Promise.all([api.getProfile(), api.resumes(), api.originalResume().catch(() => null)]);
    setP(prof); setRows(r); setOriginal(o);
  }, []);
  useEffect(() => {
    load().catch(fail);
    api.atsMaster().then(setAts).catch(() => {});
    void templates().then(setList);
  }, [load, fail]);

  const save = async (next: Profile, msg = "Saved") => {
    setP(next);
    setSheet(null);
    try { await api.saveProfile(next); toast(msg); void api.atsMaster().then(setAts).catch(() => {}); } catch (e) { fail(e); }
  };
  const reimport = () => { void update((s) => ({ ...s, setupComplete: false, setupStep: "resume" })); setPhase("setup"); };
  const master = rows?.find((r) => r.kind === "master" && r.status === "approved");

  if (rows && !master) {
    return <div className="page"><Empty title="No resume yet" action={<button className="btn btn-primary" onClick={reimport}>Add your resume</button>}>Import a resume to build your profile, check ATS and tailor it to jobs.</Empty></div>;
  }
  if (!p) return <div className="page" />;
  const st = strength(p);

  return (
    <div className="page enter" style={{ maxWidth: 1180 }}>
      <div className="row wrap" style={{ gap: 16, marginBottom: 22 }}>
        <h1 className="h1 grow" style={{ fontSize: 30 }}>Profile</h1>
        <div className="seg-lg" role="tablist" aria-label="Profile sections">
          {([["profile", "Profile"], ["resumes", "Resumes"], ["answers", "Application answers"]] as const).map(([k, l]) => (
            <button key={k} role="tab" aria-selected={tab === k} onClick={() => setTab(k)}>{l}</button>
          ))}
        </div>
        <span className="grow" style={{ display: "flex", justifyContent: "flex-end" }}><button className="btn" onClick={reimport}><Icon name="upload" size={14} />Re-import resume</button></span>
      </div>

      <div ref={tabBody}>
      {tab === "profile" && (
        <div className="profile-grid">
          <aside className="id-card">
            <section className="card card-pad stack id-main" style={{ gap: 10 }}>
              <StrengthRing pct={st.pct} name={p.name} />
              <div>
                <div style={{ fontSize: 20, fontWeight: 700, letterSpacing: "-0.02em" }} className="selectable">{p.name || "Your name"}</div>
                <div className="small" style={{ color: "var(--text-2)" }}>{p.headline || "Add your current title"}</div>
              </div>
              <button className="btn btn-sm btn-soft" onClick={() => setSheet({ kind: "basics" })}><Icon name="edit" size={12} />Edit details</button>
              <div className="stack id-contacts" style={{ gap: 9 }}>
                {(() => {
                  // Long contact lists fold after three, so the identity card stays short.
                  const rows = [
                    p.location && <div key="loc" className="contact-row"><Icon name="pin" size={14} /><span className="ellipsis">{p.location}</span></div>,
                    p.email && <div key="mail" className="contact-row"><Icon name="mail" size={14} /><span className="ellipsis selectable">{p.email}</span></div>,
                    p.phone && <div key="tel" className="contact-row"><Icon name="phone" size={14} /><span className="ellipsis selectable">{p.phone}</span></div>,
                    ...p.links.map((l) => <div key={l} className="contact-row"><Icon name={linkIcon(l)} size={14} /><span className="ellipsis selectable">{l.replace(/^https?:\/\/(www\.)?/, "")}</span></div>),
                  ].filter(Boolean);
                  return <>{contactsAll ? rows : rows.slice(0, CONTACT_PREVIEW)}{rows.length > CONTACT_PREVIEW && <button className="link small contact-more" aria-expanded={contactsAll} onClick={() => setContactsAll(!contactsAll)}>{contactsAll ? "Show fewer" : `Show ${rows.length - CONTACT_PREVIEW} more`}</button>}</>;
                })()}
              </div>
            </section>
            <section className="card card-pad id-strength">
              <Collapsible id="profile.strength" title={<>Profile strength <span className="num" style={{ color: "var(--accent-text)" }}>{st.pct}%</span></>} summary={`${st.tips.filter((t) => !t.done).length} to improve`} defaultOpen={st.tips.some((t) => !t.done)}>
              {st.tips.filter((t) => doneShown || !t.done).map((t) => (
                <button key={t.text} className="row" disabled={t.done} onClick={() => setSheet(t.fix === "experience" ? { kind: "exp", index: Math.max(0, p.experience.findIndex((e) => e.bullets.length < 2)) } : t.fix === "education" ? { kind: "edu", index: -1 } : { kind: t.fix as "basics" | "summary" | "skills" })}
                  style={{ width: "100%", gap: 8, padding: "6px 0", border: 0, background: "none", textAlign: "left", cursor: t.done ? "default" : "pointer", color: t.done ? "var(--muted)" : "var(--text)", fontSize: 13 }}>
                  <span style={{ color: t.done ? "var(--green)" : "var(--accent-text)", display: "flex" }}><Icon name={t.done ? "check" : "plus"} size={14} stroke={2.2} /></span>
                  <span className="grow" style={{ textDecoration: t.done ? "line-through" : undefined }}>{t.text}</span>
                  {!t.done && <Icon name="forward" size={13} />}
                </button>
              ))}
              {st.tips.some((t) => t.done) && <button className="link small" style={{ marginTop: 4 }} aria-expanded={doneShown} onClick={() => setDoneShown(!doneShown)}>{doneShown ? "Hide completed" : `Show ${st.tips.filter((t) => t.done).length} completed`}</button>}
              </Collapsible>
            </section>
          </aside>

          <div>
            <Collapsible id="profile.about" className="sec" title="About" summary={p.summary ? p.summary.slice(0, 120) : "Not written yet"} actions={<button className="link small" onClick={() => setSheet({ kind: "summary" })}>Edit</button>}>
              <button className="card card-pad" onClick={() => setSheet({ kind: "summary" })} style={{ width: "100%", textAlign: "left", cursor: "pointer", font: "inherit", color: "inherit" }}>
                <p className="selectable" style={{ color: p.summary ? "var(--text-2)" : "var(--muted)", fontSize: 14, whiteSpace: "pre-wrap", lineHeight: 1.65 }}>{p.summary || "Add a two or three line summary of what you do best. It helps recruiters and matching."}</p>
              </button>
            </Collapsible>

            <Collapsible id="profile.exp" className="sec" title="Experience" summary={`${p.experience.length} role${p.experience.length === 1 ? "" : "s"}${p.experience[0] ? ` · ${p.experience[0].title} at ${p.experience[0].company}` : ""}`} actions={<span className="small sub">{p.experience.length} role{p.experience.length === 1 ? "" : "s"}</span>}>
              <div className="group">
                {(expAll ? p.experience : p.experience.slice(0, EXP_PREVIEW)).map((e, i) => (
                  <button key={i} className="group-row" style={{ alignItems: "flex-start", padding: "14px 14px" }} onClick={() => setSheet({ kind: "exp", index: i })}>
                    <Logo name={e.company || "?"} size={40} />
                    <div className="grow" style={{ minWidth: 0 }}>
                      <div style={{ fontWeight: 650 }}>{e.title || "Untitled role"}</div>
                      <div className="small sub">{[e.company, e.location].filter(Boolean).join(" · ")}</div>
                      <div className="small sub">{[e.start, e.end].filter(Boolean).join(" – ")}{isPresent(e.end) && <span className="tag tag-orange" style={{ marginLeft: 8, height: 18 }}>Current</span>}</div>
                      {e.bullets.length > 0 && <div className="stack" style={{ marginTop: 8, gap: 3, fontSize: 13, color: "var(--text-2)", lineHeight: 1.55 }}>{e.bullets.slice(0, 2).map((b, k) => <div key={k} className="row" style={{ alignItems: "flex-start", gap: 8 }}><span className="bullet-dot" style={{ marginTop: 8, width: 4, height: 4 }} /><span style={{ display: "-webkit-box", WebkitLineClamp: 2, WebkitBoxOrient: "vertical", overflow: "hidden" }}>{b}</span></div>)}</div>}
                      {e.bullets.length > 2 && <div className="small sub" style={{ marginTop: 4 }}>+{e.bullets.length - 2} more</div>}
                    </div>
                    <span className="chev" style={{ paddingTop: 10 }}><Icon name="forward" size={15} /></span>
                  </button>
                ))}
                {p.experience.length > EXP_PREVIEW && <button className="group-row add-row" aria-expanded={expAll} onClick={() => setExpAll(!expAll)}><Icon name={expAll ? "up" : "chev"} size={16} />{expAll ? "Show fewer" : `Show all ${p.experience.length} roles`}</button>}
                <button className="group-row add-row" onClick={() => setSheet({ kind: "exp", index: -1 })}><Icon name="plus" size={16} />Add experience</button>
              </div>
            </Collapsible>

            <Collapsible id="profile.edu" className="sec" title="Education" summary={p.education.map((e) => e.school).filter(Boolean).join(" · ") || "None added"}>
              <div className="group">
                {p.education.map((e, i) => (
                  <button key={i} className="group-row" onClick={() => setSheet({ kind: "edu", index: i })}>
                    <Logo name={e.school || "?"} size={36} />
                    <div className="grow" style={{ minWidth: 0 }}>
                      <div style={{ fontWeight: 650 }}>{e.school || "School"}</div>
                      <div className="small sub">{[[e.degree, e.field].filter(Boolean).join(", "), [e.start, e.end].filter(Boolean).join(" – ")].filter(Boolean).join(" · ")}</div>
                    </div>
                    <span className="chev"><Icon name="forward" size={15} /></span>
                  </button>
                ))}
                <button className="group-row add-row" onClick={() => setSheet({ kind: "edu", index: -1 })}><Icon name="plus" size={16} />Add education</button>
              </div>
            </Collapsible>

            <Collapsible id="profile.proj" className="sec" defaultOpen={false} title="Projects" summary={(p.projects ?? []).map((x) => x.name).join(" · ") || "None added"} actions={<span className="small sub">{(p.projects ?? []).length}</span>}>
              <div className="group">
                {(p.projects ?? []).map((x, i) => (
                  <button key={i} className="group-row" onClick={() => setSheet({ kind: "proj", index: i })}>
                    <div className="grow" style={{ minWidth: 0 }}>
                      <div style={{ fontWeight: 650 }}>{x.name}{x.subtitle ? ` – ${x.subtitle}` : ""}</div>
                      <div className="small sub ellipsis">{[x.tech, `${x.bullets.length} bullet${x.bullets.length === 1 ? "" : "s"}`].filter(Boolean).join(" · ")}</div>
                    </div>
                    <span className="chev"><Icon name="forward" size={15} /></span>
                  </button>
                ))}
                <button className="group-row add-row" onClick={() => setSheet({ kind: "proj", index: -1 })}><Icon name="plus" size={16} />Add project</button>
              </div>
            </Collapsible>

            <Collapsible id="profile.pub" className="sec" defaultOpen={false} title="Publications & achievements" summary={`${(p.publications ?? []).length} added`} actions={<span className="small sub">{(p.publications ?? []).length}</span>}>
              <div className="group">
                {(p.publications ?? []).map((x, i) => (
                  <button key={i} className="group-row" onClick={() => setSheet({ kind: "pub", index: i })}>
                    <div className="grow" style={{ minWidth: 0 }}>
                      <div style={{ fontWeight: 650 }} className="ellipsis">{x.title}</div>
                      <div className="small sub ellipsis">{[x.venue, x.note].filter(Boolean).join(" · ")}</div>
                    </div>
                    <span className="chev"><Icon name="forward" size={15} /></span>
                  </button>
                ))}
                <button className="group-row add-row" onClick={() => setSheet({ kind: "pub", index: -1 })}><Icon name="plus" size={16} />Add publication or achievement</button>
              </div>
            </Collapsible>

            <Collapsible id="profile.skills" className="sec" title="Skills" summary={p.skills.slice(0, 8).join(", ") + (p.skills.length > 8 ? ` +${p.skills.length - 8}` : "")} actions={<><span className="small sub">{p.skills.length}</span><button className="link small" onClick={() => setSheet({ kind: "skills" })}>Edit</button></>}>
              <div className="card card-pad row wrap" style={{ gap: 7 }}>
                {(skillsAll ? p.skills : p.skills.slice(0, SKILL_PREVIEW)).map((s) => <Tag key={s}>{s}</Tag>)}
                {p.skills.length > SKILL_PREVIEW && <button className="link small" aria-expanded={skillsAll} onClick={() => setSkillsAll(!skillsAll)}>{skillsAll ? "Show fewer" : `+${p.skills.length - SKILL_PREVIEW} more`}</button>}
                {p.skills.length === 0 && <span className="small sub">No skills yet.</span>}
                <button className="tag tag-orange" style={{ border: 0, cursor: "pointer" }} onClick={() => setSheet({ kind: "skills" })}><Icon name="plus" size={11} />&nbsp;Add</button>
              </div>
            </Collapsible>
          </div>
        </div>
      )}

      {tab === "resumes" && <ResumesTab rows={rows} original={original} list={list} ats={ats} load={load} />}
      {tab === "answers" && <AnswersTab />}
      </div>

      {sheet?.kind === "basics" && <BasicsSheet p={p} onCancel={() => setSheet(null)} onSave={(x) => void save(x, "Details saved")} />}
      {sheet?.kind === "summary" && <SummarySheet p={p} onCancel={() => setSheet(null)} onSave={(x) => void save(x, "Summary saved")} />}
      {sheet?.kind === "skills" && <SkillsSheet p={p} onCancel={() => setSheet(null)} onSave={(x) => void save(x, "Skills saved")} />}
      {sheet?.kind === "exp" && <ExperienceSheet p={p} index={sheet.index} onCancel={() => setSheet(null)} onSave={(x, m) => void save(x, m)} />}
      {sheet?.kind === "edu" && <EducationSheet p={p} index={sheet.index} onCancel={() => setSheet(null)} onSave={(x, m) => void save(x, m)} />}
      {sheet?.kind === "proj" && <ProjectSheet p={p} index={sheet.index} onCancel={() => setSheet(null)} onSave={(x, m) => void save(x, m)} />}
      {sheet?.kind === "pub" && <PublicationSheet p={p} index={sheet.index} onCancel={() => setSheet(null)} onSave={(x, m) => void save(x, m)} />}
    </div>
  );
}

function StrengthRing({ pct, name }: { pct: number; name: string }) {
  const r = 44, c = 2 * Math.PI * r;
  const initials = name.split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0]).join("").toUpperCase() || "?";
  return (
    <div className="ring" title={`Profile ${pct}% complete`}>
      <svg width="96" height="96"><circle cx="48" cy="48" r={r} fill="none" stroke="var(--line-soft)" strokeWidth="4" /><circle cx="48" cy="48" r={r} fill="none" stroke="var(--brand)" strokeWidth="4" strokeLinecap="round" strokeDasharray={c} strokeDashoffset={c * (1 - pct / 100)} style={{ transition: "stroke-dashoffset 600ms var(--ease)" }} /></svg>
      <div className="face">{initials}</div>
    </div>
  );
}

function BasicsSheet({ p, onCancel, onSave }: { p: Profile; onCancel: () => void; onSave: (p: Profile) => void }) {
  const [d, setD] = useState(p);
  const f = (k: "name" | "headline" | "email" | "phone") => <input className="input" value={d[k]} onChange={(e) => setD({ ...d, [k]: e.target.value })} />;
  return (
    <Sheet title="Your details" onCancel={onCancel} onSave={() => onSave({ ...d, links: d.links.map((l) => l.trim()).filter(Boolean) })} canSave={!!d.name.trim()}>
      <FormGroup label="Name">
        <FormRow label="Full name">{f("name")}</FormRow>
        <FormRow label="Title">{f("headline")}</FormRow>
        <FormRow label="Location"><LocationField label="Location" value={d.location} onChange={(location) => setD({ ...d, location })} /></FormRow>
      </FormGroup>
      <FormGroup label="Contact" foot="Used to fill application forms.">
        <FormRow label="Email">{f("email")}</FormRow>
        <FormRow label="Phone">{f("phone")}</FormRow>
      </FormGroup>
      <FormGroup label="Mailing address" foot="Only for application forms that ask for a street address and ZIP. City and state come from your location. Kept on this device.">
        <FormRow label="Street"><input id="p-address" className="input" autoComplete="street-address" placeholder="123 Main St, Apt 4" value={d.address ?? ""} onChange={(e) => setD({ ...d, address: e.target.value })} /></FormRow>
        <FormRow label="ZIP / postal code"><input id="p-postal" className="input" autoComplete="postal-code" value={d.postal ?? ""} onChange={(e) => setD({ ...d, postal: e.target.value })} /></FormRow>
      </FormGroup>
      <FormGroup label="Links" foot="LinkedIn, GitHub, portfolio. The first one is shown on your resume header.">
        {d.links.map((l, i) => (
          <FormRow key={i} label={/linkedin/i.test(l) ? "LinkedIn" : /github/i.test(l) ? "GitHub" : "Website"}>
            <span className="row" style={{ gap: 6 }}>
              <input className="input" value={l} onChange={(e) => setD({ ...d, links: d.links.map((x, k) => (k === i ? e.target.value : x)) })} />
              <button type="button" className="btn btn-sm btn-icon btn-quiet" aria-label="Remove link" style={{ width: 28, color: "var(--red)" }} onClick={() => setD({ ...d, links: d.links.filter((_, k) => k !== i) })}><Icon name="x" size={14} /></button>
            </span>
          </FormRow>
        ))}
        <button type="button" className="group-row add-row" style={{ border: 0, borderTop: d.links.length ? "1px solid var(--line-soft)" : 0, background: "none", width: "100%", cursor: "pointer", font: "inherit" }} onClick={() => setD({ ...d, links: [...d.links, ""] })}><Icon name="plus" size={15} />Add link</button>
      </FormGroup>
    </Sheet>
  );
}

function SummarySheet({ p, onCancel, onSave }: { p: Profile; onCancel: () => void; onSave: (p: Profile) => void }) {
  const [t, setT] = useState(p.summary);
  const words = t.trim().split(/\s+/).filter(Boolean).length;
  return (
    <Sheet title="About" onCancel={onCancel} onSave={() => onSave({ ...p, summary: t.trim() })} width={640}>
      <FormGroup foot={<span>{words} words. 30 to 60 reads best: what you do, your strongest result, and what you want next.</span>}>
        <div style={{ padding: "6px 12px" }}><AutoTextarea minRows={6} value={t} onChange={(e) => setT(e.target.value)} aria-label="Summary" style={{ border: 0, background: "transparent", boxShadow: "none", padding: "6px 2px", fontSize: 14.5, resize: "none" }} /></div>
      </FormGroup>
    </Sheet>
  );
}

function SkillsSheet({ p, onCancel, onSave }: { p: Profile; onCancel: () => void; onSave: (p: Profile) => void }) {
  const [s, setS] = useState(p.skills);
  return (
    <Sheet title="Skills" onCancel={onCancel} onSave={() => onSave({ ...p, skills: s })} width={620}>
      <FormGroup foot="Press Enter or comma to add. Order matters: put your strongest first.">
        <div style={{ padding: "12px 12px" }}><Chips label="Add a skill" values={s} onChange={setS} placeholder="Add skill" /></div>
      </FormGroup>
    </Sheet>
  );
}

const blankExp: Experience = { title: "", company: "", location: "", start: "", end: "Present", bullets: [] };

function ExperienceSheet({ p, index, onCancel, onSave }: { p: Profile; index: number; onCancel: () => void; onSave: (p: Profile, msg: string) => void }) {
  const isNew = index < 0;
  const [e, setE] = useState<Experience>(() => (isNew ? blankExp : { ...p.experience[index], bullets: [...p.experience[index].bullets] }));
  const current = isPresent(e.end);
  // Which bullet should get the cursor after the list changes (a new bullet from Enter or "Add bullet").
  const [focusIdx, setFocusIdx] = useState<number | null>(null);
  useLayoutEffect(() => {
    if (focusIdx == null) return;
    document.querySelector<HTMLTextAreaElement>(`[aria-label="Bullet ${focusIdx + 1}"]`)?.focus();
    setFocusIdx(null);
  }, [focusIdx, e.bullets.length]);
  const setB = (i: number, v: string) => setE({ ...e, bullets: e.bullets.map((b, k) => (k === i ? v : b)) });
  const move = (i: number, d: number) => { const b = [...e.bullets]; const [x] = b.splice(i, 1); b.splice(i + d, 0, x); setE({ ...e, bullets: b }); };
  const commit = () => {
    const clean = { ...e, bullets: e.bullets.map((b) => b.trim()).filter(Boolean) };
    onSave({ ...p, experience: isNew ? [clean, ...p.experience] : p.experience.map((x, k) => (k === index ? clean : x)) }, isNew ? "Role added" : "Role saved");
  };
  return (
    <Sheet title={isNew ? "New role" : "Edit role"} onCancel={onCancel} onSave={commit} canSave={!!(e.title.trim() || e.company.trim())} width={680}
      footer={!isNew && <button className="danger-row" onClick={() => { if (confirm("Delete this role from your profile?")) onSave({ ...p, experience: p.experience.filter((_, k) => k !== index) }, "Role deleted"); }}>Delete role</button>}>
      <FormGroup>
        <FormRow label="Title"><input className="input" placeholder="Software Engineer" value={e.title} onChange={(x) => setE({ ...e, title: x.target.value })} /></FormRow>
        <FormRow label="Company"><input className="input" placeholder="Company" value={e.company} onChange={(x) => setE({ ...e, company: x.target.value })} /></FormRow>
        <FormRow label="Location"><LocationField label="Role location" value={e.location} onChange={(location) => setE({ ...e, location })} /></FormRow>
      </FormGroup>
      <FormGroup foot="Use one format, like Mar 2023.">
        <FormRow label="Start"><input className="input" placeholder="Mar 2023" value={e.start} onChange={(x) => setE({ ...e, start: x.target.value })} /></FormRow>
        <FormRow label="I work here now"><span className="row" style={{ justifyContent: "flex-end" }}><button type="button" role="switch" aria-checked={current} aria-label="I currently work here" className="switch" onClick={() => setE({ ...e, end: current ? "" : "Present" })} /></span></FormRow>
        {!current && <FormRow label="End"><input className="input" placeholder="Aug 2024" value={e.end} onChange={(x) => setE({ ...e, end: x.target.value })} /></FormRow>}
      </FormGroup>
      <FormGroup label="What you did" foot="Start each with a verb and include a result or number where you can.">
        <div style={{ padding: "4px 12px" }}>
          {e.bullets.map((b, i) => (
            <div key={i} className="bullet-edit">
              <span className="bullet-dot" />
              <AutoTextarea minRows={1} value={b} aria-label={`Bullet ${i + 1}`} onChange={(x) => setB(i, x.target.value)} style={{ border: 0, background: "transparent", boxShadow: "none", padding: "8px 2px", resize: "none" }}
                onKeyDown={(x) => {
                  if (x.key === "Enter" && !x.shiftKey && !x.metaKey && !x.ctrlKey) { x.preventDefault(); const nb = [...e.bullets]; nb.splice(i + 1, 0, ""); setE({ ...e, bullets: nb }); setFocusIdx(i + 1); }
                  if (x.key === "Backspace" && !b && e.bullets.length > 0 && !x.repeat) { x.preventDefault(); setE({ ...e, bullets: e.bullets.filter((_, k) => k !== i) }); setFocusIdx(Math.max(0, i - 1)); }
                }} />
              <span className="row" style={{ gap: 0, paddingTop: 4 }}>
                <button type="button" className="btn btn-sm btn-icon btn-quiet" aria-label="Move up" disabled={i === 0} onClick={() => move(i, -1)}><Icon name="up" size={13} /></button>
                <button type="button" className="btn btn-sm btn-icon btn-quiet" aria-label="Remove bullet" style={{ color: "var(--red)" }} onClick={() => setE({ ...e, bullets: e.bullets.filter((_, k) => k !== i) })}><Icon name="x" size={13} /></button>
              </span>
            </div>
          ))}
          <button type="button" className="row add-row" style={{ gap: 8, padding: "10px 0", border: 0, background: "none", cursor: "pointer", font: "inherit", borderTop: e.bullets.length ? "1px solid var(--line-soft)" : 0, width: "100%" }}
            onClick={() => { setE({ ...e, bullets: [...e.bullets, ""] }); setFocusIdx(e.bullets.length); }}><Icon name="plus" size={15} />Add bullet</button>
        </div>
      </FormGroup>
    </Sheet>
  );
}

const blankEdu: Education = { school: "", degree: "", field: "", end: "" };

function EducationSheet({ p, index, onCancel, onSave }: { p: Profile; index: number; onCancel: () => void; onSave: (p: Profile, msg: string) => void }) {
  const isNew = index < 0;
  const [e, setE] = useState<Education>(() => (isNew ? blankEdu : { ...p.education[index] }));
  const f = (k: "school" | "degree" | "field" | "end", ph: string) => <input className="input" placeholder={ph} value={e[k]} onChange={(x) => setE({ ...e, [k]: x.target.value })} />;
  return (
    <Sheet title={isNew ? "New education" : "Edit education"} onCancel={onCancel} canSave={!!e.school.trim()}
      onSave={() => onSave({ ...p, education: isNew ? [...p.education, e] : p.education.map((x, k) => (k === index ? e : x)) }, isNew ? "Education added" : "Education saved")}
      footer={!isNew && <button className="danger-row" onClick={() => { if (confirm("Delete this education?")) onSave({ ...p, education: p.education.filter((_, k) => k !== index) }, "Education deleted"); }}>Delete education</button>}>
      <FormGroup>
        <FormRow label="School">{f("school", "University")}</FormRow>
        <FormRow label="Degree">{f("degree", "M.S.")}</FormRow>
        <FormRow label="Field">{f("field", "Computer Science")}</FormRow>
        <FormRow label="Started"><input className="input" placeholder="Aug 2025" value={e.start ?? ""} onChange={(x) => setE({ ...e, start: x.target.value })} /></FormRow>
        <FormRow label="Graduation">{f("end", "Dec 2026")}</FormRow>
        <FormRow label="GPA"><input className="input" placeholder="3.9" value={e.gpa ?? ""} onChange={(x) => setE({ ...e, gpa: x.target.value })} /></FormRow>
      </FormGroup>
      <FormGroup label="Relevant coursework">
        <FormRow label="Courses" top><textarea className="input" rows={3} placeholder="Algorithms, Operating Systems, …" value={e.coursework ?? ""} onChange={(x) => setE({ ...e, coursework: x.target.value })} /></FormRow>
      </FormGroup>
    </Sheet>
  );
}

function ProjectSheet({ p, index, onCancel, onSave }: { p: Profile; index: number; onCancel: () => void; onSave: (p: Profile, msg: string) => void }) {
  const list = p.projects ?? [];
  const isNew = index < 0;
  const [x, setX] = useState<Project>(() => (isNew ? { name: "", subtitle: "", link: "", tech: "", bullets: [] } : { ...list[index] }));
  const [bullets, setBullets] = useState(() => (isNew ? "" : list[index].bullets.join("\n")));
  const t = (k: "name" | "subtitle" | "link" | "tech", ph: string) => <input className="input" placeholder={ph} value={x[k] ?? ""} onChange={(e) => setX({ ...x, [k]: e.target.value })} />;
  const done = (): Project => ({ ...x, bullets: bullets.split("\n").map((b) => b.replace(/^[•\-*]\s*/, "").trim()).filter(Boolean) });
  return (
    <Sheet title={isNew ? "New project" : "Edit project"} onCancel={onCancel} canSave={!!x.name.trim()}
      onSave={() => onSave({ ...p, projects: isNew ? [...list, done()] : list.map((y, k) => (k === index ? done() : y)) }, isNew ? "Project added" : "Project saved")}
      footer={!isNew && <button className="danger-row" onClick={() => { if (confirm("Delete this project?")) onSave({ ...p, projects: list.filter((_, k) => k !== index) }, "Project deleted"); }}>Delete project</button>}>
      <FormGroup>
        <FormRow label="Name">{t("name", "Sprig")}</FormRow>
        <FormRow label="What it is">{t("subtitle", "On-device AI voice assistant")}</FormRow>
        <FormRow label="Link">{t("link", "sprig.example.com")}</FormRow>
        <FormRow label="Built with">{t("tech", "Rust, React, TypeScript")}</FormRow>
      </FormGroup>
      <FormGroup label="Bullets" foot="One per line.">
        <FormRow label="Bullets" top><textarea className="input" rows={6} value={bullets} onChange={(e) => setBullets(e.target.value)} /></FormRow>
      </FormGroup>
    </Sheet>
  );
}

function PublicationSheet({ p, index, onCancel, onSave }: { p: Profile; index: number; onCancel: () => void; onSave: (p: Profile, msg: string) => void }) {
  const list = p.publications ?? [];
  const isNew = index < 0;
  const [x, setX] = useState<Publication>(() => (isNew ? { title: "", venue: "", note: "", link: "" } : { ...list[index] }));
  const t = (k: "title" | "venue" | "note" | "link", ph: string) => <input className="input" placeholder={ph} value={x[k] ?? ""} onChange={(e) => setX({ ...x, [k]: e.target.value })} />;
  return (
    <Sheet title={isNew ? "New publication or achievement" : "Edit publication or achievement"} onCancel={onCancel} canSave={!!x.title.trim()}
      onSave={() => onSave({ ...p, publications: isNew ? [...list, x] : list.map((y, k) => (k === index ? x : y)) }, isNew ? "Added" : "Saved")}
      footer={!isNew && <button className="danger-row" onClick={() => { if (confirm("Delete this entry?")) onSave({ ...p, publications: list.filter((_, k) => k !== index) }, "Deleted"); }}>Delete</button>}>
      <FormGroup>
        <FormRow label="Title">{t("title", "Paper or award title")}</FormRow>
        <FormRow label="Where, when">{t("venue", "IEEE CCWC 2025")}</FormRow>
        <FormRow label="Your part">{t("note", "First author")}</FormRow>
        <FormRow label="Link">{t("link", "doi.org/…")}</FormRow>
      </FormGroup>
    </Sheet>
  );
}


function ResumesTab({ rows, original, list, ats, load }: { rows: ResumeRow[] | null; original: OriginalFile | null; list: DocTemplate[] | null; ats: AtsReport | null; load: () => Promise<void> }) {
  const { settings, update, fail, go } = useApp();
  const [editing, setEditing] = useState<ResumeRow | null>(null);
  const [gallery, setGallery] = useState<{ title: string; value: string; pick: (t: string) => void } | null>(null);
  const master = rows?.find((r) => r.kind === "master" && r.status === "approved");
  const versions = useMemo(() => (rows ?? []).filter((r) => (r.kind === "master" && r.status === "approved") || r.kind === "version"), [rows]);
  const tailored = (rows ?? []).filter((r) => r.kind === "tailored");
  const primaryId = settings!.primaryResume && versions.some((v) => v.id === settings!.primaryResume) ? settings!.primaryResume : master?.id ?? null;
  const newVersion = async () => {
    try { const row = await api.createResume(`Version ${versions.length + 1}`, primaryId, list?.[0]?.id ?? "jake"); await load(); setEditing(row); } catch (e) { fail(e); }
  };
  const del = async (r: ResumeRow) => {
    if (!confirm(`Delete "${r.name}"? This can't be undone.`)) return;
    try { await api.deleteResume(r.id); await load(); } catch (e) { fail(e); }
  };
  const roleRows = settings!.prefs.roles.map((role) => settings!.roleResumes.find((r) => r.role === role) ?? { role, resumeId: null, template: "" });
  const setRole = (role: string, patch: { resumeId?: string | null; template?: string }) => void update((s) => {
    const cur = s.roleResumes.find((r) => r.role === role) ?? { role, resumeId: null, template: "" };
    return { ...s, roleResumes: [...s.roleResumes.filter((r) => r.role !== role && s.prefs.roles.includes(r.role)), { ...cur, ...patch }] };
  });
  return (
    <div className="stack" style={{ gap: 26 }}>
      <section>
        <div className="sec-head"><h2 className="grow">Your resumes</h2>
          <button className="btn" onClick={() => master && setGallery({ title: master.name, value: master.template, pick: async (t) => { setGallery(null); try { await api.updateResume(master.id, { template: t }); await load(); } catch (e) { fail(e); } } })}><Icon name="grid" size={14} />Templates</button>
          <button className="btn btn-primary" onClick={() => void newVersion()}><Icon name="plus" size={14} />New version</button>
        </div>
        <p className="small sub" style={{ padding: "0 4px 12px" }}>The primary resume is used for applications unless a role below has its own.</p>
        <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(210px, 1fr))", gap: 14 }}>
          {versions.map((r) => (
            <ResumeCard key={r.id} row={r} primary={r.id === primaryId} list={list} roles={roleRows.filter((x) => x.resumeId === r.id).map((x) => x.role)}
              onOpen={() => setEditing(r)} onPrimary={() => void update((s) => ({ ...s, primaryResume: r.id }))} onDelete={r.kind === "master" ? undefined : () => void del(r)} />
          ))}
        </div>
      </section>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(380px, 1fr))", gap: 20, alignItems: "start" }}>
        <section>
          <div className="sec-head"><h2 className="grow">Resume for each role</h2></div>
          <div className="group">
            {roleRows.length === 0 && <div className="group-row small sub">Add target roles in <button className="link" onClick={() => go("preferences")}>Preferences</button>.</div>}
            {roleRows.map((r) => (
              <div key={r.role} className="group-row" style={{ flexWrap: "wrap", gap: 8 }}>
                <span style={{ fontWeight: 600, flex: "1 1 100%" }}>{r.role}</span>
                <select className="fselect" style={{ flex: 1 }} aria-label={`Resume for ${r.role}`} value={r.resumeId ?? ""} onChange={(e) => setRole(r.role, { resumeId: e.target.value || null })}>
                  <option value="">Primary resume</option>
                  {versions.map((v) => <option key={v.id} value={v.id}>{v.name}</option>)}
                </select>
                <button className="fselect" style={{ flex: 1, display: "inline-flex", alignItems: "center", justifyContent: "space-between" }} onClick={() => setGallery({ title: r.role, value: r.template || "jake", pick: (t) => { setRole(r.role, { template: t }); setGallery(null); } })}>
                  {r.template ? templateName(r.template, list) : "Resume's own design"}<Icon name="chev" size={12} />
                </button>
              </div>
            ))}
          </div>
          {ats && (
            <>
              <div className="sec-head" style={{ marginTop: 18 }}><h2 className="grow">ATS check</h2><span className="num" style={{ fontSize: 22, fontWeight: 700, color: ats.score >= 85 ? "var(--green)" : "var(--accent-text)" }}>{ats.score}</span></div>
              <div className="group">
                {ats.issues.length === 0 && <div className="group-row ok-text">No problems found.</div>}
                {ats.issues.map((i) => (
                  <div key={i.title} className="group-row" style={{ alignItems: "flex-start" }}>
                    <span style={{ width: 66, flexShrink: 0 }}><Tag tone={severityTone(i.severity)}>{severityLabel(i.severity)}</Tag></span>
                    <span className="small"><b style={{ fontWeight: 600 }}>{i.title}.</b> <span className="sub">{i.detail}</span></span>
                  </div>
                ))}
              </div>
            </>
          )}
        </section>
        <section>
          <div className="sec-head"><h2 className="grow">Tailored for jobs</h2><span className="small sub">You approve every change</span></div>
          <TailoredList rows={tailored} onChanged={() => void load()} />
        </section>
      </div>
      {editing && <ResumeEditor row={editing} original={original} onClose={() => setEditing(null)} onSaved={() => void load()} />}
      {gallery && <TemplateGallery value={gallery.value} title={gallery.title} ownFile={original?.fileName ?? null} onClose={() => setGallery(null)} onPick={gallery.pick} />}
    </div>
  );
}

function ResumeCard({ row: r, primary, list, roles, onOpen, onPrimary, onDelete }: { row: ResumeRow; primary: boolean; list: DocTemplate[] | null; roles: string[]; onOpen: () => void; onPrimary: () => void; onDelete?: () => void }) {
  const own = r.template === OWN_FILE;
  const tpl = list?.some((t) => t.id === r.template) ? r.template : own ? null : "jake";
  return (
    <article className={`rcard ${primary ? "primary" : ""}`}>
      <button className="rthumb" onClick={onOpen} style={{ border: 0, cursor: "pointer" }} aria-label={`Edit ${r.name}`}>
        {tpl ? <img src={thumb(tpl)} alt="" /> : <div className="own-file" style={{ height: "100%", width: "100%", marginTop: -12 }}><Icon name="file" size={30} stroke={1.4} /><span className="small" style={{ fontWeight: 600 }}>Your own file</span></div>}
        {primary && <span className="badge-primary"><Icon name="star" size={11} fill="#fff" />Primary</span>}
      </button>
      <div className="stack" style={{ padding: "10px 12px", gap: 6 }}>
        <div style={{ fontWeight: 600, fontSize: 13.5 }} className="ellipsis">{r.name}</div>
        <div className="small sub ellipsis">{templateName(r.template, list)}{roles.length ? ` · ${roles.join(", ")}` : ""}</div>
        <div className="row" style={{ gap: 6 }}>{r.atsScore != null && <Tag tone={r.atsScore >= 90 ? "green" : "yellow"}>ATS {r.atsScore}</Tag>}<span className="small sub">{ago(r.updatedAt)}</span></div>
        <div className="row" style={{ gap: 6 }}>
          {primary ? <button className="btn btn-sm btn-soft" onClick={onOpen}><Icon name="edit" size={12} />Edit</button> : <button className="btn btn-sm" onClick={onPrimary}>Set as primary</button>}
          <span className="grow" />
          {!primary && <button className="btn btn-sm btn-icon btn-quiet" aria-label={`Edit ${r.name}`} title="Edit" onClick={onOpen}><Icon name="edit" size={13} /></button>}
          {onDelete && <button className="btn btn-sm btn-icon btn-quiet" aria-label={`Delete ${r.name}`} title="Delete" onClick={onDelete}><Icon name="trash" size={13} /></button>}
        </div>
      </div>
    </article>
  );
}

const STATUS: Record<string, [string, "yellow" | "green" | "gray"]> = { needs_approval: ["Needs approval", "yellow"], approved: ["Approved", "green"], replaced: ["Replaced", "gray"] };

function TailoredList({ rows, onChanged }: { rows: ResumeRow[]; onChanged: () => void }) {
  const { fail, toast, go } = useApp();
  const [open, setOpen] = useState<string | null>(rows.find((r) => r.status === "needs_approval")?.id ?? null);
  const setStatus = async (id: string, status: string, m: string) => { try { await api.setResumeStatus(id, status); toast(m); onChanged(); } catch (e) { fail(e); } };
  return (
    <section className="card" style={{ overflow: "hidden" }}>
      {rows.length === 0 ? <Empty title="Nothing tailored yet" action={<button className="btn btn-sm" onClick={() => go("jobs")}>Pick a job</button>}>Open a job and choose Tailor resume. It starts from the resume set for that role.</Empty> : rows.map((r) => {
        const changes: Change[] = JSON.parse(r.changes || "[]");
        return (
          <div key={r.id} style={{ borderTop: "1px solid var(--line-soft)" }}>
            <button className="list-row" style={{ borderTop: 0 }} onClick={() => setOpen(open === r.id ? null : r.id)} aria-expanded={open === r.id}>
              <span className="grow"><span style={{ display: "block", fontWeight: 500 }}>{r.name}</span><span className="small sub">{changes.length} changes · ATS {r.atsScore ?? "–"} · {ago(r.updatedAt)}</span></span>
              <Tag tone={STATUS[r.status]?.[1] ?? "gray"}>{STATUS[r.status]?.[0] ?? r.status}</Tag>
            </button>
            {open === r.id && (
              <div className="stack selectable" style={{ gap: 10, padding: "4px 18px 16px", fontSize: 13, lineHeight: 1.45 }}>
                {changes.map((c, i) => (
                  <div key={i} className="stack" style={{ gap: 4 }}>
                    <div className="tiny">{c.section}</div>
                    {c.before && <div className="diff-del"><span className="num">−</span><span>{c.before}</span></div>}
                    <div className="diff-add"><span className="num">+</span><span>{c.after}</span></div>
                    {c.unverified.length > 0 && <div className="row small" style={{ gap: 6, color: "var(--yellow)", alignItems: "flex-start" }}><Icon name="alert" size={13} /><span>Not in your profile: {c.unverified.join(", ")}. Check it's true before approving.</span></div>}
                  </div>
                ))}
                <div className="row wrap" style={{ gap: 8, marginTop: 4 }}>
                  {r.status === "needs_approval" && <button className="btn btn-primary btn-sm" onClick={() => void setStatus(r.id, "approved", "Approved and saved")}>Approve and save</button>}
                  <button className="btn btn-quiet btn-sm" onClick={() => void setStatus(r.id, "discarded", "Discarded")}>Discard</button>
                </div>
              </div>
            )}
          </div>
        );
      })}
    </section>
  );
}
