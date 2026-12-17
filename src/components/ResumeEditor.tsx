import { useCallback, useEffect, useState } from "react";
import { api, type OriginalFile, type Profile, type ResumeRow } from "../lib/api";
import { useApp } from "../lib/store";
import { OWN_FILE, printResume, templateName, templates } from "../lib/resumeDoc";
import { pickSavePath, reveal } from "../lib/native";
import type { DocTemplate } from "../vendor/resume-docs";
import { ProfileEditor } from "../screens/ProfileEditor";
import { ResumePreview } from "./ResumePreview";
import { TemplateGallery } from "./TemplateGallery";
import { Icon, Switch, Tag } from "./ui";

/** Edit one resume version: its content, its design and whether it must fit on one page. */
export function ResumeEditor({ row, original, onClose, onSaved }: { row: ResumeRow; original: OriginalFile | null; onClose: () => void; onSaved: () => void }) {
  const { settings, update, toast, fail } = useApp();
  const [p, setP] = useState<Profile>(() => JSON.parse(row.content));
  const [name, setName] = useState(row.name);
  const [template, setTemplate] = useState(row.template === "modern" || row.template === "classic" || row.template === "compact" ? "jake" : row.template);
  const [dirty, setDirty] = useState(false);
  const [gallery, setGallery] = useState(false);
  const [list, setList] = useState<DocTemplate[] | null>(null);
  const [pages, setPages] = useState<{ n: number; scale: number } | null>(null);
  const onePage = settings!.onePage.includes(row.id);
  useEffect(() => { void templates().then(setList); }, []);
  const onPages = useCallback((n: number, scale: number) => setPages({ n, scale }), []);
  const own = template === OWN_FILE;

  const save = async () => {
    try {
      await api.updateResume(row.id, { name, template, profile: own ? undefined : p });
      setDirty(false);
      toast("Resume saved");
      onSaved();
    } catch (e) { fail(e); }
  };
  const setOnePage = (v: boolean) => void update((s) => ({ ...s, onePage: v ? [...s.onePage.filter((x) => x !== row.id), row.id] : s.onePage.filter((x) => x !== row.id) }));
  const exportWord = async () => {
    try {
      const path = await pickSavePath(`${(p.name || "Resume").replace(/[^\w\- ]/g, "")} Resume.docx`, "docx", "Word document");
      if (!path) return;
      if (dirty) await save();
      void reveal(await api.exportResume(row.id, template, path));
    } catch (e) { fail(e); }
  };

  return (
    <div className="modal-back" onMouseDown={(e) => e.target === e.currentTarget && !dirty && onClose()}>
      <div className="modal" role="dialog" aria-modal="true" aria-label={`Edit ${row.name}`}>
        <div className="row" style={{ padding: "14px 22px", borderBottom: "1px solid var(--line)", gap: 10 }}>
          <input className="input" aria-label="Resume name" value={name} onChange={(e) => { setName(e.target.value); setDirty(true); }} style={{ maxWidth: 320, fontWeight: 600, height: 36 }} />
          {row.kind === "master" && <Tag tone="orange">Imported resume</Tag>}
          <span className="grow" />
          <button className="btn" onClick={onClose}>{dirty ? "Discard" : "Close"}</button>
          <button className="btn btn-primary" disabled={!dirty} onClick={() => void save()}><Icon name="check" size={14} />Save</button>
        </div>
        <div className="row grow" style={{ minHeight: 0, alignItems: "stretch", gap: 0 }}>
          <div className="pane" style={{ flex: "1 1 55%", padding: "20px 24px", borderRight: "1px solid var(--line)" }}>
            {own ? (
              <div className="stack" style={{ gap: 12 }}>
                <div className="banner banner-gray"><Icon name="file" size={16} /><span className="grow">This version sends <b>{original?.fileName ?? "your original file"}</b> exactly as you uploaded it. To edit the text, pick a template.</span></div>
                <div><button className="btn" onClick={() => setGallery(true)}><Icon name="grid" size={14} />Choose a template</button></div>
                <p className="small sub">Changes to your profile still help the agent match jobs and fill application forms.</p>
              </div>
            ) : (
              <ProfileEditor value={p} onChange={(x) => { setP(x); setDirty(true); }} />
            )}
          </div>
          <div className="pane" style={{ flex: "1 1 45%", padding: "20px 24px", background: "var(--sunken)" }}>
            <div className="stack" style={{ gap: 12 }}>
              <div className="row" style={{ gap: 8 }}>
                <div className="grow"><div className="tiny">Design</div><div style={{ fontWeight: 600 }}>{templateName(template, list)}</div></div>
                <button className="btn btn-sm" onClick={() => setGallery(true)}><Icon name="grid" size={13} />Change</button>
              </div>
              {!own && (
                <div className="card row" style={{ padding: "10px 14px", gap: 10 }}>
                  <div className="grow"><div style={{ fontWeight: 600, fontSize: 13.5 }}>Fit to one page</div>
                    <div className="small sub">{pages ? (pages.n > 1 ? `Now ${pages.n} pages${onePage ? ". Too long to fit even at the smallest size: shorten a few bullets." : "."}` : onePage && pages.scale < 1 ? `Fits on one page at ${Math.round(pages.scale * 100)}% size.` : "One page.") : "Shrinks spacing and text a little until it fits."}</div>
                  </div>
                  <Switch label="Fit to one page" on={onePage} onChange={setOnePage} />
                </div>
              )}
              <ResumePreview profile={p} template={template} fit={onePage} onPages={onPages} ownFile={original} />
              {!own && (
                <div className="row wrap" style={{ gap: 8 }}>
                  <button className="btn btn-primary" onClick={() => void printResume(p, template, onePage).catch(fail)}><Icon name="print" size={14} />Save as PDF</button>
                  <button className="btn" onClick={() => void exportWord()}><Icon name="download" size={14} />Word file</button>
                </div>
              )}
              {!own && <p className="small sub">Save as PDF opens the print panel: choose PDF › Save as PDF. The Word file is a plain ATS-safe version of the same content.</p>}
            </div>
          </div>
        </div>
      </div>
      {gallery && <TemplateGallery value={template} title={name} ownFile={original?.fileName ?? null} onClose={() => setGallery(false)} onPick={(t) => { setTemplate(t); setDirty(true); setGallery(false); }} />}
    </div>
  );
}
