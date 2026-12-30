//! The apply coordinator: carries one application through an employer's multi-page form.
//!
//! The user opens the posting and signs in themselves. On each page the coordinator first *observes* the portal
//! (heading, progress indicator, visible controls, errors) and checks the page still belongs to the job it started
//! with (origin, the employer's portal on that origin, the employer's name, the posting). Only then does it fill
//! empty fields from verified data, read every answer back, and press the page's Continue button exactly once.
//! The intended transition is written to SQLite *before* the click, so a quit at any moment can be reconciled on
//! restart by looking at the portal's actual draft instead of clicking again.
//!
//! It stops at the employer's final Review page. It has no way to press Submit, and it never records an
//! application as Applied: only the user's own confirmation does that.
use crate::db::{self, Db};
use crate::error::{Result, msg};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const OBSERVE_JS: &str = include_str!("observe.js");

pub fn observe_script() -> String {
    format!("({OBSERVE_JS})(\"observe\")")
}
pub fn continue_script(attempt: &str) -> String {
    format!("({OBSERVE_JS})(\"continue\",{})", serde_json::to_string(attempt).unwrap_or_default())
}

// ---------- what the page shows ----------

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Progress {
    pub label: String,
    pub current: i64,
    pub total: i64,
}

/// One observation of the portal page.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Obs {
    pub url: String,
    pub ready: bool,
    pub busy: bool,
    /// form | review | login | posting | confirmation | unknown
    pub kind: String,
    pub heading: String,
    pub progress: Progress,
    pub step_key: String,
    pub fields: i64,
    pub labels: Vec<String>,
    pub errors: Vec<String>,
    pub invalid: Vec<String>,
    pub continue_text: Option<String>,
    pub submit_text: Option<String>,
    pub employer: Option<String>,
    pub posting_ref: Option<String>,
    pub frames: Vec<String>,
    pub attempt: Option<String>,
    pub marker: Option<String>,
    pub filling: bool,
}

impl Obs {
    fn settled(&self) -> bool {
        self.ready && !self.busy && !self.filling
    }
    fn title(&self) -> String {
        if !self.heading.is_empty() { self.heading.clone() } else if !self.progress.label.is_empty() { self.progress.label.clone() } else { "this page".into() }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FillField {
    pub id: String,
    pub label: String,
    pub value: String,
    pub status: String,
    pub required: bool,
    pub kind: String,
    pub note: Option<String>,
    pub options: Vec<String>,
    /// "ai" when the AI wrote this answer.
    pub by: Option<String>,
    /// Where the fill's own answer came from: "profile", "answer", "section", "custom", or "" when no rule knew the question.
    pub src: Option<String>,
    /// The numbered block the field sits in ("Work Experience 2"), if any.
    pub section: Option<String>,
    /// The whole answer when `value` is a shortened preview.
    pub full: Option<String>,
    /// A known question (profile or Application answers) with nothing saved for it yet.
    pub empty: bool,
    /// That question's Application answers key, when it has one.
    pub akey: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FillState {
    pub state: String,
    pub fields: Vec<FillField>,
    pub url: String,
}

/// The page the coordinator works on: the app's browser, or a test browser driving the synthetic portal.
pub trait Page: Send + Sync {
    fn observe(&self) -> impl Future<Output = Result<Obs>> + Send;
    /// Starts filling the current page. "started", "none", "busy" or "frame:<src>".
    fn start_fill(&self) -> impl Future<Output = Result<String>> + Send;
    fn fill_state(&self) -> impl Future<Output = Result<Option<FillState>>> + Send;
    /// Reads every answer back from the page.
    fn verify(&self) -> impl Future<Output = Result<Option<FillState>>> + Send;
    fn stop_fill(&self) -> impl Future<Output = ()> + Send;
    /// Presses the page's Continue button once; false if there is none.
    fn click_continue(&self, attempt: &str) -> impl Future<Output = Result<bool>> + Send;
    fn navigate(&self, url: &str) -> impl Future<Output = Result<()>> + Send;
    /// Puts an answer into one field the fill reported (by its id); `by` is "ai" for an AI-written answer.
    fn set_field(&self, id: &str, value: &str, by: &str) -> impl Future<Output = Result<bool>> + Send;
}

/// One field the rules couldn't fill, as offered to the AI.
#[derive(Serialize, Clone, Debug)]
pub struct AskField {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub options: Vec<String>,
    pub required: bool,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct AiAnswer {
    pub id: String,
    pub value: String,
}

/// Answers fields the rules couldn't fill (the AI, in the app; a script, in tests).
pub trait Assist: Send + Sync {
    fn answer(&self, fields: Vec<AskField>) -> futures_util::future::BoxFuture<'_, Result<Vec<AiAnswer>>>;
}

/// Questions the AI must never answer for the user: identity and demographics, legal status, money, and anything that
/// signs, certifies or consents. These come only from the user's own saved answers or the user.
pub fn ai_may_answer(f: &FillField) -> bool {
    if f.kind == "consent" || f.kind == "file" || f.kind == "check" {
        return false;
    }
    let l = f.label.to_lowercase();
    let never = regex::Regex::new(r"(?x)
        race|ethnic|hispanic|latin[oax]|gender|\bsex\b|sexual|orientation|transgender|pronoun|veteran|disab|religio|
        criminal|convict|felon|arrest|ssn|social\s+security|date\s+of\s+birth|birth\s*date|\bage\b|
        sponsor|visa|authori[sz]|citizen|immigration|work\s+permit|right\s+to\s+work|
        salary|compensation|pay\s+(expect|range|requirement)|desired\s+pay|wage|
        signature|sign\s+here|certify|attest|acknowledg|i\s+agree|consent|terms|privacy\s+policy|password|
        extension|\bext\b|country\s+code|phone\s+code|dial(l)?ing\s+code|
        address|street|postal|post\s*code|\bzip\b").unwrap();
    !never.is_match(&l)
}

/// The fields to offer the AI: required ones the rules couldn't fill, and optional ones left blank (the AI leaves an
/// optional field empty unless the résumé or job clearly answers it).
pub fn ai_fields(fields: &[FillField]) -> Vec<AskField> {
    fields.iter()
        .filter(|f| (f.status == "needs" || (f.status == "skipped" && !f.label.trim().is_empty())) && ai_may_answer(f))
        .map(|f| AskField { id: f.id.clone(), label: f.label.clone(), kind: f.kind.clone(), options: f.options.clone(), required: f.required })
        .collect()
}

// ---------- which application a page belongs to ----------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Binding {
    pub employer: String,
    pub origin: String,
    pub tenant: String,
    pub posting_ref: String,
}

pub fn origin_of(url: &str) -> String {
    match tauri::Url::parse(url) {
        Ok(u) => match (u.host_str(), u.port()) {
            (Some(h), Some(p)) => format!("{}://{}:{}", u.scheme(), h.to_lowercase(), p),
            (Some(h), None) => format!("{}://{}", u.scheme(), h.to_lowercase()),
            _ => String::new(),
        },
        Err(_) => String::new(),
    }
}

/// The employer's portal on a host that serves many employers: Workday's site name, Lever/Ashby's company,
/// Greenhouse's board, a path tenant. Locale segments ("en-US") are skipped.
pub fn tenant_of(url: &str) -> String {
    let Ok(u) = tauri::Url::parse(url) else { return String::new() };
    let host = u.host_str().unwrap_or("").to_lowercase();
    if let Some((_, v)) = u.query_pairs().find(|(k, _)| k == "for") {
        return format!("{host}/{}", v.to_lowercase());
    }
    let locale = regex::Regex::new(r"^[a-z]{2}(-[A-Za-z]{2})?$").unwrap();
    let seg = u.path_segments().into_iter().flatten().find(|s| !s.is_empty() && !locale.is_match(s) && !matches!(*s, "embed" | "jobs" | "careers"));
    format!("{host}/{}", seg.unwrap_or("").to_lowercase())
}

/// The posting's reference in a URL: "ACME-101", Workday's "..._R12345" / "_JR1990001".
pub fn ref_of(url: &str) -> Option<String> {
    let path = tauri::Url::parse(url).ok().map(|u| u.path().to_string()).unwrap_or_default();
    let re = regex::Regex::new(r"/job/(?:[^?#]*?_)?([A-Z]{2,8}-\d{2,}|[A-Z]{0,4}\d{4,}(?:-\d+)?)(?:/|$)").unwrap();
    re.captures(&path).map(|c| c[1].to_string())
}

fn tokens(s: &str) -> Vec<String> {
    const STOP: &[&str] = &["the", "inc", "llc", "ltd", "corp", "corporation", "company", "co", "careers", "career", "jobs", "job", "group", "holdings", "technologies", "plc"];
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1 && !STOP.contains(w)).map(String::from).collect()
}

pub fn employer_matches(seen: &str, expected: &str) -> bool {
    let a = tokens(seen);
    let b = tokens(expected);
    a.is_empty() || b.is_empty() || a.iter().any(|w| b.contains(w))
}

/// Names a page may give that belong to the job system, not the employer ("Workday", "Careers").
fn is_platform_name(s: &str) -> bool {
    let t = s.trim().to_lowercase();
    let platforms = ["workday", "greenhouse", "lever", "ashby", "icims", "jobvite", "jazzhr", "applytojob", "smartrecruiters", "workable", "taleo", "oracle", "successfactors", "ukg", "ultipro", "adp", "paylocity", "bamboohr", "rippling", "breezy", "recruitee", "teamtailor", "dover", "careers", "jobs", "career site", "job board", "apply"];
    t.is_empty() || platforms.iter().any(|p| t == *p || t == format!("{p} careers") || t == format!("careers at {p}") || t.starts_with(&format!("{p} ")) && t.split_whitespace().count() <= 2)
}

/// Hosts of job systems that run applications for many employers.
const JOB_SYSTEMS: &[&str] = &[
    "greenhouse.io", "lever.co", "ashbyhq.com", "myworkdayjobs.com", "myworkdaysite.com", "workday.com", "smartrecruiters.com", "workable.com",
    "icims.com", "jobvite.com", "breezy.hr", "recruitee.com", "applytojob.com", "jazzhr.com", "taleo.net", "successfactors.com", "successfactors.eu",
    "oraclecloud.com", "ultipro.com", "ukg.net", "paylocity.com", "adp.com", "bamboohr.com", "rippling.com", "dover.com", "teamtailor.com",
    "pinpointhq.com", "personio.de", "personio.com", "eightfold.ai", "phenompeople.com", "avature.net",
];

/// The site an address belongs to: "careers.acme.com" and "jobs.acme.com" are both "acme.com".
pub fn site_of(url_or_origin: &str) -> String {
    let host = tauri::Url::parse(url_or_origin).ok().and_then(|u| u.host_str().map(str::to_lowercase)).unwrap_or_default();
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return host;
    }
    let two = labels[labels.len() - 2..].join(".");
    // Country domains such as acme.co.uk keep three labels.
    if labels.len() >= 3 && (["co", "com", "org", "net", "ac", "gov"].contains(&labels[labels.len() - 2]) && labels[labels.len() - 1].len() == 2) {
        return labels[labels.len() - 3..].join(".");
    }
    two
}

/// After a move to another site: is it still this employer's application? Yes for the employer's own site under
/// another name (careers.acme.com → jobs.acme.com), and for a job system's page that names this employer in its
/// address or on the page. Anything else waits for the user to say so.
pub fn same_application(b: &Binding, company_slug: &str, o: &Obs) -> bool {
    if site_of(&o.url) == site_of(&b.origin) && !site_of(&o.url).is_empty() {
        return true;
    }
    let host = tauri::Url::parse(&o.url).ok().and_then(|u| u.host_str().map(str::to_lowercase)).unwrap_or_default();
    if !JOB_SYSTEMS.iter().any(|j| host == *j || host.ends_with(&format!(".{j}"))) {
        return false;
    }
    let addr = o.url.to_lowercase();
    let slug = company_slug.to_lowercase();
    let squashed: String = b.employer.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    let named_in_address = (slug.len() >= 3 && addr.contains(&slug))
        || (squashed.len() >= 4 && addr.replace(['-', '_', '.'], "").contains(&squashed))
        || tokens(&b.employer).iter().any(|w| w.len() >= 4 && addr.contains(w.as_str()));
    let named_on_page = o.employer.as_deref().map(|e| !is_platform_name(e) && !tokens(e).is_empty() && employer_matches(e, &b.employer)).unwrap_or(false);
    named_in_address || named_on_page
}

pub fn binding_for(employer: &str, url: &str) -> Binding {
    Binding { employer: employer.to_string(), origin: origin_of(url), tenant: tenant_of(url), posting_ref: ref_of(url).unwrap_or_default() }
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    Ok,
    Login,
    Wrong(String),
}

fn looks_like_login_url(url: &str) -> bool {
    let u = url.to_lowercase();
    ["/login", "/signin", "/sign-in", "/sso", "/oauth", "/authorize", "/saml", "/auth/"].iter().any(|k| u.contains(k))
}

/// Does this page belong to the application the run was started for? Checked before every fill and every click.
pub fn check(b: &Binding, o: &Obs) -> Verdict {
    let origin = origin_of(&o.url);
    let same_origin = origin == b.origin;
    if same_origin && tenant_of(&o.url) != b.tenant {
        return Verdict::Wrong("This page is another employer's portal on the same job system.".into());
    }
    if o.kind == "login" || (o.kind != "form" && o.kind != "review" && looks_like_login_url(&o.url)) {
        return Verdict::Login;
    }
    if !same_origin {
        let host = origin.split("://").nth(1).unwrap_or(&origin).to_string();
        return Verdict::Wrong(format!("The browser moved to {host}, which isn't {}'s application.", b.employer));
    }
    if let Some(e) = o.employer.as_deref().filter(|e| !e.trim().is_empty() && !is_platform_name(e)) {
        if !employer_matches(e, &b.employer) {
            return Verdict::Wrong(format!("This page says it's {e}, not {}.", b.employer));
        }
    }
    if let Some(r) = o.posting_ref.as_deref() {
        if !b.posting_ref.is_empty() && !r.eq_ignore_ascii_case(&b.posting_ref) {
            return Verdict::Wrong(format!("This page is for posting {r}, not {}.", b.posting_ref));
        }
    }
    Verdict::Ok
}

/// An application form embedded from a job system is followed only to a known job system's site, and only when the
/// address names this employer or this posting.
pub fn frame_allowed(b: &Binding, company_slug: &str, src: &str) -> bool {
    let ats = regex::Regex::new(r"^https://([a-z0-9-]+\.)*(greenhouse\.io|lever\.co|ashbyhq\.com|myworkdayjobs\.com|smartrecruiters\.com|workable\.com|icims\.com|jobvite\.com|breezy\.hr|recruitee\.com)(/|$|\?)").unwrap();
    if !ats.is_match(src) {
        return false;
    }
    let s = src.to_lowercase();
    let slug_hit = company_slug.len() >= 3 && (s.contains(&format!("for={}", company_slug.to_lowercase())) || s.contains(&format!("/{}/", company_slug.to_lowercase())) || s.contains(&format!("//{}.", company_slug.to_lowercase())));
    let ref_hit = !b.posting_ref.is_empty() && s.contains(&b.posting_ref.to_lowercase());
    let name_hit = tokens(&b.employer).iter().any(|w| w.len() >= 4 && s.contains(w.as_str()));
    slug_hit || ref_hit || name_hit
}

// ---------- the run, as stored ----------

#[derive(Serialize, Deserialize, Clone, Debug, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: String,
    pub job_id: String,
    pub employer: String,
    pub origin: String,
    pub tenant: String,
    pub posting_ref: String,
    pub entry_url: String,
    pub last_url: String,
    /// checking | filling | continuing | needs_input | needs_login | waiting_form | blocked | attention | stopped |
    /// review | submitted_on_page | confirmed
    pub status: String,
    pub attention: String,
    pub step_no: i64,
    pub step_key: String,
    pub step_title: String,
    pub pending: Option<String>,
    pub continues: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    pub from_key: String,
    pub from_title: String,
    pub from_url: String,
    pub attempt: String,
    pub at: String,
}

impl Run {
    pub fn binding(&self) -> Binding {
        Binding { employer: self.employer.clone(), origin: self.origin.clone(), tenant: self.tenant.clone(), posting_ref: self.posting_ref.clone() }
    }
    pub fn pending(&self) -> Option<Pending> {
        self.pending.as_deref().and_then(|p| serde_json::from_str(p).ok())
    }
}

const RUN_COLS: &str = "id, job_id, employer, origin, tenant, posting_ref, entry_url, last_url, status, attention, step_no, step_key, step_title, pending, continues, created_at, updated_at";

pub async fn open_run_for_job(db: &Db, job_id: &str) -> Result<Option<Run>> {
    Ok(sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!("SELECT {RUN_COLS} FROM apply_runs WHERE job_id = ? AND status != 'confirmed' ORDER BY updated_at DESC LIMIT 1"))).bind(job_id).fetch_optional(db).await?)
}

pub async fn get_run(db: &Db, id: &str) -> Result<Run> {
    sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!("SELECT {RUN_COLS} FROM apply_runs WHERE id = ?"))).bind(id).fetch_optional(db).await?.ok_or_else(|| msg("That application draft no longer exists."))
}

pub async fn create_run(db: &Db, job_id: &str, employer: &str, entry_url: &str) -> Result<Run> {
    let b = binding_for(employer, entry_url);
    let now = db::now();
    let run = Run {
        id: uuid::Uuid::new_v4().to_string(), job_id: job_id.into(), employer: employer.into(), origin: b.origin, tenant: b.tenant, posting_ref: b.posting_ref,
        entry_url: entry_url.into(), last_url: entry_url.into(), status: "checking".into(), attention: String::new(), step_no: 0, step_key: String::new(), step_title: String::new(),
        pending: None, continues: 0, created_at: now.clone(), updated_at: now,
    };
    sqlx::query("INSERT INTO apply_runs (id, job_id, employer, origin, tenant, posting_ref, entry_url, last_url, status, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&run.id).bind(&run.job_id).bind(&run.employer).bind(&run.origin).bind(&run.tenant).bind(&run.posting_ref).bind(&run.entry_url).bind(&run.last_url).bind(&run.status).bind(&run.created_at).bind(&run.updated_at)
        .execute(db).await?;
    event(db, &run.id, "created", entry_url).await;
    Ok(run)
}

async fn save(db: &Db, run: &mut Run) -> Result<()> {
    run.updated_at = db::now();
    sqlx::query("UPDATE apply_runs SET origin = ?, tenant = ?, posting_ref = ?, last_url = ?, status = ?, attention = ?, step_no = ?, step_key = ?, step_title = ?, pending = ?, continues = ?, updated_at = ?, finished_at = CASE WHEN ? = 'confirmed' THEN ? ELSE finished_at END WHERE id = ?")
        .bind(&run.origin).bind(&run.tenant).bind(&run.posting_ref).bind(&run.last_url).bind(&run.status).bind(&run.attention).bind(run.step_no).bind(&run.step_key).bind(&run.step_title).bind(&run.pending).bind(run.continues).bind(&run.updated_at)
        .bind(&run.status).bind(&run.updated_at).bind(&run.id)
        .execute(db).await?;
    Ok(())
}

pub async fn event(db: &Db, run_id: &str, kind: &str, detail: impl AsRef<str>) {
    let _ = sqlx::query("INSERT INTO apply_events (run_id, at, kind, detail) VALUES (?, ?, ?, ?)").bind(run_id).bind(db::now()).bind(kind).bind(detail.as_ref()).execute(db).await;
}

async fn record_step(db: &Db, run: &Run, o: &Obs, fields: &[FillField]) {
    let filled = fields.iter().filter(|f| f.status == "filled" || f.status == "uploaded").count() as i64;
    let kept = fields.iter().filter(|f| f.status == "kept").count() as i64;
    let _ = sqlx::query("INSERT INTO apply_steps (run_id, step_key, step_no, title, url, filled, kept, verified_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(run_id, step_key) DO UPDATE SET filled = excluded.filled, kept = excluded.kept, url = excluded.url, verified_at = excluded.verified_at")
        .bind(&run.id).bind(&o.step_key).bind(run.step_no).bind(o.title()).bind(&o.url).bind(filled).bind(kept).bind(db::now())
        .execute(db).await;
}

// ---------- the coordinator ----------

#[derive(Clone, Copy)]
pub struct Timing {
    /// How often the page is looked at.
    pub tick: Duration,
    /// How long a page may take to finish loading or saving.
    pub settle: Duration,
    /// How long a Continue may take to show its outcome.
    pub outcome: Duration,
    /// How long one page's fill may take.
    pub fill: Duration,
    /// How long to watch for the user to sign in or open the form before pausing.
    pub watch: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing { tick: Duration::from_millis(300), settle: Duration::from_secs(20), outcome: Duration::from_secs(25), fill: Duration::from_secs(180), watch: Duration::from_secs(15 * 60) }
    }
}

/// Stop: a generation counter shared by every timer, poll and page transition of a run. A run keeps working only
/// while the counter still holds the value it started with.
#[derive(Default)]
pub struct StopToken(AtomicU64);

impl StopToken {
    pub fn begin(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }
    pub fn stop(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
    pub fn current(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

pub type Notify = Arc<dyn Fn(&Run) + Send + Sync>;

pub struct Engine<P: Page> {
    pub db: Db,
    pub page: P,
    pub stop: Arc<StopToken>,
    pub generation: u64,
    pub notify: Notify,
    pub timing: Timing,
    pub company_slug: String,
    /// Answers what the rules leave empty, when the user turned on "Let AI answer".
    pub assist: Option<Arc<dyn Assist>>,
}

enum Outcome {
    Moved,
    Rejected(Vec<String>),
    Login,
    Stopped,
    Timeout,
}

impl<P: Page> Engine<P> {
    fn stopped(&self) -> bool {
        self.stop.current() != self.generation
    }

    async fn set(&self, run: &mut Run, status: &str, attention: impl Into<String>) -> Result<()> {
        run.status = status.into();
        run.attention = attention.into();
        save(&self.db, run).await?;
        (self.notify)(run);
        Ok(())
    }

    async fn halt(&self, mut run: Run) -> Result<Run> {
        self.page.stop_fill().await;
        // A stop arriving while another run already took over must not overwrite that run's state.
        let fresh = get_run(&self.db, &run.id).await?;
        if fresh.status == "confirmed" {
            return Ok(fresh);
        }
        run.pending = fresh.pending;
        event(&self.db, &run.id, "stopped", &run.step_title).await;
        self.set(&mut run, "stopped", "Stopped. Fields already filled stay filled. Press Resume to continue.").await?;
        Ok(run)
    }

    /// Waits until the page has finished loading and saving. None if the run was stopped.
    async fn settle(&self) -> Result<Option<Obs>> {
        let deadline = Instant::now() + self.timing.settle;
        let mut last: Option<Obs> = None;
        let mut last_err = None;
        loop {
            if self.stopped() {
                return Ok(None);
            }
            match self.page.observe().await {
                Ok(o) if o.settled() => return Ok(Some(o)),
                Ok(o) => last = Some(o),
                Err(e) => last_err = Some(e),
            }
            if Instant::now() >= deadline {
                return match (last, last_err) {
                    (Some(o), _) => Ok(Some(o)),
                    (None, Some(e)) => Err(e),
                    (None, None) => Err(msg("The page didn't finish loading.")),
                };
            }
            tokio::time::sleep(self.timing.tick).await;
        }
    }

    /// Watches the page until `done` holds, the run is stopped, or the watch time runs out.
    async fn watch(&self, done: impl Fn(&Obs) -> bool) -> Option<Obs> {
        let deadline = Instant::now() + self.timing.watch;
        while Instant::now() < deadline {
            if self.stopped() {
                return None;
            }
            if let Ok(o) = self.page.observe().await {
                if o.settled() && done(&o) {
                    return Some(o);
                }
            }
            tokio::time::sleep(self.timing.tick).await;
        }
        None
    }

    async fn outcome(&self, from_key: &str, attempt: &str) -> Outcome {
        let deadline = Instant::now() + self.timing.outcome;
        loop {
            if self.stopped() {
                return Outcome::Stopped;
            }
            if let Ok(o) = self.page.observe().await {
                // The button still carries the click's mark: the page hasn't reacted yet.
                let unchanged = o.marker.as_deref() == Some(attempt);
                if o.kind == "login" && o.settled() {
                    return Outcome::Login;
                }
                if o.settled() && o.step_key != from_key && !unchanged {
                    return Outcome::Moved;
                }
                if o.settled() && !unchanged && o.step_key == from_key && (!o.errors.is_empty() || !o.invalid.is_empty()) {
                    let mut e = o.errors.clone();
                    e.extend(o.invalid.iter().map(|l| format!("{l}: check this answer")));
                    return Outcome::Rejected(e);
                }
            }
            if Instant::now() >= deadline {
                return Outcome::Timeout;
            }
            tokio::time::sleep(self.timing.tick).await;
        }
    }

    /// Fills the page and waits for the fill to finish. None if stopped.
    async fn fill_page(&self) -> Result<Option<(String, Vec<FillField>)>> {
        let started = self.page.start_fill().await?;
        if started == "none" || started.starts_with("frame:") {
            return Ok(Some((started, vec![])));
        }
        let deadline = Instant::now() + self.timing.fill;
        loop {
            if self.stopped() {
                self.page.stop_fill().await;
                return Ok(None);
            }
            if let Ok(Some(s)) = self.page.fill_state().await {
                if s.state != "running" {
                    break;
                }
            }
            if Instant::now() >= deadline {
                self.page.stop_fill().await;
                return Err(msg("Filling this page took too long."));
            }
            tokio::time::sleep(self.timing.tick).await;
        }
        let fields = self.page.verify().await?.map(|s| s.fields).unwrap_or_default();
        Ok(Some(("started".into(), fields)))
    }

    async fn follow_frame(&self, run: &mut Run, src: &str) -> Result<bool> {
        if !frame_allowed(&run.binding(), &self.company_slug, src) {
            event(&self.db, &run.id, "frame-refused", src).await;
            self.set(run, "blocked", "The form on this page comes from a site Career Agent can't match to this job, so it wasn't opened.").await?;
            return Ok(false);
        }
        // The form's own site becomes the application's address from here on.
        let b = binding_for(&run.employer, src);
        run.origin = b.origin;
        run.tenant = b.tenant;
        if !b.posting_ref.is_empty() {
            run.posting_ref = b.posting_ref;
        }
        event(&self.db, &run.id, "frame", src).await;
        save(&self.db, run).await?;
        self.page.navigate(src).await?;
        Ok(true)
    }

    /// Carries the run forward until it needs the user, reaches Review, or is stopped.
    pub async fn drive(&self, mut run: Run) -> Result<Run> {
        self.set(&mut run, "checking", "").await?;
        let emp = run.employer.clone();
        let mut frames_followed = 0;
        loop {
            let Some(o) = self.settle().await? else { return self.halt(run).await };
            match check(&run.binding(), &o) {
                Verdict::Login => {
                    event(&self.db, &run.id, "login", &o.url).await;
                    self.set(&mut run, "needs_login", format!("Sign in to {} on the page. Career Agent continues when the application is back.", emp)).await?;
                    let b = run.binding();
                    let back = self.watch(|x| check(&b, x) != Verdict::Login).await;
                    if self.stopped() {
                        return self.halt(run).await;
                    }
                    if back.is_none() {
                        return Ok(run);
                    }
                    self.set(&mut run, "checking", "").await?;
                    continue;
                }
                Verdict::Wrong(_) if origin_of(&o.url) != run.binding().origin && same_application(&run.binding(), &self.company_slug, &o) => {
                    // Apply led to the employer's job system (or another of its own sites): the application lives here now.
                    let b = binding_for(&run.employer, &o.url);
                    event(&self.db, &run.id, "moved-site", format!("{} → {}", run.origin, b.origin)).await;
                    run.origin = b.origin;
                    run.tenant = b.tenant;
                    run.posting_ref = b.posting_ref;
                    save(&self.db, &mut run).await?;
                    continue;
                }
                Verdict::Wrong(why) => {
                    event(&self.db, &run.id, "blocked", format!("{why} {}", o.url)).await;
                    self.set(&mut run, "blocked", format!("{why} Nothing was filled. If this is the {emp} application, press “This is the right application”. If not, go back to it and press Resume.")).await?;
                    return Ok(run);
                }
                Verdict::Ok => {}
            }
            run.last_url = o.url.clone();

            // A Continue recorded before this look: did the portal move?
            if let Some(p) = run.pending() {
                // Still on the step the click left from: never click again on our own. Errors on a re-rendered page
                // mean the portal answered (rejected); anything else is for the user to judge.
                if o.step_key == p.from_key {
                    let rerendered = o.marker.as_deref() != Some(p.attempt.as_str());
                    if rerendered && (!o.errors.is_empty() || !o.invalid.is_empty()) {
                        run.pending = None;
                        event(&self.db, &run.id, "rejected", o.errors.join(" | ")).await;
                        self.set(&mut run, "needs_input", format!("{} didn't accept “{}”: {}", emp, o.title(), o.errors.join(" "))).await?;
                        return Ok(run);
                    }
                    event(&self.db, &run.id, "unconfirmed", &p.from_title).await;
                    self.set(&mut run, "attention", format!("Career Agent pressed Continue on “{}” just before it stopped, and the page still shows that step. If the page saved it, move on there yourself; otherwise choose Continue from here.", p.from_title)).await?;
                    return Ok(run);
                }
                // Only a recognisable step closes the transition. A loading placeholder or a blank page says nothing
                // about whether the portal saved, so the transition stays open until the real page shows.
                if o.step_key != p.from_key && matches!(o.kind.as_str(), "form" | "review" | "confirmation") {
                    event(&self.db, &run.id, "moved", format!("{} → {}", p.from_title, o.title())).await;
                    run.pending = None;
                    save(&self.db, &mut run).await?;
                }
            }

            match o.kind.as_str() {
                "confirmation" => {
                    event(&self.db, &run.id, "confirmation-seen", &o.url).await;
                    self.set(&mut run, "submitted_on_page", "The page says the application was submitted. If you pressed Submit, confirm it here so it's tracked.").await?;
                    return Ok(run);
                }
                "review" => {
                    run.step_key = o.step_key.clone();
                    run.step_title = o.title();
                    run.step_no = if o.progress.current > 0 { o.progress.current } else { run.step_no + 1 };
                    record_step(&self.db, &run, &o, &[]).await;
                    event(&self.db, &run.id, "review", &o.url).await;
                    let ai_n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM apply_events WHERE run_id = ? AND kind = 'ai-answer'").bind(&run.id).fetch_one(&self.db).await.unwrap_or(0);
                    let ai_note = if ai_n > 0 { format!(" {ai_n} {} written by AI: read {} first.", if ai_n == 1 { "answer was" } else { "answers were" }, if ai_n == 1 { "it" } else { "them" }) } else { String::new() };
                    self.set(&mut run, "review", format!("Check every page, then press {} on the page yourself.{ai_note}", o.submit_text.clone().unwrap_or_else(|| "Submit".into()))).await?;
                    return Ok(run);
                }
                "form" => {}
                _ => {
                    if let Some(src) = o.frames.first().filter(|_| o.fields == 0 && frames_followed < 2) {
                        frames_followed += 1;
                        if !self.follow_frame(&mut run, src).await? {
                            return Ok(run);
                        }
                        continue;
                    }
                    self.set(&mut run, "waiting_form", "Open the application on the page (press Apply). Career Agent continues when the form appears.").await?;
                    let key = o.step_key.clone();
                    let url = o.url.clone();
                    let next = self.watch(|x| x.step_key != key || x.url != url).await;
                    if self.stopped() {
                        return self.halt(run).await;
                    }
                    if next.is_none() {
                        return Ok(run);
                    }
                    continue;
                }
            }

            // ---- a form page: fill it ----
            if o.step_key != run.step_key {
                run.step_no = if o.progress.current > 0 { o.progress.current } else { run.step_no + 1 };
            }
            run.step_key = o.step_key.clone();
            run.step_title = o.title();
            self.set(&mut run, "filling", "").await?;
            let Some((started, fields)) = self.fill_page().await? else { return self.halt(run).await };
            if let Some(src) = started.strip_prefix("frame:") {
                if frames_followed < 2 {
                    frames_followed += 1;
                    if !self.follow_frame(&mut run, src).await? {
                        return Ok(run);
                    }
                    continue;
                }
            }

            // Look again: errors the portal showed, and whether the page is still the one we filled.
            let Some(o2) = self.settle().await? else { return self.halt(run).await };
            if o2.step_key != o.step_key || check(&run.binding(), &o2) != Verdict::Ok {
                continue;
            }
            // Ask the AI, once for the whole page, for what the rules left empty (never sensitive questions).
            let mut fields = fields;
            let mut o2 = o2;
            let mut ai_problem: Option<String> = None;
            if let Some(assist) = &self.assist {
                let ask = ai_fields(&fields);
                if !ask.is_empty() {
                    match assist.answer(ask).await {
                        Ok(answers) => {
                            let mut put = 0;
                            for a in answers.iter().filter(|a| !a.value.trim().is_empty()) {
                                if self.stopped() {
                                    return self.halt(run).await;
                                }
                                if self.page.set_field(&a.id, &a.value, "ai").await.unwrap_or(false) {
                                    put += 1;
                                    let label = fields.iter().find(|f| f.id == a.id).map(|f| f.label.clone()).unwrap_or_default();
                                    event(&self.db, &run.id, "ai-answer", format!("{label} · {}", a.value.chars().take(120).collect::<String>())).await;
                                }
                            }
                            if put > 0 {
                                fields = self.page.verify().await?.map(|s| s.fields).unwrap_or(fields);
                                let Some(o3) = self.settle().await? else { return self.halt(run).await };
                                if o3.step_key != o.step_key || check(&run.binding(), &o3) != Verdict::Ok {
                                    continue;
                                }
                                o2 = o3;
                            }
                        }
                        Err(e) => {
                            tracing::warn!("AI answers failed: {e}");
                            event(&self.db, &run.id, "ai-failed", e.to_string()).await;
                            ai_problem = Some(e.to_string());
                        }
                    }
                }
            }
            record_step(&self.db, &run, &o2, &fields).await;
            let needs: Vec<&FillField> = fields.iter().filter(|f| f.status == "needs").collect();
            // Errors already on screen before this fill are the portal's answer to the last Continue, which the user
            // has since worked on (they pressed Resume). The portal re-checks them on Continue. Errors that appear
            // after this fill are ours to report.
            let new_errors: Vec<String> = o2.errors.iter().filter(|e| !o.errors.contains(e)).cloned().collect();
            let new_invalid = o2.invalid.iter().any(|l| !o.invalid.contains(l));
            if !needs.is_empty() || !new_errors.is_empty() || new_invalid {
                let mut what: Vec<String> = needs.iter().map(|f| f.label.clone()).collect();
                what.extend(new_errors.iter().cloned());
                event(&self.db, &run.id, "needs-input", what.join(" | ")).await;
                let n = needs.len();
                let head = if n > 0 { format!("{n} {} on “{}” need{} you.", if n == 1 { "answer" } else { "answers" }, o2.title(), if n == 1 { "s" } else { "" }) } else { format!("{} flagged “{}”.", emp, o2.title()) };
                // Say why the AI didn't help, so a rejected key or an outage isn't mistaken for "nothing to do".
                let why = ai_problem.as_deref().map(|e| format!(" The AI couldn't answer: {}", e.trim_end_matches('.'))).map(|s| s + ".").unwrap_or_default();
                self.set(&mut run, "needs_input", format!("{head}{why} Answer on the page or in the panel, then press Resume.")).await?;
                return Ok(run);
            }
            // Whatever you typed yourself on this step is remembered for the next application.
            crate::learn::remember(&self.db, &fields, &emp).await;
            if o2.continue_text.is_none() {
                if let Some(s) = &o2.submit_text {
                    // A single-page form: this page is the final review.
                    event(&self.db, &run.id, "review", &o2.url).await;
                    self.set(&mut run, "review", format!("Everything is filled. Check it, then press {s} on the page yourself.")).await?;
                } else {
                    self.set(&mut run, "attention", format!("Career Agent couldn't find this page's Continue button. Move to the next step yourself, then press Resume.")).await?;
                }
                return Ok(run);
            }

            // ---- advance: record the intended transition, then click once ----
            if self.stopped() {
                return self.halt(run).await;
            }
            let attempt = uuid::Uuid::new_v4().to_string();
            let p = Pending { from_key: o2.step_key.clone(), from_title: o2.title(), from_url: o2.url.clone(), attempt: attempt.clone(), at: db::now() };
            run.pending = Some(serde_json::to_string(&p)?);
            run.continues += 1;
            self.set(&mut run, "continuing", "").await?;
            event(&self.db, &run.id, "continue", format!("{} · {}", o2.title(), o2.continue_text.clone().unwrap_or_default())).await;
            if self.stopped() {
                run.pending = None;
                run.continues -= 1;
                event(&self.db, &run.id, "continue-cancelled", &o2.title()).await;
                return self.halt(run).await;
            }
            let clicked = match self.page.click_continue(&attempt).await {
                Ok(c) => c,
                Err(e) => {
                    // The click may or may not have reached the page: keep the pending transition for reconciliation.
                    event(&self.db, &run.id, "continue-error", e.to_string()).await;
                    self.set(&mut run, "attention", "Career Agent couldn't confirm its Continue reached the page. Check the page, then press Resume.").await?;
                    return Ok(run);
                }
            };
            if !clicked {
                run.pending = None;
                run.continues -= 1;
                self.set(&mut run, "attention", "The page's Continue button disappeared. Move to the next step yourself, then press Resume.").await?;
                return Ok(run);
            }
            match self.outcome(&p.from_key, &attempt).await {
                Outcome::Moved | Outcome::Login => {
                    // The next loop observes the new page, closes the pending transition, and checks the binding.
                    continue;
                }
                Outcome::Rejected(errs) => {
                    run.pending = None;
                    event(&self.db, &run.id, "rejected", errs.join(" | ")).await;
                    self.set(&mut run, "needs_input", format!("{} didn't accept “{}”: {} Fix it on the page, then press Resume.", emp, p.from_title, errs.join(" "))).await?;
                    return Ok(run);
                }
                Outcome::Stopped => return self.halt(run).await,
                Outcome::Timeout => {
                    event(&self.db, &run.id, "no-outcome", &p.from_title).await;
                    self.set(&mut run, "attention", format!("After Continue on “{}”, the page didn't show a next step, an error, or a sign-in. Check the page, then press Resume.", p.from_title)).await?;
                    return Ok(run);
                }
            }
        }
    }
}

// ---------- the app's browser as a Page ----------

pub struct WebviewPage {
    pub app: tauri::AppHandle,
    pub fill_script: String,
}

impl WebviewPage {
    async fn eval(&self, js: String, secs: u64) -> Result<serde_json::Value> {
        use tauri::Manager;
        let w = self.app.get_webview(crate::browser::LABEL).ok_or_else(|| msg("The browser closed."))?;
        crate::browser::eval_value(&w, js, secs).await
    }
    fn parse<T: serde::de::DeserializeOwned + Default>(v: serde_json::Value) -> Option<T> {
        match v {
            serde_json::Value::String(s) => serde_json::from_str(&s).ok(),
            serde_json::Value::Null => None,
            v => serde_json::from_value(v).ok(),
        }
    }
}

impl Page for WebviewPage {
    async fn observe(&self) -> Result<Obs> {
        let v = self.eval(observe_script(), 4).await?;
        Self::parse::<Obs>(v).ok_or_else(|| msg("The page is loading."))
    }
    async fn start_fill(&self) -> Result<String> {
        Ok(self.eval(self.fill_script.clone(), 20).await?.as_str().unwrap_or("none").to_string())
    }
    async fn fill_state(&self) -> Result<Option<FillState>> {
        Ok(Self::parse(self.eval(crate::browser::POLL_JS.into(), 4).await?))
    }
    async fn verify(&self) -> Result<Option<FillState>> {
        Ok(Self::parse(self.eval(crate::browser::VERIFY_JS.into(), 6).await?))
    }
    async fn stop_fill(&self) {
        let _ = self.eval("(function(){if(window.__ca)window.__ca.stop=true;return true})()".into(), 3).await;
    }
    async fn click_continue(&self, attempt: &str) -> Result<bool> {
        let v = self.eval(continue_script(attempt), 6).await?;
        Ok(Self::parse::<serde_json::Value>(v).and_then(|x| x["clicked"].as_bool()).unwrap_or(false))
    }
    async fn set_field(&self, id: &str, value: &str, by: &str) -> Result<bool> {
        // __caSet is async; it starts here and its result shows in the fill state, which verify() reads.
        let js = format!("(function(){{if(!window.__caSet)return false;window.__caSet({},{},{});return true}})()", serde_json::to_string(id)?, serde_json::to_string(value)?, serde_json::to_string(by)?);
        let started = self.eval(js, 5).await?.as_bool().unwrap_or(false);
        if started {
            tokio::time::sleep(Duration::from_millis(1400)).await;
        }
        Ok(started)
    }
    async fn navigate(&self, url: &str) -> Result<()> {
        use tauri::Manager;
        let w = self.app.get_webview(crate::browser::LABEL).ok_or_else(|| msg("The browser closed."))?;
        w.navigate(url.parse().map_err(|_| msg("Not a web address"))?)?;
        Ok(())
    }
}

// ---------- commands ----------

#[derive(Default)]
pub struct ApplyState {
    pub stop: Arc<StopToken>,
    pub active: Mutex<Option<String>>,
}

fn notifier(app: &tauri::AppHandle) -> Notify {
    use tauri::Emitter;
    let app = app.clone();
    Arc::new(move |r: &Run| {
        let _ = app.emit("apply-run", r);
    })
}

/// Starts (or resumes) the application for the job open in the browser. `clear_pending` is the user's explicit
/// "Continue from here" after Career Agent couldn't confirm an earlier Continue.
#[tauri::command]
pub async fn apply_start(app: tauri::AppHandle, st: tauri::State<'_, crate::commands::AppState>, bs: tauri::State<'_, crate::browser::BrowserState>, aps: tauri::State<'_, ApplyState>, clear_pending: Option<bool>) -> Result<Run> {
    let job_id = bs.job.lock().map_err(|_| msg("lock"))?.clone().ok_or_else(|| msg("Open a job's posting first."))?;
    let job = crate::commands::job_get(st.clone(), job_id.clone()).await?;
    let entry = crate::browser::apply_url(&st, &job_id, &job.url).await;
    let mut run = match open_run_for_job(&st.db, &job_id).await? {
        Some(r) => r,
        None => create_run(&st.db, &job_id, &job.company, &entry).await?,
    };
    if clear_pending.unwrap_or(false) && run.pending.is_some() {
        event(&st.db, &run.id, "pending-cleared-by-user", run.pending.clone().unwrap_or_default()).await;
        run.pending = None;
        save(&st.db, &mut run).await?;
    }
    let (fill_script, resume_name) = crate::browser::fill_script(&app, &st, Some(&job_id)).await?;
    *bs.resume_name.lock().map_err(|_| msg("lock"))? = resume_name;
    let company_slug: String = sqlx::query_scalar("SELECT c.slug FROM jobs j JOIN companies c ON c.id = j.company_id WHERE j.id = ?").bind(&job_id).fetch_optional(&st.db).await?.unwrap_or_default();
    // AI answers need your key from the system keychain, which may be waiting on a permission prompt (macOS asks
    // again after an update). Never hold the form for it: without an answer in a few seconds, fill without AI.
    let assist = match tokio::time::timeout(std::time::Duration::from_secs(8), crate::assist::for_run(&st.db, &st.http, &job_id)).await {
        Ok(a) => a,
        Err(_) => {
            tracing::warn!("keychain didn't answer in time; filling without AI answers");
            db::log(&st.db, "apply", "Your AI key wasn't available yet (the system may be asking for permission), so this form is filled without AI answers.").await;
            None
        }
    };
    let generation = aps.stop.begin();
    *aps.active.lock().map_err(|_| msg("lock"))? = Some(run.id.clone());
    let engine = Engine { db: st.db.clone(), page: WebviewPage { app: app.clone(), fill_script }, stop: aps.stop.clone(), generation, notify: notifier(&app), timing: Timing::default(), company_slug, assist };
    db::log(&st.db, "apply", format!("Working on the {} application ({}).", job.company, job.title)).await;
    let snapshot = run.clone();
    tauri::async_runtime::spawn(async move {
        let id = run.id.clone();
        if let Err(e) = engine.drive(run).await {
            tracing::warn!("apply run {id} paused: {e}");
            if let Ok(mut r) = get_run(&engine.db, &id).await {
                if engine.stop.current() == engine.generation {
                    let _ = engine.set(&mut r, "attention", format!("{e} Press Resume to try again.")).await;
                }
            }
        }
    });
    Ok(snapshot)
}

/// "Answer with AI": answers this page's open fields once, on the user's press. Returns how many were filled.
#[tauri::command]
pub async fn apply_ai_answer(app: tauri::AppHandle, st: tauri::State<'_, crate::commands::AppState>, bs: tauri::State<'_, crate::browser::BrowserState>) -> Result<usize> {
    let job_id = bs.job.lock().map_err(|_| msg("lock"))?.clone().ok_or_else(|| msg("Open a job's posting first."))?;
    let page = WebviewPage { app: app.clone(), fill_script: String::new() };
    let state = page.fill_state().await?.ok_or_else(|| msg("Fill the page first."))?;
    let ask = ai_fields(&state.fields);
    if ask.is_empty() {
        return Err(msg("Nothing here the AI may answer. Questions about identity, work authorization, pay and consent are always yours."));
    }
    let assist = crate::assist::for_job(&st.db, &st.http, &job_id).await?;
    let answers = assist.answer(ask).await?;
    let run = open_run_for_job(&st.db, &job_id).await?;
    let mut n = 0;
    for a in answers.iter().filter(|a| !a.value.trim().is_empty()) {
        if page.set_field(&a.id, &a.value, "ai").await.unwrap_or(false) {
            n += 1;
            if let Some(r) = &run {
                let label = state.fields.iter().find(|f| f.id == a.id).map(|f| f.label.clone()).unwrap_or_default();
                event(&st.db, &r.id, "ai-answer", format!("{label} · {}", a.value.chars().take(120).collect::<String>())).await;
            }
        }
    }
    db::log(&st.db, "apply", format!("AI answered {n} questions on the {job_id} application page.")).await;
    Ok(n)
}

/// At startup nothing is running yet: a draft left "filling" (the app quit or was rebuilt mid-page) is paused, with its
/// pending Continue kept so Resume reconciles it against the portal.
pub async fn pause_orphans(db: &Db) {
    let _ = sqlx::query("UPDATE apply_runs SET status = 'stopped', attention = 'Career Agent closed while working on this application. Press Resume to carry on from the page.', updated_at = ? WHERE status IN ('checking', 'filling', 'continuing', 'needs_login', 'waiting_form')")
        .bind(db::now()).execute(db).await;
}

/// Looks at the page the browser shows for this job's draft: if it's the employer's "application submitted" page,
/// the draft says so (and offers "I submitted it"). Runs when a page loads while Career Agent isn't working on it.
#[tauri::command]
pub async fn apply_check_page(app: tauri::AppHandle, st: tauri::State<'_, crate::commands::AppState>, bs: tauri::State<'_, crate::browser::BrowserState>, aps: tauri::State<'_, ApplyState>) -> Result<Option<Run>> {
    let Some(job_id) = bs.job.lock().map_err(|_| msg("lock"))?.clone() else { return Ok(None) };
    let Some(mut run) = open_run_for_job(&st.db, &job_id).await? else { return Ok(None) };
    let busy = aps.active.lock().map_err(|_| msg("lock"))?.as_deref() == Some(run.id.as_str()) && matches!(run.status.as_str(), "checking" | "filling" | "continuing" | "needs_login" | "waiting_form");
    if busy {
        return Ok(Some(run));
    }
    let page = WebviewPage { app: app.clone(), fill_script: String::new() };
    let Ok(o) = page.observe().await else { return Ok(Some(run)) };
    if o.kind == "confirmation" && origin_of(&o.url) == run.origin && run.status != "submitted_on_page" {
        event(&st.db, &run.id, "confirmation-seen", &o.url).await;
        run.status = "submitted_on_page".into();
        run.attention = "The page says the application was submitted. If you pressed Submit, confirm it here so it's tracked.".into();
        save(&st.db, &mut run).await?;
        (notifier(&app))(&run);
    }
    Ok(Some(run))
}

/// Stops the run at once: no more filling or clicking, even if a slow page loads afterwards.
#[tauri::command]
pub async fn apply_stop(app: tauri::AppHandle, st: tauri::State<'_, crate::commands::AppState>, aps: tauri::State<'_, ApplyState>) -> Result<()> {
    aps.stop.stop();
    let _ = crate::browser::autofill_stop(app.clone()).await;
    let id = aps.active.lock().map_err(|_| msg("lock"))?.clone();
    if let Some(id) = id {
        let mut r = get_run(&st.db, &id).await?;
        if matches!(r.status.as_str(), "checking" | "filling" | "continuing" | "needs_login" | "waiting_form") {
            r.status = "stopped".into();
            r.attention = "Stopped. Fields already filled stay filled. Press Resume to continue.".into();
            save(&st.db, &mut r).await?;
            (notifier(&app))(&r);
        }
    }
    Ok(())
}

/// The user says the page open now is this job's application (after a move Career Agent couldn't match on its own).
/// The application is tied to this page's address from here on; press Resume afterwards.
#[tauri::command]
pub async fn apply_rebind(app: tauri::AppHandle, st: tauri::State<'_, crate::commands::AppState>, bs: tauri::State<'_, crate::browser::BrowserState>) -> Result<Run> {
    use tauri::Manager;
    let job_id = bs.job.lock().map_err(|_| msg("lock"))?.clone().ok_or_else(|| msg("Open a job's posting first."))?;
    let w = app.get_webview(crate::browser::LABEL).ok_or_else(|| msg("The browser isn't open."))?;
    let url = w.url().map_err(|e| msg(e.to_string()))?.to_string();
    if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1") && !url.starts_with("http://localhost") {
        return Err(msg("This page isn't an application form."));
    }
    let mut run = open_run_for_job(&st.db, &job_id).await?.ok_or_else(|| msg("There's no application in progress for this job."))?;
    let b = binding_for(&run.employer, &url);
    event(&st.db, &run.id, "user-confirmed-page", format!("{} → {}", run.origin, url)).await;
    run.origin = b.origin;
    run.tenant = b.tenant;
    run.posting_ref = b.posting_ref;
    run.status = "stopped".into();
    run.attention = "Press Resume to continue on this page.".into();
    save(&st.db, &mut run).await?;
    Ok(run)
}

/// The open draft for a job, if any.
#[tauri::command]
pub async fn apply_run_for_job(st: tauri::State<'_, crate::commands::AppState>, job_id: String) -> Result<Option<Run>> {
    // The open draft, else the last finished one (so the panel can show "You submitted it" and offer Undo).
    Ok(sqlx::query_as::<_, Run>(sqlx::AssertSqlSafe(format!("SELECT {RUN_COLS} FROM apply_runs WHERE job_id = ? ORDER BY status = 'confirmed', updated_at DESC LIMIT 1"))).bind(&job_id).fetch_optional(&st.db).await?)
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct DraftRow {
    pub id: String,
    pub job_id: String,
    pub company: String,
    pub title: String,
    pub status: String,
    pub step_title: String,
    pub step_no: i64,
    pub last_url: String,
    pub updated_at: String,
}

/// Every unfinished application draft, newest first.
#[tauri::command]
pub async fn apply_drafts(st: tauri::State<'_, crate::commands::AppState>) -> Result<Vec<DraftRow>> {
    Ok(sqlx::query_as::<_, DraftRow>("SELECT r.id, r.job_id, r.employer AS company, COALESCE(j.title, '') AS title, r.status, r.step_title, r.step_no, r.last_url, r.updated_at FROM apply_runs r LEFT JOIN jobs j ON j.id = r.job_id WHERE r.status != 'confirmed' ORDER BY r.updated_at DESC").fetch_all(&st.db).await?)
}

/// The user says they pressed the employer's Submit button. This is the only path that records Applied.
#[tauri::command]
pub async fn apply_confirm_submitted(app: tauri::AppHandle, st: tauri::State<'_, crate::commands::AppState>, aps: tauri::State<'_, ApplyState>, job_id: String) -> Result<()> {
    aps.stop.stop();
    if let Some(mut r) = open_run_for_job(&st.db, &job_id).await? {
        r.status = "confirmed".into();
        r.attention = String::new();
        r.pending = None;
        save(&st.db, &mut r).await?;
        event(&st.db, &r.id, "user-confirmed-submission", "").await;
        (notifier(&app))(&r);
    }
    let run_id = sqlx::query_scalar::<_, String>("SELECT id FROM apply_runs WHERE job_id = ? ORDER BY updated_at DESC LIMIT 1").bind(&job_id).fetch_optional(&st.db).await?;
    crate::commands::mark_applied(&st.db, &job_id, run_id.as_deref()).await?;
    db::log(&st.db, "apply", format!("You confirmed you submitted the application for {job_id}.")).await;
    {
        use tauri::Emitter;
        let _ = app.emit("applications-changed", &job_id);
    }
    Ok(())
}

/// Forgets a draft (the employer's own draft is untouched).
#[tauri::command]
pub async fn apply_discard(st: tauri::State<'_, crate::commands::AppState>, aps: tauri::State<'_, ApplyState>, run_id: String) -> Result<()> {
    if aps.active.lock().map_err(|_| msg("lock"))?.as_deref() == Some(run_id.as_str()) {
        aps.stop.stop();
    }
    sqlx::query("DELETE FROM apply_runs WHERE id = ?").bind(&run_id).execute(&st.db).await?;
    sqlx::query("DELETE FROM apply_steps WHERE run_id = ?").bind(&run_id).execute(&st.db).await?;
    sqlx::query("DELETE FROM apply_events WHERE run_id = ?").bind(&run_id).execute(&st.db).await?;
    Ok(())
}

#[cfg(test)]
mod tests;

/// Whether this build has developer tools (debug builds only).
#[tauri::command]
pub fn dev_tools() -> bool {
    cfg!(debug_assertions)
}

/// Debug builds only: adds the synthetic test portal's jobs (tools/fixture-portal, http://127.0.0.1:47811) to Saved,
/// so the multi-page workflow can be exercised through the normal Jobs → Auto-apply entry point.
#[tauri::command]
pub async fn dev_seed_portal(st: tauri::State<'_, crate::commands::AppState>) -> Result<i64> {
    if !cfg!(debug_assertions) {
        return Err(msg("Only in developer builds."));
    }
    let jobs = [
        ("acme", "Acme Robotics", "ACME-101", "Software Engineer, Robotics Platform"),
        ("acme", "Acme Robotics", "ACME-102", "Backend Engineer, Fleet Services"),
        ("globex", "Globex Labs", "GLX-201", "Software Engineer II"),
        ("globex", "Globex Labs", "GLX-202", "Data Engineer"),
        ("initech", "Initech", "INI-301", "Junior Software Developer"),
    ];
    let now = db::now();
    let mut n = 0;
    for (tenant, name, r, title) in jobs {
        sqlx::query("INSERT INTO companies (name, ats, slug, enabled, status) VALUES (?, 'fixture', ?, 0, 'test') ON CONFLICT(ats, slug) DO NOTHING").bind(name).bind(tenant).execute(&st.db).await?;
        let cid: i64 = sqlx::query_scalar("SELECT id FROM companies WHERE ats = 'fixture' AND slug = ?").bind(tenant).fetch_one(&st.db).await?;
        let id = format!("fixture:{tenant}:{r}");
        let url = format!("http://127.0.0.1:47811/{tenant}/job/{r}");
        let desc = format!("Test posting on Career Agent's local test portal ({name}). Job ID: {r}.");
        let done = sqlx::query("INSERT INTO jobs (id, company_id, company, title, location, url, source, description, first_seen, last_seen, content_hash, local_score, final_score, state) VALUES (?, ?, ?, ?, 'Long Beach, CA', ?, 'fixture', ?, ?, ?, ?, 0.9, 0.9, 'saved') ON CONFLICT(id) DO UPDATE SET state = 'saved', closed = 0")
            .bind(&id).bind(cid).bind(name).bind(title).bind(&url).bind(&desc).bind(&now).bind(&now).bind(&id)
            .execute(&st.db).await?;
        n += done.rows_affected() as i64;
    }
    db::log(&st.db, "apply", "Added the local test portal's jobs to Saved.").await;
    Ok(n)
}
