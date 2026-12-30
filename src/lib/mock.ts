import { matchesSearch } from "./search";
// Browser-only stand-in for the Rust backend. Used by `npm run dev` outside Tauri and for UI review.
// api.ts loads it lazily, only when not running inside Tauri.
import { mockEmit } from "./api";
import type { Job, Profile, ResumeRow, ScanProgress, Settings } from "./api";

const now = () => new Date().toISOString();

const profile: Profile = {
  name: "Maya Chen", email: "maya.chen@example.com", phone: "+1 555 010 2030", location: "Brooklyn, NY",
  links: ["linkedin.com/in/mayachen"], headline: "Senior Frontend Engineer",
  summary: "Frontend engineer with 6 years building fast, accessible web apps and design systems.",
  yearsExperience: 6, skills: ["React", "TypeScript", "Next.js", "Design systems", "Accessibility", "Testing", "Performance", "Node.js"],
  experience: [
    { title: "Senior Frontend Engineer", company: "Northwind", location: "New York", start: "Mar 2023", end: "Present", bullets: ["Built a React and TypeScript component library used by 40 engineers", "Cut dashboard load time by 40% with code splitting"] },
    { title: "Frontend Engineer", company: "Lumen Labs", location: "Remote", start: "2021", end: "2023", bullets: ["Shipped the onboarding flow used by 200k customers"] },
  ],
  education: [{ school: "State University", degree: "BS", field: "Computer Science", end: "2019" }],
};

let settings: Settings = {
  onboardingDone: false, setupStep: "key", setupComplete: false, skippedSteps: [],
  ai: { provider: "nvidia", baseUrl: "https://integrate.api.nvidia.com/v1", model: "meta/llama-3.3-70b-instruct", monthlyTokenLimit: 3_000_000 },
  prefs: { roles: ["Senior Frontend Engineer"], locations: ["Remote, US", "New York"], remoteOk: true, minPay: 160000, levels: ["Senior", "Staff"], companySizes: [], exclude: [], country: "US", maxAgeDays: null, minMatch: 50, hideNoPay: false, workAuth: "opt", hideNoSponsor: true, results: 50, maxYears: null, useAi: true, sources: ["boards", "workday", "hn"], customRoles: ["Design Systems Engineer"] },
  gmail: { clientId: "", email: "", lastSync: null, unclear: "ask" },
  agent: { frequency: "3h", quietStart: 22, quietEnd: 8, prepareThreshold: 85, submitMode: "me", notify: "digest", paused: false },
  template: "jake", lastDigest: null,
  ui: { theme: "system", accent: "orange", density: "comfortable", jobsView: "card", appearanceChosen: false },
  primaryResume: null, roleResumes: [], onePage: [],
};

// Review helpers: ?demo=app opens the main app, ?demo=setup&step=prefs opens a setup step.
const demo = new URLSearchParams(location.search);
if (demo.get("demo") === "app") settings = { ...settings, onboardingDone: true, setupComplete: true };
if (demo.get("demo") === "setup") settings = { ...settings, onboardingDone: true, setupStep: demo.get("step") ?? "key" };

const mk = (i: number, company: string, title: string, location: string, score: number, ai: number | null): Job => ({
  id: `mock:${i}`, company, title, location, remote: location.includes("Remote"), url: "https://example.com", source: "greenhouse",
  description: "You will build the product UI with React and TypeScript, own parts of the design system, and care about accessibility and performance.\n\n• 5+ years of frontend experience\n• Strong React and TypeScript\n• Experience with design systems",
  salaryMin: 170000, salaryMax: 220000, currency: "USD", postedAt: now(), firstSeen: now(), localScore: score, aiScore: ai,
  aiReasons: ai ? JSON.stringify(["Strong React and TypeScript match", "Design system experience fits the team", "Remote US fits your preferences"]) : null,
  aiGaps: ai ? JSON.stringify(["GraphQL is not on your profile"]) : null, state: "new", closed: false,
  finalScore: ai ? 0.7 * ai + 0.3 * score : 0.9 * score, shortlist: i, reject: null, dupCount: i === 1 ? 2 : 0, level: title.includes("Senior") ? "Senior" : title.includes("Staff") ? "Staff" : null, yearsMin: i % 3 === 0 ? 2 : null, sponsor: i === 2 ? 1 : null,
  appStatus: i === 2 ? "interviewing" : null, draftStatus: i === 3 ? "needs_input" : null, canUndo: false,
});
const jobs: Job[] = [
  mk(1, "Northbeam", "Senior Frontend Engineer", "Remote, US", 88, 93), mk(2, "Fieldnote", "Product Engineer, Editor", "New York, NY", 84, 90),
  mk(3, "Harbor", "Senior UI Engineer", "Remote, US", 86, 88), mk(4, "Kestrel", "Frontend Engineer, Growth", "New York, NY", 79, null),
  mk(5, "Atlas Pay", "Staff Engineer, Design Systems", "Remote, US", 82, 86), mk(6, "Orbit", "Design Engineer", "Remote", 71, null),
];
const resumes: ResumeRow[] = [{ id: "m1", name: "My resume", kind: "master", jobId: null, template: "original", content: JSON.stringify(profile), changes: "[]", atsScore: 74, status: "approved", createdAt: now(), updatedAt: now() }];

const delay = <T,>(v: T, ms = 250) => new Promise<T>((r) => setTimeout(() => r(structuredClone(v)), ms));

export function mock<T>(cmd: string, a: Record<string, unknown>): Promise<T> {
  const r = (v: unknown, ms?: number) => delay(v, ms) as Promise<T>;
  switch (cmd) {
    case "app_bootstrap": return r({ settings, hasKey: settings.onboardingDone, hasProfile: true, platform: navigator.userAgent.includes("Mac") ? "macos" : "windows", version: "0.1.0-dev" });
    case "save_settings": settings = a.settings as Settings; return r(settings, 50);
    case "set_ai_key": case "clear_ai_key": case "cancel_import": case "save_profile": case "save_answers": case "erase_all_data": case "company_toggle": case "application_set": return r(null, 100);
    case "test_ai": return r(["meta/llama-3.3-70b-instruct", "nvidia/llama-3.1-nemotron-70b-instruct", "mistralai/mixtral-8x22b-instruct"], 600);
    case "list_chat_models": return r({ models: ["meta/llama-3.3-70b-instruct", "meta/llama-3.1-8b-instruct"], recommended: "meta/llama-3.3-70b-instruct" }, 600);
    case "check_model": return r(null, 400);
    case "ai_providers": return r(MOCK_PROVIDERS, 20);
    case "ai_detect": {
      const k = String(a.key ?? "nvapi-saved");
      const byUrl = a.baseUrl ? MOCK_PROVIDERS.find((p) => p.baseUrl === a.baseUrl) ?? null : null;
      const p = a.baseUrl ? byUrl : k.startsWith("sk-ant-") ? MOCK_PROVIDERS[2] : k.startsWith("sk-") ? MOCK_PROVIDERS[1] : k.startsWith("gsk_") ? MOCK_PROVIDERS[3] : k.startsWith("nvapi-") ? MOCK_PROVIDERS[0] : undefined;
      if (p === undefined) return Promise.reject("Couldn't tell which provider this key is for. Choose your provider below.");
      const models = p?.id === "openai" ? ["gpt-4.1", "gpt-4.1-mini", "gpt-4o-mini"] : p?.id === "anthropic" ? ["claude-haiku-4-5", "claude-sonnet-4-5"] : p?.id === "groq" ? ["llama-3.3-70b-versatile"] : ["meta/llama-3.3-70b-instruct", "meta/llama-3.1-8b-instruct"];
      return r({ provider: p, baseUrl: a.baseUrl ?? p!.baseUrl, models, recommended: models[p?.id === "openai" ? 1 : 0] }, 900);
    }
    case "ai_usage": return r({ tokensThisMonth: 412_000, limit: settings.ai.monthlyTokenLimit });
    case "import_resume": return r({ profile, ats: { score: 74, wordCount: 540, issues: [{ severity: "fix", title: "Looks like a multi-column layout", detail: "Many parsers read columns out of order. Use a single-column template." }, { severity: "improve", title: "Mixed date formats", detail: "Use one format everywhere, such as Mar 2023 – Present." }] }, pages: 2, words: 540, fileName: "resume.pdf", aiError: null }, 1500);
    case "get_profile": return r(profile);
    case "ats_master": return r({ score: 74, wordCount: 540, issues: [{ severity: "fix", title: "Looks like a multi-column layout", detail: "Many parsers read columns out of order. Use a single-column template." }, { severity: "improve", title: "Mixed date formats", detail: "Use one format everywhere, such as Mar 2023 – Present." }, { severity: "optional", title: "No summary at the top", detail: "A two-line summary helps recruiters and keyword matching." }] });
    case "list_answers": return r([]);
    case "companies_list": return r([{ id: 1, name: "Northbeam", ats: "greenhouse", slug: "northbeam", enabled: true, status: "ok", lastChecked: now() }, { id: 2, name: "Harbor", ats: "lever", slug: "harbor", enabled: true, status: "ok", lastChecked: now() }, ...bigCompanies]);
    case "company_add": return r({ id: 3, name: "New company", ats: "ashby", slug: "new", enabled: true, status: "unchecked", lastChecked: null });
    case "search_start": settings = { ...settings, prefs: a.prefs as Settings["prefs"] }; simulateSearch(); return r({ scanId: 1, running: true, phase: "checking", current: "", companiesTotal: 76, companiesChecked: 0, jobsFound: 0, newJobs: 0, matched: 0, strong: 0, discovered: 0, message: "Starting your search", startedAt: now(), finishedAt: null, error: null, recent: [] }, 400);
    case "scan_now": simulateSearch(); return r({ scanId: 1, running: true, phase: "checking", current: "Ramp", companiesTotal: 41, companiesChecked: 17, jobsFound: 2310, newJobs: 64, matched: 0, strong: 0, discovered: 0, message: "Checking company career pages", startedAt: now(), finishedAt: null, error: null,
      recent: [{ company: "Ramp", source: "ashby", found: 118, new: 6, status: "ok" }, { company: "Hacker News: Who is hiring", source: "hn", found: 412, new: 37, status: "ok" }, { company: "Figma", source: "greenhouse", found: 161, new: 3, status: "ok" }, { company: "Acme", source: "lever", found: 0, new: 0, status: "not_found" }] });
    case "scan_status": return r({ current: null, lastFinished: now(), nextScan: new Date(Date.now() + 3 * 3600e3).toISOString() });
    case "jobs_list": {
      const { tab, search } = a.query as { tab: string; search?: string | null };
      return r(jobs.filter((j) => (tab === "new" ? j.state === "new" : j.state === tab) && matchesSearch(j, search)));
    }
    case "job_get": case "job_rank": return r(jobs.find((j) => j.id === a.id) ?? jobs[0]);
    case "job_set_state": { const j = jobs.find((j) => j.id === a.id); if (j) { j.state = a.state as string; if (a.state === "applied") { j.appStatus = "applied"; j.canUndo = true; mockUndo.add(j.id); mockToday++; } } return r(null, 50); }
    case "apply_confirm_submitted": { const j = jobs.find((x) => x.id === a.jobId); if (j) { j.appStatus = "applied"; j.canUndo = true; j.draftStatus = null; mockUndo.add(j.id); mockToday++; } if (mockApply.run) { mockApply.run = { ...mockApply.run, status: "confirmed", attention: "" }; mockEmit("apply-run", mockApply.run); } return r(null, 200); }
    case "applied_undo": { const j = jobs.find((x) => x.id === a.jobId); if (!j || !mockUndo.has(j.id)) return Promise.reject("There's nothing to undo for this job."); j.appStatus = null; j.canUndo = false; j.state = "saved"; mockUndo.delete(j.id); mockToday--; if (mockApply.run?.jobId === j.id) { mockApply.run = { ...mockApply.run, status: "review" }; mockEmit("apply-run", mockApply.run); } return r(null, 150); }
    case "applied_counts": return r({ today: mockToday, week: mockToday + 9 }, 30);
    case "google_session": return r(gmail.connected, 80);
    case "google_accounts": case "google_note_page": return r(gmail.connected ? [{ email: "alex@example.com" }] : [], 120);
    case "dashboard": return r(mockDashboard(a.range as string, a.source as string), 180);
    case "today": return r({ strong: jobs.slice(0, 4), strongCount: 4, pipeline: { saved: 3, applied: 5, interviewing: 1, offers: 0 }, needsApproval: [], lastScan: { scanId: 1, running: false, companiesTotal: 39, companiesChecked: 39, jobsFound: 1284, newJobs: 46, matched: 120, strong: 4, message: "", startedAt: now(), finishedAt: now(), error: null }, jobsTracked: 1284 });
    case "resumes_list": return r(resumes);
    case "resume_tailor": {
      const row: ResumeRow = { id: `t${resumes.length}`, name: "Northbeam · Senior Frontend Engineer", kind: "tailored", jobId: a.jobId as string, template: "modern", content: JSON.stringify(profile), atsScore: 86, status: "needs_approval", createdAt: now(), updatedAt: now(),
        changes: JSON.stringify([{ section: "Northwind", before: "Built a React and TypeScript component library used by 40 engineers", after: "Built and maintained a React and TypeScript design system used by 40 engineers across 6 product teams", reason: "The role owns a design system", unverified: [] }]) };
      resumes.push(row); return r(row, 1500);
    }
    case "resume_set_status": { const x = resumes.find((x) => x.id === a.id); if (x) x.status = a.status as string; return r(null, 50); }
    case "resume_export": case "export_data": return r(a.path as string);
    case "applications_list": return r(mockApps);
    case "role_suggest": {
      const q = String(a.q).toLowerCase(), ex = (a.exclude as string[]).map((x) => x.toLowerCase());
      const all = [...settings.prefs.customRoles.map((n) => ({ name: n, postings: 0, kind: "mine" })), ...[["Software Engineer", 1840], ["Senior Software Engineer", 0], ["Frontend Engineer", 212], ["Full Stack Engineer", 188], ["Backend Engineer", 260], ["Software Engineer in Test", 31], ["Site Reliability Engineer", 74], ["Solutions Engineer", 96], ["Machine Learning Engineer", 140], ["Data Scientist", 120], ["Product Designer", 64], ["Design Engineer", 22]].map(([n, c]) => ({ name: String(n), postings: Number(c), kind: c ? "postings" : "common" }))];
      return r(all.filter((x) => !ex.includes(x.name.toLowerCase()) && (!q || x.name.toLowerCase().split(" ").some((w) => w.startsWith(q.split(" ")[0])) || x.name.toLowerCase().includes(q))).slice(0, 8), 40);
    }
    case "application_events": return r(mockEvents((a as { id: string }).id));
    case "application_add": mockApps.unshift({ ...mockApps[0], id: "new" + Date.now(), jobId: "manual:" + Date.now(), company: String(a.company), title: String(a.title), status: String(a.status || "applied"), source: "manual", stageAt: now(), updatedAt: now(), lastEvent: "Applied", lastEventAt: now(), emails: 0 }); return r(null);
    case "application_note": return r(null);
    case "application_set": { const x = mockApps.find((m) => m.jobId === a.jobId); if (x) { x.status = String(a.status); x.stageAt = now(); } return r(null); }
    case "gmail_status": return r({ state: gmail.connected ? (gmail.reconnect ? "reconnect" : "on") : "off", client: "built-in", unverified: true, connecting: false, email: gmail.connected ? "alex@example.com" : "", lastSync: gmail.connected ? now() : null, unclear: settings.gmail.unclear, held: gmail.connected ? held.length : 0, read: gmail.connected ? 64 : 0 });
    case "apply_rebind": return r(null, 100);
    case "quick_add": return r({ jobId: "job-1", company: "Inferact", title: "Member of Technical Staff", url: String(a.url ?? ""), existing: false, status: null }, 900);
    case "quick_open": case "bubble_show": case "bubble_expand": return r(null, 50);
    case "browser_tabs": return r([{ browser: "Brave", url: "https://jobs.ashbyhq.com/inferact/cd7571a3", title: "Member of Technical Staff @ Inferact", front: false }], 300);
    case "gmail_set_client": case "gmail_clear_client": case "gmail_cancel": return r(null, 200);
    case "gmail_connect": gmail.connected = true; gmail.reconnect = false; return r("alex@example.com", 2500);
    case "gmail_disconnect": gmail.connected = false; return r(null);
    case "gmail_sync": return r({ checked: 12, updated: 3, added: 1, held: held.length, ignored: 4 }, 1400);
    case "emails_held": return r(gmail.connected ? held : []);
    case "email_get": return r({ id: a.id, fromName: "Acme Talent", fromAddr: "talent@acme.com", subject: "Following up", body: "Hi Alex,\n\nThanks again for your time. There's an update on your application, could you log in to the portal to view it?\n\nBest,\nAcme Talent", receivedAt: now(), threadId: "t" });
    case "email_decide": held = held.filter((h) => h.id !== a.id); return r(null, 300);
    case "email_ask_ai": { const n = (a.ids as string[]).length; held = held.filter((h) => !(a.ids as string[]).includes(h.id)); return r(n, 1500); }
    case "resume_create": { const row: ResumeRow = { id: `v${resumes.length}`, name: a.name as string, kind: "version", jobId: null, template: a.template as string, content: JSON.stringify(profile), changes: "[]", atsScore: 90, status: "approved", createdAt: now(), updatedAt: now() }; resumes.push(row); return r(row); }
    case "resume_update": { const x = resumes.find((x) => x.id === a.id)!; const p = a.patch as { name?: string; template?: string; profile?: Profile }; if (p.name) x.name = p.name; if (p.template) x.template = p.template; if (p.profile) x.content = JSON.stringify(p.profile); return r(x, 80); }
    case "resume_delete": { const i = resumes.findIndex((x) => x.id === a.id); if (i > 0) resumes.splice(i, 1); return r(null); }
    case "resume_for_job_cmd": return r({ resume: resumes[0], template: resumes[0].template });
    case "original_resume": return r({ path: "/tmp/resume.pdf", fileName: "Maya_Chen_Resume.pdf", mime: "application/pdf" });
    case "resume_preview_set": case "resume_print": case "browser_bounds": case "browser_visible": case "browser_close": case "browser_go": return r(null, 20);
    case "browser_open": mockApply.jobId = (a.jobId as string) || mockApply.jobId; return r("https://job-boards.greenhouse.io/northbeam/jobs/1", 100);
    case "autofill_run": mockFill.start = Date.now(); mockFill.set = {}; return r("started", 200);
    case "autofill_poll": return r(JSON.stringify(mockFillState()), 30);
    case "autofill_set": mockFill.set[(a as { id: string }).id] = (a as { value: string }).value; return r(null, 200);
    case "autofill_focus": case "autofill_stop": return r(null, 20);
    case "apply_start": return r(mockApplyStart(!!a.clearPending), 120);
    case "apply_ai_answer": return r(1, 1400);
    case "apply_check_page": return r(mockApply.run, 40);
    case "apply_stop": mockApply.timers.forEach(clearTimeout); mockApply.timers = []; if (mockApply.run) { mockApply.run = { ...mockApply.run, status: "stopped", attention: "Stopped. Fields already filled stay filled. Press Resume to continue." }; mockEmit("apply-run", mockApply.run); } return r(null, 50);
    case "apply_run_for_job": return r(mockApply.run && mockApply.run.status !== "confirmed" ? mockApply.run : null, 40);
    case "apply_drafts": return r(mockApply.run && mockApply.run.status !== "confirmed" ? [{ id: mockApply.run.id, jobId: mockApply.run.jobId, company: mockApply.run.employer, title: "Software Engineer, Robotics Platform", status: mockApply.run.status, stepTitle: mockApply.run.stepTitle, stepNo: mockApply.run.stepNo, lastUrl: mockApply.run.lastUrl, updatedAt: now() }] : [], 40);
    case "apply_discard": mockApply.run = null; return r(null, 40);
    case "dev_tools": return r(true);
    case "dev_seed_portal": return r(5, 200);
    case "discovered_list": return r([
      { ats: "ashby", slug: "plato", name: "Plato", source: "Hacker News", jobs: 6, firstSeen: now() },
      { ats: "greenhouse", slug: "modal", name: "Modal Labs", source: "Hacker News", jobs: 14, firstSeen: now() },
      { ats: "lever", slug: "hightouch", name: "Hightouch", source: "Hacker News", jobs: 9, firstSeen: now() },
      { ats: "workable", slug: "sweep", name: "Sweep", source: "Hacker News", jobs: 3, firstSeen: now() } ]);
    case "discovered_decide": return r((a.items as unknown[]).length);
    case "activity_list": return r([{ ts: now(), kind: "scan", message: "Checked 39 companies, found 46 new jobs, 4 strong matches." }]);
    case "data_stats": return r({ jobs: 1284, applications: 5, resumes: 2, bytes: 8_400_000, path: "~/Library/Application Support/com.careeragent.desktop", logPath: "~/Library/Application Support/com.careeragent.desktop/logs/career-agent.log" });
    default: return Promise.reject(`Unknown command ${cmd}`);
  }
}

const mockFill = { start: 0, set: {} as Record<string, string> };
const MOCK_FIELDS = [
  { id: "ca0", label: "First Name", value: "Maya", status: "filled", required: true, kind: "text" },
  { id: "ca1", label: "Last Name", value: "Chen", status: "filled", required: true, kind: "text" },
  { id: "ca2", label: "Email", value: "maya.chen@example.com", status: "filled", required: true, kind: "text" },
  { id: "ca3", label: "Phone", value: "+1 555 010 2030", status: "filled", required: false, kind: "text" },
  { id: "ca4", label: "Resume/CV", value: "Maya_Chen_Resume.pdf", status: "uploaded", required: true, kind: "file" },
  { id: "ca5", label: "LinkedIn Profile", value: "linkedin.com/in/mayachen", status: "filled", required: false, kind: "text" },
  { id: "ca6", label: "Are you legally authorized to work in the United States?", value: "Yes", status: "filled", required: true, kind: "radio" },
  { id: "ca7", label: "Will you now or in the future require sponsorship?", value: "", status: "needs", required: true, kind: "radio", options: ["Yes", "No"] },
  { id: "ca8", label: "How did you hear about this job?", value: "", status: "needs", required: true, kind: "combo", options: ["LinkedIn", "Company website", "Referral", "Other"] },
  { id: "ca9", label: "Why do you want to work at Northbeam?", value: "", status: "needs", required: true, kind: "text", note: "Written answer" },
  { id: "ca10", label: "I agree to the privacy notice", value: "", status: "needs", required: true, kind: "consent", note: "Consent box: tick it yourself if you agree" },
  { id: "ca11", label: "Gender", value: "Decline to self-identify", status: "filled", required: false, kind: "combo" },
];
// A scripted multi-page run: step 1 fills and continues, step 2 needs one answer, Resume reaches Review.
const mockApply: { run: (import("./api").ApplyRun) | null; timers: number[]; resumed: number; jobId: string } = { run: null, timers: [], resumed: 0, jobId: "j1" };
function mockApplyStart(_clear: boolean) {
  mockApply.timers.forEach(clearTimeout); mockApply.timers = [];
  const base = mockApply.run ?? { id: "run1", jobId: mockApply.jobId, employer: "Acme Robotics", origin: "http://127.0.0.1:47811", tenant: "127.0.0.1/acme", postingRef: "ACME-101", entryUrl: "http://127.0.0.1:47811/acme/job/ACME-101", lastUrl: "http://127.0.0.1:47811/acme/job/ACME-101/apply/step-1", status: "checking" as const, attention: "", stepNo: 0, stepKey: "", stepTitle: "", pending: null, continues: 0, createdAt: now(), updatedAt: now() };
  const second = mockApply.resumed++ > 0;
  const plan: [number, Partial<import("./api").ApplyRun>][] = second
    ? [[0, { status: "checking", attention: "" }], [500, { status: "filling" }], [1500, { status: "continuing", continues: base.continues + 1 }], [2600, { status: "review", stepNo: 4, stepTitle: "Review", attention: "Check every page, then press Submit application on the page yourself." }]]
    : [[0, { status: "checking" }], [400, { status: "filling", stepNo: 1, stepTitle: "My Information" }], [4200, { status: "continuing", continues: 1 }], [5200, { status: "filling", stepNo: 2, stepTitle: "Application Questions" }], [9000, { status: "needs_input", attention: "1 answer on “Application Questions” needs you. Answer on the page or in the panel, then press Resume." }]];
  mockApply.run = { ...base, status: "checking" };
  for (const [t, patch] of plan) mockApply.timers.push(window.setTimeout(() => { mockApply.run = { ...mockApply.run!, ...patch }; if (patch.status === "filling") { mockFill.start = Date.now(); mockFill.set = {}; } mockEmit("apply-run", mockApply.run); }, t));
  return mockApply.run;
}

const MOCK_PROVIDERS = [
  { id: "nvidia", name: "NVIDIA NIM", baseUrl: "https://integrate.api.nvidia.com/v1", keyUrl: "https://build.nvidia.com", keyHint: "nvapi-…" },
  { id: "openai", name: "OpenAI", baseUrl: "https://api.openai.com/v1", keyUrl: "https://platform.openai.com/api-keys", keyHint: "sk-proj-…" },
  { id: "anthropic", name: "Anthropic", baseUrl: "https://api.anthropic.com/v1", keyUrl: "https://console.anthropic.com/settings/keys", keyHint: "sk-ant-…" },
  { id: "groq", name: "Groq", baseUrl: "https://api.groq.com/openai/v1", keyUrl: "https://console.groq.com/keys", keyHint: "gsk_…" },
];
const mockUndo = new Set<string>();
let mockToday = 2;
function mockDashboard(range: string, source: string) {
  const days = range === "today" || range === "7d" ? 7 : range === "30d" ? 30 : range === "90d" ? 13 : 20;
  const weekly = days === 13 || days === 20;
  const k = source === "all" ? 1 : source === "app" ? 0.6 : 0.25;
  const series = Array.from({ length: days }, (_, i) => {
    const d = new Date(Date.now() - (days - 1 - i) * (weekly ? 7 : 1) * 864e5);
    const base = weekly ? [6, 9, 4, 11, 8, 12, 7, 10, 14, 9, 13, 11, 15, 8, 12, 16, 10, 13, 9, 17][i % 20] : [2, 4, 0, 3, 5, 1, 3, 6, 2, 4, 0, 1, 5, 3][i % 14];
    return { label: weekly ? d.toLocaleDateString([], { month: "short", day: "numeric" }) : days <= 7 ? d.toLocaleDateString([], { weekday: "short" }) : String(d.getDate()), start: d.toISOString().slice(0, 10), count: i === days - 1 && !weekly ? mockToday : Math.round(base * k) };
  });
  const applied = range === "today" ? mockToday : series.reduce((n, b) => n + b.count, 0);
  const at = (h: number) => new Date(Date.now() - h * 36e5).toISOString();
  return {
    range, source, today: mockToday, week: mockToday + 9, streak: 4, applied, previous: range === "all" ? null : Math.round(applied * 0.8),
    replied: Math.round(applied * 0.32), interviews: Math.round(applied * 0.12), offers: applied > 20 ? 1 : 0, rejected: Math.round(applied * 0.14), series,
    statuses: [{ name: "applied", count: Math.round(applied * 0.68) }, { name: "assessment", count: Math.round(applied * 0.06) }, { name: "interviewing", count: Math.round(applied * 0.1) }, { name: "rejected", count: Math.round(applied * 0.14) }, { name: "offer", count: applied > 20 ? 1 : 0 }].filter((x) => x.count > 0),
    sources: [{ name: "app", count: Math.round(applied * 0.6) }, { name: "email", count: Math.round(applied * 0.25) }, { name: "manual", count: Math.round(applied * 0.15) }],
    companies: [{ name: "Northbeam", count: 3 }, { name: "Atlas Pay", count: 2 }, { name: "Harbor", count: 2 }, { name: "Fieldnote", count: 1 }, { name: "Orbit", count: 1 }],
    recent: [
      { at: at(1), kind: "applied", title: "Applied", company: "Northbeam", jobTitle: "Senior Frontend Engineer", jobId: "mock:1", source: "user" },
      { at: at(5), kind: "interviewing", title: "Interview invite", company: "Fieldnote", jobTitle: "Product Engineer, Editor", jobId: "mock:2", source: "gmail" },
      { at: at(26), kind: "assessment", title: "Coding assessment", company: "Harbor", jobTitle: "Senior UI Engineer", jobId: "mock:3", source: "gmail" },
      { at: at(30), kind: "applied", title: "Applied", company: "Atlas Pay", jobTitle: "Staff Engineer, Design Systems", jobId: "mock:5", source: "user" },
      { at: at(52), kind: "rejected", title: "Not moving forward", company: "Orbit", jobTitle: "Design Engineer", jobId: "mock:6", source: "ai" },
      { at: at(75), kind: "applied", title: "Applied", company: "Kestrel", jobTitle: "Frontend Engineer, Growth", jobId: "mock:4", source: "user" },
    ],
    drafts: 2, draftsNeedYou: 1, draftsReview: 1,
  };
}

function mockFillState() {
  const n = Math.min(MOCK_FIELDS.length, Math.floor((Date.now() - mockFill.start) / 450));
  const fields = MOCK_FIELDS.slice(0, n).map((f) => (mockFill.set[f.id] !== undefined ? { ...f, status: "filled", value: mockFill.set[f.id] || "Ticked", note: undefined } : f));
  const running = n < MOCK_FIELDS.length;
  return { state: running ? "running" : "done", i: n, total: MOCK_FIELDS.length, current: running ? MOCK_FIELDS[n].label : "", fields, submit: true, formFound: true, url: "https://job-boards.greenhouse.io/northbeam/jobs/1", resumeName: "My resume", rev: Object.keys(mockFill.set).length, error: null };
}

// ---------- tracker and Gmail sample data ----------
const daysAgo = (d: number) => new Date(Date.now() - d * 864e5).toISOString();
const gmail = { connected: false, reconnect: false };
const mkApp = (i: number, company: string, title: string, status: string, stage: number, applied: number, lastEvent: string, source = "app", emails = 0) => ({
  id: "a" + i, jobId: "j" + i, status, resumeId: null, notes: "", createdAt: daysAgo(applied), updatedAt: daysAgo(stage), title, company, url: "https://example.com",
  location: i % 2 ? "Remote - US" : "San Francisco, CA", stageAt: daysAgo(stage), source, lastEvent, lastEventAt: daysAgo(stage), emails,
});
const mockApps = [
  mkApp(1, "Stripe", "Software Engineer, New Grad", "interviewing", 1, 12, "Interview invite", "app", 3),
  mkApp(2, "Ramp", "Backend Engineer", "assessment", 2, 9, "Assessment invite", "app", 2),
  mkApp(3, "Figma", "Software Engineer, Full Stack", "applied", 4, 4, "Application confirmed", "email", 1),
  mkApp(4, "Notion", "Software Engineer, Early Career", "rejected", 3, 15, "Not moving forward", "app", 2),
  mkApp(5, "Databricks", "Software Engineer, New Grad", "applied", 18, 18, "Applied", "app", 0),
  mkApp(6, "Plaid", "Software Engineer I", "offer", 0, 26, "Offer", "app", 5),
  mkApp(7, "Datadog", "Software Engineer - Early Career", "applied", 2, 2, "Applied", "manual", 0),
  mkApp(8, "Scale AI", "Machine Learning Engineer", "interviewing", 6, 20, "Interview invite", "email", 2),
];
// ?demo=app&big=1: large record sets with long names, for layout testing (hundreds of applications and companies).
const BIG = demo.get("big") === "1";
const LONG = ["International Business Machines Corporation of North America", "Ministry of Very Long Company Names and Subsidiaries", "Acme"];
if (BIG) {
  const st = ["applied", "assessment", "interviewing", "offer", "rejected", "withdrawn"];
  for (let i = 0; i < 240; i++) mockApps.push(mkApp(100 + i, i % 7 === 0 ? LONG[i % 3] : `Company ${i}`, i % 5 === 0 ? "Senior Staff Principal Software Engineer, Distributed Systems and Infrastructure Platform" : "Software Engineer", st[i % st.length], i % 30, 30 + (i % 40), i % 3 ? "Applied" : "Interview invite", "app", i % 4));
  for (let i = 0; i < 40; i++) jobs.push({ ...jobs[i % jobs.length], id: `mock:big${i}`, company: i % 4 === 0 ? LONG[i % 3] : `Company ${i}`, title: i % 3 === 0 ? "Senior Staff Principal Software Engineer, Distributed Systems and Infrastructure Platform" : jobs[i % jobs.length].title });
}
const bigCompanies = BIG ? Array.from({ length: 300 }, (_, i) => ({ id: 1000 + i, name: i % 9 === 0 ? LONG[i % 3] : `Company ${i}`, ats: "greenhouse", slug: `c${i}`, enabled: i % 5 !== 0, status: i % 13 === 0 ? "not_found" : "ok", lastChecked: now() })) : [];

const mockEvents = (id: string) => {
  const a = mockApps.find((m) => m.id === id) ?? mockApps[0];
  const ev = [{ id: 1, at: a.createdAt, kind: "applied", title: "Applied", detail: "With resume “Backend – Jake template”", emailId: null, source: "app" },
    { id: 2, at: daysAgo(10), kind: "applied", title: "Application confirmed", detail: "Thank you for applying to " + a.company, emailId: "m1", source: "email" }];
  if (["assessment", "interviewing", "offer"].includes(a.status)) ev.push({ id: 3, at: daysAgo(6), kind: "assessment", title: "Assessment invite", detail: a.company + " Online Assessment", emailId: "m2", source: "email" });
  if (["interviewing", "offer"].includes(a.status)) ev.push({ id: 4, at: daysAgo(2), kind: "interviewing", title: "Interview invite", detail: "Next steps: schedule a phone screen", emailId: "m3", source: "email" });
  if (a.status === "offer") ev.push({ id: 5, at: daysAgo(0), kind: "offer", title: "Offer", detail: "Your offer from " + a.company, emailId: "m4", source: "email" });
  if (a.status === "rejected") ev.push({ id: 6, at: a.stageAt, kind: "rejected", title: "Not moving forward", detail: "Update on your application", emailId: "m5", source: "email" });
  return ev.reverse();
};
let held = [
  { id: "h1", fromName: "Acme Talent", fromAddr: "no-reply@greenhouse.io", subject: "Acme update", snippet: "There's an update on your application. Log in to view it.", receivedAt: daysAgo(0), kind: null, company: "Acme", role: null, aiNote: null, holdReason: null, choices: [] },
  { id: "h2", fromName: "Priya (Recruiter)", fromAddr: "priya@harbor.dev", subject: "Quick chat?", snippet: "Hi Alex, saw your application for Backend Engineer, are you free this week to talk?", receivedAt: daysAgo(1), kind: null, company: null, role: null, aiNote: null, holdReason: null, choices: [] },
];

/** Plays a search in the browser preview, step by step. */
function simulateSearch() {
  const steps: [number, Partial<ScanProgress>][] = [
    [600, { phase: "checking", companiesChecked: 20, jobsFound: 2400, current: "Stripe" }],
    [1400, { phase: "checking", companiesChecked: 52, jobsFound: 5900, current: "Intel" }],
    [2200, { phase: "checking", companiesChecked: 76, jobsFound: 8009, current: "Hacker News" }],
    [2800, { phase: "discovering", discovered: 4 }],
    [3600, { phase: "details", read: 148, message: "Reading full postings for likely matches: 148 of 150" }],
    [4400, { phase: "matching", considered: 8009, fit: 212, matched: 50 }],
    [5400, { phase: "ranking", message: "AI is checking the best matches: 35 of 60" }],
    [6600, { phase: "done", running: false, aiChecked: 60, strong: 18, finishedAt: new Date().toISOString(), message: "Scan finished" }],
  ];
  let cur: ScanProgress = { scanId: 1, running: true, phase: "checking", current: "", companiesTotal: 76, companiesChecked: 0, jobsFound: 0, newJobs: 0, matched: 0, strong: 0, discovered: 0, message: "", startedAt: now(), finishedAt: null, error: null, recent: [] };
  for (const [t, patch] of steps) setTimeout(() => { cur = { ...cur, ...patch, newJobs: Math.round((patch.jobsFound ?? cur.jobsFound) / 9) }; mockEmit("scan-progress", cur); }, t);
}

