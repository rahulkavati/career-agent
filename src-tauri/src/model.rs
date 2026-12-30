//! Shared data types. Everything here is serialized to the UI as camelCase JSON.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    pub name: String,
    pub email: String,
    pub phone: String,
    pub location: String,
    /// Street address and postal code, only for application forms that ask for them. Kept on this device.
    pub address: String,
    pub postal: String,
    pub links: Vec<String>,
    pub headline: String,
    pub summary: String,
    pub years_experience: f32,
    pub skills: Vec<String>,
    /// Skills under the resume's own headings ("Languages", "AI / ML"), when it groups them.
    pub skill_groups: Vec<SkillGroup>,
    pub experience: Vec<Experience>,
    pub education: Vec<Education>,
    pub projects: Vec<Project>,
    pub publications: Vec<Publication>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct SkillGroup {
    pub name: String,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Project {
    pub name: String,
    /// What it is, as the resume puts it after the name ("On-Device AI Voice Assistant").
    pub subtitle: String,
    pub link: String,
    /// The technology line ("Rust, React, TypeScript, local LLMs").
    pub tech: String,
    pub bullets: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Publication {
    pub title: String,
    /// Where and when ("IEEE CCWC 2025"), and your part ("First author").
    pub venue: String,
    pub note: String,
    pub link: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Experience {
    pub title: String,
    pub company: String,
    pub location: String,
    pub start: String,
    pub end: String,
    pub bullets: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Education {
    pub school: String,
    pub degree: String,
    pub field: String,
    /// When you started ("Aug 2023" or "2023"): forms ask for it as "From" or "First year attended".
    pub start: String,
    pub end: String,
    pub gpa: String,
    /// "Relevant coursework" as the resume lists it.
    pub coursework: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub onboarding_done: bool,
    pub setup_step: String,
    pub setup_complete: bool,
    pub skipped_steps: Vec<String>,
    pub ai: AiSettings,
    pub prefs: Preferences,
    pub agent: AgentRules,
    pub gmail: crate::gmail::GmailSettings,
    pub template: String,
    pub last_digest: Option<String>,
    pub ui: UiSettings,
    /// Resume used for applications when a role has no resume of its own.
    pub primary_resume: Option<String>,
    /// Which resume and template to use for each target role.
    pub role_resumes: Vec<RoleResume>,
    /// Resumes the user wants squeezed onto one page.
    pub one_page: Vec<String>,
    pub apply: ApplySettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ApplySettings {
    /// Fields the rules can't fill: "off" (leave them for you; nothing goes to the AI), "ask" (a button answers them
    /// with AI when you press it), or "auto" (AI answers them and the application carries on; you check at Review).
    pub ai_answers: String,
    /// "watch" (scrolls to each field so you can follow) or "fast".
    pub speed: String,
}

impl Default for ApplySettings {
    fn default() -> Self {
        Self { ai_answers: "ask".into(), speed: "watch".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiSettings {
    /// "system", "light" or "dark"
    pub theme: String,
    /// "orange", "blue", "green", "violet" or "graphite"
    pub accent: String,
    /// "comfortable" or "compact"
    pub density: String,
    /// "card" or "list"
    pub jobs_view: String,
    pub appearance_chosen: bool,
    /// Sidebar shows icons only.
    pub sidebar_collapsed: bool,
    /// The floating Career Agent button is hidden (it's shown unless the user hides it).
    pub hide_bubble: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self { theme: "system".into(), accent: "orange".into(), density: "comfortable".into(), jobs_view: "card".into(), appearance_chosen: false, sidebar_collapsed: false, hide_bubble: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct RoleResume {
    pub role: String,
    /// None means "use the primary resume".
    pub resume_id: Option<String>,
    pub template: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            onboarding_done: false,
            setup_step: "key".into(),
            setup_complete: false,
            skipped_steps: vec![],
            ai: AiSettings::default(),
            prefs: Preferences::default(),
            agent: AgentRules::default(),
            gmail: Default::default(),
            template: "jake".into(),
            last_digest: None,
            ui: UiSettings::default(),
            primary_resume: None,
            role_resumes: vec![],
            one_page: vec![],
            apply: ApplySettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AiSettings {
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub monthly_token_limit: u64,
    /// How the answer-length limit is sent: "auto" (adapts to what the model accepts), "max_tokens",
    /// "max_completion_tokens" (newer OpenAI models), or "none" (no limit sent).
    pub token_param: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            provider: "nvidia".into(),
            base_url: "https://integrate.api.nvidia.com/v1".into(),
            model: "meta/llama-3.3-70b-instruct".into(),
            monthly_token_limit: 3_000_000,
            token_param: "auto".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub roles: Vec<String>,
    pub locations: Vec<String>,
    pub remote_ok: bool,
    pub min_pay: Option<u32>,
    pub levels: Vec<String>,
    pub company_sizes: Vec<String>,
    pub exclude: Vec<String>,
    /// Country the user can work in: "US", "CA", "UK", "IN", "DE" or "any".
    pub country: String,
    /// Only keep jobs posted within this many days. None keeps every open job.
    pub max_age_days: Option<u32>,
    /// Lowest match score that shows under "For you".
    pub min_match: u8,
    /// Hide jobs that don't list pay.
    pub hide_no_pay: bool,
    /// The user's work authorization: "citizen", "green_card", "opt", "stem_opt", "h1b", "other_visa" or "".
    pub work_auth: String,
    /// Hide jobs that say they can't sponsor or need citizenship.
    pub hide_no_sponsor: bool,
    /// How many of the best jobs a search returns (25–100).
    pub results: u32,
    /// Hide jobs asking for more years of experience than this. None: your years plus two.
    pub max_years: Option<f32>,
    /// Let the AI double-check the best matches after a search.
    pub use_ai: bool,
    /// Which kinds of sources a search covers: "boards" (company career pages), "workday" (large employers), "hn" (startups).
    pub sources: Vec<String>,
    /// Roles the user typed that weren't in the suggestions, offered first next time.
    pub custom_roles: Vec<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            roles: vec![],
            locations: vec![],
            remote_ok: true,
            min_pay: None,
            levels: vec![],
            company_sizes: vec![],
            exclude: vec![],
            country: "US".into(),
            max_age_days: None,
            min_match: 50,
            hide_no_pay: false,
            work_auth: String::new(),
            hide_no_sponsor: false,
            results: 50,
            max_years: None,
            use_ai: true,
            sources: vec!["boards".into(), "workday".into(), "hn".into()],
            custom_roles: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentRules {
    /// One of: 1h, 3h, 6h, 2d, 1d, manual
    pub frequency: String,
    pub quiet_start: u8,
    pub quiet_end: u8,
    pub prepare_threshold: u8,
    /// "me" (user presses submit) or "agent" (submit after approval)
    pub submit_mode: String,
    /// "digest" or "every"
    pub notify: String,
    pub paused: bool,
}

impl Default for AgentRules {
    fn default() -> Self {
        Self {
            frequency: "3h".into(),
            quiet_start: 22,
            quiet_end: 8,
            prepare_threshold: 85,
            submit_mode: "me".into(),
            notify: "digest".into(),
            paused: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AtsIssue {
    /// "fix", "improve" or "optional"
    pub severity: String,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AtsReport {
    pub score: u8,
    pub issues: Vec<AtsIssue>,
    pub word_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub company: String,
    pub title: String,
    pub location: String,
    pub remote: bool,
    pub url: String,
    pub source: String,
    pub description: String,
    pub salary_min: Option<f64>,
    pub salary_max: Option<f64>,
    pub currency: Option<String>,
    pub posted_at: Option<String>,
    pub first_seen: String,
    pub local_score: f64,
    pub ai_score: Option<i64>,
    pub ai_reasons: Option<String>,
    pub ai_gaps: Option<String>,
    pub state: String,
    pub closed: bool,
    pub final_score: f64,
    /// Rank in the top-100 shortlist, 1 = best.
    pub shortlist: Option<i64>,
    /// Why the job is hidden, when it is.
    pub reject: Option<String>,
    /// Other postings of the same role (other locations or sources) merged into this one.
    pub dup_count: i64,
    pub level: Option<String>,
    pub years_min: Option<f64>,
    /// 1: says it sponsors visas; 0: says it can't; None: doesn't say.
    pub sponsor: Option<i64>,
    /// The application's status when the user has applied (applied, interviewing, offer, rejected...).
    pub app_status: Option<String>,
    /// An unfinished multi-page application draft's status (needs_input, review...).
    pub draft_status: Option<String>,
    /// A mistaken "Applied" can still be undone.
    pub can_undo: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Company {
    pub id: i64,
    pub name: String,
    pub ats: String,
    pub slug: String,
    pub enabled: bool,
    pub status: String,
    pub last_checked: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ResumeRow {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub job_id: Option<String>,
    pub template: String,
    pub content: String,
    pub changes: String,
    pub ats_score: Option<i64>,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Application {
    pub id: String,
    pub job_id: String,
    pub status: String,
    pub resume_id: Option<String>,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
    pub title: String,
    pub company: String,
    pub url: String,
    pub location: String,
    /// When the current status started.
    pub stage_at: String,
    /// app (applied through Career Agent), email (found in Gmail), manual (added by hand)
    pub source: String,
    pub last_event: Option<String>,
    pub last_event_at: Option<String>,
    pub emails: i64,
    /// A mistaken "Applied" can still be undone.
    pub can_undo: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub scan_id: i64,
    pub running: bool,
    pub companies_total: i64,
    pub companies_checked: i64,
    pub jobs_found: i64,
    pub new_jobs: i64,
    pub matched: i64,
    pub strong: i64,
    pub message: String,
    /// "checking", "matching", "ranking" or "done"
    pub phase: String,
    /// The company checked most recently.
    pub current: String,
    /// The latest companies checked, newest first (at most 40).
    pub recent: Vec<ScanItem>,
    /// New companies found that wait for the user's decision.
    pub discovered: i64,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub error: Option<String>,
    /// The search funnel: open jobs looked at, those that pass your filters, read in full, and checked by the AI.
    pub considered: i64,
    pub fit: i64,
    pub read: i64,
    pub ai_checked: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanItem {
    pub company: String,
    pub source: String,
    pub found: i64,
    pub new: i64,
    /// "ok", "not_found" or "error"
    pub status: String,
}
