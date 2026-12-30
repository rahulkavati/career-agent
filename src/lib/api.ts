// Typed wrappers around the Rust commands. Running in a plain browser (npm run dev),
// a small in-memory mock answers instead, so screens can be built and reviewed without Tauri.
import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen, type UnlistenFn } from "@tauri-apps/api/event";

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export interface Experience { title: string; company: string; location: string; start: string; end: string; bullets: string[] }
export interface Education { school: string; degree: string; field: string; start?: string; end: string; gpa?: string; coursework?: string }
export interface Project { name: string; subtitle?: string; link?: string; tech?: string; bullets: string[] }
export interface Publication { title: string; venue?: string; note?: string; link?: string }
export interface SkillGroup { name: string; items: string[] }
export interface Profile {
  name: string; email: string; phone: string; location: string; address?: string; postal?: string; links: string[]; projects?: Project[]; publications?: Publication[]; skillGroups?: SkillGroup[]; headline: string; summary: string;
  yearsExperience: number; skills: string[]; experience: Experience[]; education: Education[];
}
export interface AiProvider { id: string; name: string; baseUrl: string; keyUrl: string; keyHint: string }
export interface AiDetected { provider: AiProvider | null; baseUrl: string; models: string[]; recommended: string | null }
export interface AiSettings { provider: string; baseUrl: string; model: string; monthlyTokenLimit: number; tokenParam?: "auto" | "max_tokens" | "max_completion_tokens" | "none" }
export interface Preferences { roles: string[]; locations: string[]; remoteOk: boolean; minPay: number | null; levels: string[]; companySizes: string[]; exclude: string[]; country: string; maxAgeDays: number | null; minMatch: number; hideNoPay: boolean; workAuth: string; hideNoSponsor: boolean;
  results: number; maxYears: number | null; useAi: boolean; sources: string[]; customRoles: string[] }
export interface RoleSuggestion { name: string; postings: number; kind: "mine" | "postings" | "common" }
export interface AgentRules { frequency: string; quietStart: number; quietEnd: number; prepareThreshold: number; submitMode: string; notify: string; paused: boolean }
export interface UiSettings { theme: "system" | "light" | "dark"; accent: string; density: string; jobsView: "card" | "list"; appearanceChosen: boolean; sidebarCollapsed?: boolean; hideBubble?: boolean }
export interface RoleResume { role: string; resumeId: string | null; template: string }
export interface Settings {
  onboardingDone: boolean; setupStep: string; setupComplete: boolean; skippedSteps: string[];
  ai: AiSettings; prefs: Preferences; agent: AgentRules; gmail: GmailSettings; template: string; lastDigest: string | null;
  ui: UiSettings; primaryResume: string | null; roleResumes: RoleResume[]; onePage: string[];
  apply?: ApplySettings;
}
/** aiAnswers: "off" rules only; "ask" an Answer-with-AI button; "auto" AI answers and the run carries on. */
export interface ApplySettings { aiAnswers: "off" | "ask" | "auto"; speed: "watch" | "fast" }
export interface OriginalFile { path: string; fileName: string; mime: string }
export interface FillField { id: string; label: string; value: string; status: "filled" | "uploaded" | "needs" | "skipped" | "kept"; required: boolean; note?: string; kind: "text" | "select" | "combo" | "radio" | "buttons" | "multi" | "check" | "consent" | "file"; options?: string[]; by?: "ai" | "you" }
export interface FillReport { state: "running" | "done" | "stopped"; i: number; total: number; current: string; fields: FillField[]; submit: boolean; formFound: boolean; url: string; resumeName: string; rev: number; error: string | null }
export interface Rect { x: number; y: number; w: number; h: number }
/** One application draft that Career Agent carries across an employer's multi-page form. */
export type ApplyStatus = "checking" | "filling" | "continuing" | "needs_input" | "needs_login" | "waiting_form" | "blocked" | "attention" | "stopped" | "review" | "submitted_on_page" | "confirmed";
export interface ApplyRun {
  id: string; jobId: string; employer: string; origin: string; tenant: string; postingRef: string; entryUrl: string; lastUrl: string;
  status: ApplyStatus; attention: string; stepNo: number; stepKey: string; stepTitle: string; pending: string | null; continues: number; createdAt: string; updatedAt: string;
}
export interface ApplyDraft { id: string; jobId: string; company: string; title: string; status: ApplyStatus; stepTitle: string; stepNo: number; lastUrl: string; updatedAt: string }
export interface AtsIssue { severity: "fix" | "improve" | "optional"; title: string; detail: string }
export interface AtsReport { score: number; issues: AtsIssue[]; wordCount: number }
export interface Job {
  id: string; company: string; title: string; location: string; remote: boolean; url: string; source: string; description: string;
  salaryMin: number | null; salaryMax: number | null; currency: string | null; postedAt: string | null; firstSeen: string;
  localScore: number; aiScore: number | null; aiReasons: string | null; aiGaps: string | null; state: string; closed: boolean;
  finalScore: number; shortlist: number | null; reject: string | null; dupCount: number; level: string | null; yearsMin: number | null; sponsor: number | null;
  /** Set once the user has applied: the application's status. */ appStatus: string | null;
  /** An unfinished multi-page application draft. */ draftStatus: ApplyStatus | null; canUndo: boolean;
}
export interface Company { id: number; name: string; ats: string; slug: string; enabled: boolean; status: string; lastChecked: string | null }
export interface ResumeRow {
  id: string; name: string; kind: "master" | "tailored" | "version"; jobId: string | null; template: string; content: string; changes: string;
  atsScore: number | null; status: string; createdAt: string; updatedAt: string;
}
export interface Change { section: string; before: string; after: string; reason: string; unverified: string[] }
export interface Application {
  id: string; jobId: string; status: string; resumeId: string | null; notes: string; createdAt: string; updatedAt: string; title: string; company: string; url: string;
  location: string; stageAt: string; source: "app" | "email" | "manual" | string; lastEvent: string | null; lastEventAt: string | null; emails: number; canUndo: boolean;
}
export interface AppEvent { id: number; at: string; kind: string; title: string; detail: string; emailId: string | null; source: string }
export interface GmailSettings { clientId: string; email: string; lastSync: string | null; unclear: string; needsReconnect?: boolean }
/** state: "setup" no Google client, "off" ready to connect, "on" reading, "reconnect" Google stopped the permission. */
export interface GmailStatus { state: "setup" | "off" | "on" | "reconnect"; client: "" | "built-in" | "own"; unverified: boolean; connecting: boolean; email: string; lastSync: string | null; lastError?: string | null; lastAttempt?: string | null; unclear: string; held: number; read: number }
export const gmailOn = (g: GmailStatus | null | undefined) => !!g && (g.state === "on" || g.state === "reconnect");
export interface SyncReport { checked: number; updated: number; added: number; held: number; ignored: number }
export interface AppChoice { id: string; title: string; status: string }
export interface HeldEmail { id: string; fromName: string; fromAddr: string; subject: string; snippet: string; receivedAt: string; kind: string | null; company: string | null; role: string | null; aiNote: string | null; holdReason: string | null; choices: AppChoice[] }
export interface EmailView { id: string; fromName: string; fromAddr: string; subject: string; body: string; receivedAt: string; threadId: string }
export interface ScanProgress {
  scanId: number; running: boolean; companiesTotal: number; companiesChecked: number; jobsFound: number; newJobs: number;
  matched: number; strong: number; message: string; phase?: string; current?: string; recent?: ScanItem[]; discovered?: number; startedAt: string; finishedAt: string | null; error: string | null;
  considered?: number; fit?: number; read?: number; aiChecked?: number;
}
export interface ScanItem { company: string; source: string; found: number; new: number; status: string }
export interface Discovered { ats: string; slug: string; name: string; source: string; jobs: number; firstSeen: string }
export interface Bootstrap { settings: Settings; hasKey: boolean; hasProfile: boolean; platform: string; version: string }
export interface ImportResult { profile: Profile; ats: AtsReport; pages: number | null; words: number; fileName: string; aiError: string | null }
export type DashRange = "today" | "7d" | "30d" | "90d" | "all";
export type DashSource = "all" | "app" | "email" | "manual";
export interface Dashboard {
  range: DashRange; source: DashSource; today: number; week: number; streak: number; applied: number; previous: number | null;
  replied: number; interviews: number; offers: number; rejected: number;
  series: { label: string; start: string; count: number }[];
  statuses: { name: string; count: number }[]; sources: { name: string; count: number }[]; companies: { name: string; count: number }[];
  recent: { at: string; kind: string; title: string; company: string; jobTitle: string; jobId: string; source: string }[];
  drafts: number; draftsNeedYou: number; draftsReview: number;
}
export interface Today {
  strong: Job[]; strongCount: number; pipeline: { saved: number; applied: number; interviewing: number; offers: number };
  needsApproval: ResumeRow[]; lastScan: ScanProgress | null; jobsTracked: number;
}
export interface ScanStatus { current: ScanProgress | null; lastFinished: string | null; nextScan: string | null }
export interface Answer { key: string; question: string; value: string }
export interface Activity { ts: string; kind: string; message: string }
export interface DataStats { jobs: number; applications: number; resumes: number; bytes: number; path: string; logPath: string }

function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (inTauri) return tauriInvoke<T>(cmd, args);
  return import("./mock").then((m) => m.mock<T>(cmd, args ?? {}));
}

/** Browser preview only: lets the mock backend send events the way the real one does. */
const mockListeners = new Map<string, Set<(p: unknown) => void>>();
export function mockEmit(event: string, payload: unknown) { mockListeners.get(event)?.forEach((cb) => cb(payload)); }
export function listen<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  if (inTauri) return tauriListen<T>(event, (e) => cb(e.payload));
  const set = mockListeners.get(event) ?? new Set();
  set.add(cb as (p: unknown) => void);
  mockListeners.set(event, set);
  return Promise.resolve(() => { set.delete(cb as (p: unknown) => void); });
}

export interface QuickJob { jobId: string; company: string; title: string; url: string; existing: boolean; status: string | null }
export interface BrowserTab { browser: string; url: string; title: string; front: boolean }

export const api = {
  bootstrap: () => call<Bootstrap>("app_bootstrap"),
  /** A job from any link (pasted, dropped, or a browser tab): added to Career Agent, or found if it's already here. */
  quickAdd: (url: string) => call<QuickJob>("quick_add", { url }),
  /** Brings Career Agent forward on the job; with apply, Auto-apply starts there. */
  quickOpen: (jobId: string, apply: boolean) => call<void>("quick_open", { jobId, apply }),
  /** The page open in each running browser (Mac; asks macOS for permission once per browser). */
  browserTabs: () => call<BrowserTab[]>("browser_tabs"),
  bubbleShow: (show: boolean) => call<void>("bubble_show", { show }),
  bubbleExpand: (open: boolean) => call<void>("bubble_expand", { open }),
  saveSettings: (settings: Settings) => call<Settings>("save_settings", { settings }),
  setAiKey: (key: string) => call<void>("set_ai_key", { key }),
  clearAiKey: () => call<void>("clear_ai_key"),
  testAi: (baseUrl: string, key?: string) => call<string[]>("test_ai", { baseUrl, key: key ?? null }),
  listChatModels: (baseUrl: string, key?: string) => call<{ models: string[]; recommended: string | null }>("list_chat_models", { baseUrl, key: key ?? null }),
  /** key: check a new key before saving it. */
  checkModel: (baseUrl: string, model: string, key?: string) => call<void>("check_model", { baseUrl, model, key: key ?? null }),
  /** Recognizes the provider from the key and confirms it by listing the key's models there. */
  aiDetect: (key?: string, baseUrl?: string) => call<AiDetected>("ai_detect", { key: key ?? null, baseUrl: baseUrl ?? null }),
  aiProviders: () => call<AiProvider[]>("ai_providers"),
  aiUsage: () => call<{ tokensThisMonth: number; limit: number }>("ai_usage"),
  importResume: (path: string) => call<ImportResult>("import_resume", { path }),
  cancelImport: () => call<void>("cancel_import"),
  getProfile: () => call<Profile | null>("get_profile"),
  saveProfile: (profile: Profile) => call<void>("save_profile", { profile }),
  atsMaster: () => call<AtsReport>("ats_master"),
  eraseAll: () => call<void>("erase_all_data"),
  listAnswers: () => call<Answer[]>("list_answers"),
  saveAnswers: (answers: Answer[]) => call<void>("save_answers", { answers }),
  companies: () => call<Company[]>("companies_list"),
  addCompany: (url: string, name?: string) => call<Company>("company_add", { url, name: name ?? null }),
  toggleCompany: (id: number, enabled: boolean) => call<void>("company_toggle", { id, enabled }),
  scanNow: () => call<ScanProgress>("scan_now"),
  searchStart: (prefs: Preferences) => call<ScanProgress>("search_start", { prefs }),
  roleSuggest: (q: string, exclude: string[]) => call<RoleSuggestion[]>("role_suggest", { q, exclude }),
  appEvents: (id: string) => call<AppEvent[]>("application_events", { id }),
  addApplication: (company: string, title: string, url: string, status: string) => call<void>("application_add", { company, title, url, status }),
  appNote: (id: string, note: string) => call<void>("application_note", { id, note }),
  gmailStatus: () => call<GmailStatus>("gmail_status"),
  /** The JSON file Google Cloud gives for a Desktop OAuth client (advanced: use your own client). */
  gmailSetClient: (json: string) => call<void>("gmail_set_client", { json }),
  gmailClearClient: () => call<void>("gmail_clear_client"),
  /** Opens Google's permission page in the default browser; resolves with the Gmail address once granted. */
  gmailConnect: (hint?: string) => call<string>("gmail_connect", { hint: hint ?? null }),
  gmailCancel: () => call<void>("gmail_cancel"),
  googleSession: () => call<boolean>("google_session"),
  /** Google accounts signed in to Career Agent's browser (asked of Google, using that browser's sign-in). */
  googleAccounts: () => call<{ email: string }[]>("google_accounts"),
  /** On Google's own pages in the browser: notes which accounts are signed in (or that you signed out). */
  googleNotePage: () => call<{ email: string }[]>("google_note_page"),
  dashboard: (range: DashRange, source: DashSource) => call<Dashboard>("dashboard", { range, source }),
  appliedCounts: () => call<{ today: number; week: number }>("applied_counts"),
  /** Undoes a mistaken "Applied". */
  appliedUndo: (jobId: string) => call<void>("applied_undo", { jobId }),
  gmailDisconnect: () => call<void>("gmail_disconnect"),
  gmailSync: () => call<SyncReport>("gmail_sync"),
  emailsHeld: () => call<HeldEmail[]>("emails_held"),
  emailGet: (id: string) => call<EmailView>("email_get", { id }),
  emailDecide: (id: string, kind: string, company?: string, applicationId?: string) => call<void>("email_decide", { id, kind, company: company ?? null, applicationId: applicationId ?? null }),
  emailAskAi: (ids: string[]) => call<number>("email_ask_ai", { ids }),
  scanStatus: () => call<ScanStatus>("scan_status"),
  jobs: (tab: string, search?: string) => call<Job[]>("jobs_list", { query: { tab, search: search || null, limit: 1500 } }),
  job: (id: string) => call<Job>("job_get", { id }),
  setJobState: (id: string, state: string) => call<void>("job_set_state", { id, state }),
  rankJob: (id: string) => call<Job>("job_rank", { id }),
  today: () => call<Today>("today"),
  resumes: () => call<ResumeRow[]>("resumes_list"),
  tailor: (jobId: string) => call<ResumeRow>("resume_tailor", { jobId }),
  setResumeStatus: (id: string, status: string) => call<void>("resume_set_status", { id, status }),
  exportResume: (id: string, template: string, path: string) => call<string>("resume_export", { id, template, path }),
  applications: () => call<Application[]>("applications_list"),
  setApplication: (jobId: string, status: string, notes?: string) => call<void>("application_set", { jobId, status, notes: notes ?? null }),
  activity: (limit = 100) => call<Activity[]>("activity_list", { limit }),
  dataStats: () => call<DataStats>("data_stats"),
  exportData: (path: string) => call<string>("export_data", { path }),
  createResume: (name: string, fromId: string | null, template: string) => call<ResumeRow>("resume_create", { name, fromId, template }),
  updateResume: (id: string, patch: { name?: string; template?: string; profile?: Profile }) => call<ResumeRow>("resume_update", { id, patch }),
  deleteResume: (id: string) => call<void>("resume_delete", { id }),
  resumeForJob: (jobId: string) => call<{ resume: ResumeRow | null; template: string }>("resume_for_job_cmd", { jobId }),
  previewSet: (key: string, html: string) => call<void>("resume_preview_set", { key, html }),
  printResume: (key: string, title: string) => call<void>("resume_print", { key, title }),
  originalResume: () => call<OriginalFile | null>("original_resume"),
  browserOpen: (rect: Rect, jobId: string | null, url?: string) => call<string>("browser_open", { rect, jobId, url: url ?? null }),
  browserBounds: (rect: Rect) => call<void>("browser_bounds", { rect }),
  browserVisible: (visible: boolean) => call<void>("browser_visible", { visible }),
  browserClose: () => call<void>("browser_close"),
  browserGo: (action: "back" | "forward" | "reload" | string) => call<void>("browser_go", { action }),
  /** "started", "none" (no form), "busy", or "frame:<url>" (the form is in a frame from that address). */
  autofill: () => call<string>("autofill_run"),
  autofillPoll: () => call<string>("autofill_poll").then((s) => JSON.parse(s) as FillReport | null),
  autofillSet: (id: string, value: string) => call<void>("autofill_set", { id, value }),
  autofillFocus: (id: string) => call<void>("autofill_focus", { id }),
  autofillStop: () => call<void>("autofill_stop"),
  /** Starts or resumes the multi-page application for the job open in the browser. */
  /** The page open now is this job's application (after a move Career Agent couldn't match itself). */
  applyRebind: () => call<unknown>("apply_rebind"),
  applyStart: (clearPending = false) => call<ApplyRun>("apply_start", { clearPending }),
  applyStop: () => call<void>("apply_stop"),
  /** Answers this page's open questions with AI (never identity, work authorization, pay or consent). */
  applyAiAnswer: () => call<number>("apply_ai_answer"),
  /** Notices the employer's "application submitted" page for this job's draft. */
  applyCheckPage: () => call<ApplyRun | null>("apply_check_page"),
  applyRunForJob: (jobId: string) => call<ApplyRun | null>("apply_run_for_job", { jobId }),
  applyDrafts: () => call<ApplyDraft[]>("apply_drafts"),
  /** The only way an application is recorded as Applied: the user says they pressed the employer's Submit. */
  applyConfirmSubmitted: (jobId: string) => call<void>("apply_confirm_submitted", { jobId }),
  applyDiscard: (runId: string) => call<void>("apply_discard", { runId }),
  devTools: () => call<boolean>("dev_tools"),
  devSeedPortal: () => call<number>("dev_seed_portal"),
  discovered: () => call<Discovered[]>("discovered_list"),
  decideDiscovered: (items: [string, string][], add: boolean) => call<number>("discovered_decide", { items, add }),
};

/** URL of the app's resume:// protocol (Windows serves custom protocols over http://<scheme>.localhost). */
export const resumeUrl = (key: string) => (/Windows/.test(navigator.userAgent) ? `http://resume.localhost/${key}` : `resume://localhost/${key}`);

export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return "Something went wrong.";
}
