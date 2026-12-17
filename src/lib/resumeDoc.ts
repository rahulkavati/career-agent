// Renders a profile with one of the Resume Builder templates. The HTML is handed to the Rust side and served from
// resume://, so it runs with its own permissive policy instead of the app's strict one.
import { api, inTauri, resumeUrl, type Profile } from "./api";
import type { DocTemplate } from "../vendor/resume-docs";

export const OWN_FILE = "original";

export const DOMAINS: { id: string; label: string }[] = [
  { id: "all", label: "All" },
  { id: "software", label: "Software & IT" },
  { id: "engineering", label: "Engineering" },
  { id: "business", label: "Business & finance" },
  { id: "law", label: "Law & government" },
  { id: "healthcare", label: "Healthcare" },
  { id: "research", label: "Research & academia" },
  { id: "design", label: "Product & design" },
  { id: "any", label: "Any field" },
];

let catalog: DocTemplate[] | null = null;
const engine = () => import("../vendor/resume-docs");

export async function templates(): Promise<DocTemplate[]> {
  if (!catalog) catalog = (await engine()).TEMPLATES;
  return catalog;
}

export const thumb = (id: string) => `/templates/${id}.jpg`;

/** Display name for a template id, including the user's own file. */
const NAMES: Record<string, string> = {
  jake: "Jake's Resume", "rendercv-sb2nov": "sb2nov", "r26-blueprint": "Blueprint", "r26-ledger": "Ledger", "ah-corporate-professional": "Corporate",
  "r26-counsel": "Counsel", "r26-clinic": "Clinic", "r26-scholar": "Scholar", "rr-azurill": "Azurill", "rr-onyx": "Onyx", "r26-quiet": "Quiet",
  "rr-bronzor": "Bronzor", "rr-rhyhorn": "Rhyhorn", classic: "Jake's Resume", modern: "Jake's Resume", compact: "Jake's Resume",
};
export function templateName(id: string, list: DocTemplate[] | null): string {
  if (id === OWN_FILE) return "My own file";
  return list?.find((t) => t.id === id)?.name ?? NAMES[id] ?? id;
}

function hash(s: string): string {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return (h >>> 0).toString(36);
}

/** Renders and stages a resume page; returns a URL the preview frame or print window can load. */
export async function stageResume(p: Profile, template: string, fit: boolean): Promise<{ key: string; url: string; html: string }> {
  const { resumeHtml } = await engine();
  const t = (await templates()).some((x) => x.id === template) ? template : "jake";
  const html = await resumeHtml(p, t, "/resume-fonts/", { format: "letter", fit });
  const key = `r${hash(html)}`;
  if (inTauri) await api.previewSet(key, html);
  return { key, url: resumeUrl(key), html };
}

export async function printResume(p: Profile, template: string, fit: boolean) {
  const { key } = await stageResume(p, template, fit);
  await api.printResume(key, `${p.name || "Resume"} — Resume`);
}
