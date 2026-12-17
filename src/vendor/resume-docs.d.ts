// Built from the Resume Builder project's document engine (see tools/resume-docs/README.md).
export interface DocTemplate { id: string; name: string; category: string; ats: boolean; columns: number; photo: boolean; description: string; intendedUse: string; domains: string[] }
export interface DocProfile { name: string; email: string; phone: string; location: string; links: string[]; headline: string; summary: string; skills: string[]; experience: { title: string; company: string; location: string; start: string; end: string; bullets: string[] }[]; education: { school: string; degree: string; field: string; end: string }[] }
export const TEMPLATES: DocTemplate[];
export function resumeHtml(p: DocProfile, templateId: string, fontBase: string, opts?: { format?: "letter" | "a4"; fit?: boolean }): Promise<string>;
