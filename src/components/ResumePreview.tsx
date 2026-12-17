import { useEffect, useRef, useState } from "react";
import { inTauri, resumeUrl, type Profile } from "../lib/api";
import { OWN_FILE, stageResume } from "../lib/resumeDoc";

const PAGE_W = 816; // US Letter at 96 dpi
const PAGE_H = 1056;

/** Live preview of a resume in a template, scaled to the available width. Reports the page count. */
export function ResumePreview({ profile, template, fit, onPages, ownFile }: { profile: Profile; template: string; fit: boolean; onPages?: (pages: number, scale: number) => void; ownFile?: { mime: string } | null }) {
  const box = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(480);
  const [src, setSrc] = useState<{ url?: string; html?: string } | null>(null);
  const [pages, setPages] = useState(1);
  const [err, setErr] = useState("");

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setW(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    if (template === OWN_FILE) { setSrc({ url: resumeUrl("original") }); return; }
    let live = true;
    setErr("");
    const t = setTimeout(() => {
      stageResume(profile, template, fit)
        .then((r) => live && setSrc(inTauri ? { url: r.url } : { html: r.html }))
        .catch((e) => live && setErr(String(e?.message ?? e)));
    }, 250);
    return () => { live = false; clearTimeout(t); };
  }, [profile, template, fit]);

  useEffect(() => {
    const on = (e: MessageEvent) => {
      const r = e.data?.caResume;
      if (r?.ok) { setPages(r.pages); onPages?.(r.pages, r.scale); }
    };
    window.addEventListener("message", on);
    return () => window.removeEventListener("message", on);
  }, [onPages]);

  const scale = w / PAGE_W;
  if (template === OWN_FILE && ownFile && !/pdf/.test(ownFile.mime)) {
    return <div ref={box} className="own-file" style={{ height: 240, borderRadius: 8 }}><span className="small" style={{ maxWidth: 260, textAlign: "center" }}>Your Word file is used exactly as you uploaded it. Previews are available for PDF files.</span></div>;
  }
  const own = template === OWN_FILE;
  const h = own ? Math.round(PAGE_H * scale) : Math.round(PAGE_H * pages * scale + (pages - 1) * 0);
  return (
    <div ref={box} style={{ width: "100%" }}>
      {err ? <div className="error-text">{err}</div> : (
        <div style={{ height: h, overflow: "hidden", borderRadius: 6, boxShadow: "0 4px 24px rgba(0,0,0,0.12)", background: "#fff" }}>
          {src && (own
            ? <iframe title="Resume preview" src={src.url} style={{ width: "100%", height: "100%", border: 0 }} />
            : <iframe title="Resume preview" src={src.url} srcDoc={src.html} sandbox={inTauri ? undefined : "allow-scripts"} style={{ width: PAGE_W, height: PAGE_H * pages, border: 0, transform: `scale(${scale})`, transformOrigin: "0 0", pointerEvents: "none" }} />)}
        </div>
      )}
    </div>
  );
}
