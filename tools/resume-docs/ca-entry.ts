// Career Agent bridge to the Resume Builder document engine: profile -> template HTML.
import { buildDocument } from "./mobile/src/document/build";
import { createBlankResume, ITEM_FACTORIES } from "./mobile/src/resume/model";
import { applyOperations } from "./mobile/src/resume/operations";
import { GALLERY_TEMPLATES, facets, getTemplate } from "./mobile/src/templates/registry";
import { isDocumentEntry } from "./mobile/src/templates/types";
import { RENDERER_JS } from "./mobile/src/document/generated/renderer";
// @ts-ignore text import
import CA_RENDERER from "./out/ca-renderer.txt";

export type CaExperience = { title: string; company: string; location: string; start: string; end: string; bullets: string[] };
export type CaEducation = { school: string; degree: string; field: string; end: string };
export type CaProfile = { name: string; email: string; phone: string; location: string; links: string[]; headline: string; summary: string; skills: string[]; experience: CaExperience[]; education: CaEducation[] };

const esc = (s: string) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

export function toResumeData(p: CaProfile, templateId: string, format: "letter" | "a4" = "letter") {
	let d = createBlankResume() as any;
	d.basics.name = p.name; d.basics.headline = p.headline; d.basics.email = p.email; d.basics.phone = p.phone; d.basics.location = p.location;
	const links = p.links.filter(Boolean);
	if (links[0]) d.basics.website = { url: links[0].startsWith("http") ? links[0] : `https://${links[0]}`, label: links[0].replace(/^https?:\/\//, "") };
	d.summary.content = p.summary ? `<p>${esc(p.summary)}</p>` : "";
	d.sections.experience.items = p.experience.filter((e) => e.company || e.title).map((e) => ({
		...ITEM_FACTORIES.experience(), company: e.company, position: e.title, location: e.location,
		period: [e.start, e.end].filter(Boolean).join(" – "),
		description: e.bullets.length ? `<ul>${e.bullets.map((b) => `<li><p>${esc(b)}</p></li>`).join("")}</ul>` : "",
	}));
	d.sections.education.items = p.education.filter((e) => e.school).map((e) => ({ ...ITEM_FACTORIES.education(), school: e.school, degree: e.degree, area: e.field, period: e.end }));
	if (p.skills.length) d.sections.skills.items = [{ ...ITEM_FACTORIES.skills(), name: "Technical", keywords: p.skills }];
	d.sections.profiles.items = links.slice(1).map((l) => {
		const host = l.replace(/^https?:\/\//, "");
		const network = /linkedin/i.test(host) ? "LinkedIn" : /github/i.test(host) ? "GitHub" : "Website";
		return { ...ITEM_FACTORIES.profiles(), network, username: host.split("/").filter(Boolean).pop() ?? host, website: { url: l.startsWith("http") ? l : `https://${l}`, label: host, inlineLink: false } };
	});
	d.metadata.page.format = format;
	d = applyOperations(d, [{ type: "setTemplate", template: templateId } as any]).data;
	return d;
}

export async function resumeHtml(p: CaProfile, templateId: string, fontBase: string, opts: { format?: "letter" | "a4"; fit?: boolean } = {}) {
	const format = opts.format ?? "letter";
	const entry = getTemplate(templateId);
	if (!isDocumentEntry(entry)) throw new Error(`Template ${templateId} can't be rendered here.`);
	const font = async (file: string) => {
		const r = await fetch(fontBase + file);
		if (!r.ok) throw new Error(`Missing font ${file}`);
		return new Uint8Array(await r.arrayBuffer());
	};
	const built = await buildDocument(toResumeData(p, templateId, format), entry.document, { font });
	// Swap in the renderer that can shrink a resume onto one page and reports its page count to the app.
	return built.html
		.replace(RENDERER_JS, () => CA_RENDERER)
		.replace("<script>ResumeRenderer.run(", () => `<script>ResumeRenderer.run(Object.assign({fit:${opts.fit ? "true" : "false"}},`)
		.replace(/\);<\/script><\/body><\/html>$/, "));</script></body></html>");
}

// The professional designs offered in Career Agent, grouped by the field they suit best.
const PICKS: [string, string[]][] = [
	["jake", ["software"]], ["rendercv-sb2nov", ["software", "research"]], ["r26-blueprint", ["engineering", "software"]],
	["r26-ledger", ["business", "any"]], ["ah-corporate-professional", ["business"]], ["r26-counsel", ["law"]],
	["r26-clinic", ["healthcare"]], ["r26-scholar", ["research"]], ["rr-azurill", ["design"]],
	["rr-onyx", ["any", "software"]], ["r26-quiet", ["any"]], ["rr-bronzor", ["any"]], ["rr-rhyhorn", ["any", "senior"]],
];
export const TEMPLATES = PICKS.map(([id, domains]) => {
	const t = getTemplate(id);
	if (!isDocumentEntry(t)) throw new Error(id);
	return { id: t.id, name: t.name, category: t.category, ats: t.tags.includes("ats"), columns: facets(t).columns, photo: facets(t).photo, description: t.description, intendedUse: t.intendedUse, domains };
});
