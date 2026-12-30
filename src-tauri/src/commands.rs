//! Tauri commands: the only surface the UI can call. Secrets never cross this boundary.
use crate::ai::{self, Ai};
use crate::db::{self, Db};
use crate::error::{Result, msg};
use crate::model::*;
use crate::{resume, scan, secrets, sources, tailor};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Mutex;

pub struct AppState {
    pub db: Db,
    pub http: reqwest::Client,
    pub scanning: Arc<AtomicBool>,
    pub last_progress: Arc<Mutex<Option<ScanProgress>>>,
    /// Bumped by every import and every cancel. An import only saves if it is still the latest.
    pub import_gen: Arc<AtomicU64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    settings: Settings,
    has_key: bool,
    has_profile: bool,
    platform: String,
    version: String,
}

#[tauri::command]
pub async fn app_bootstrap(st: State<'_, AppState>) -> Result<Bootstrap> {
    // Startup must never wait on the Keychain: macOS can hold the read behind a permission prompt.
    // A saved flag answers instantly; only an old install without the flag checks, and only for 1.5 s.
    let has_key = match db::get::<bool>(&st.db, "has_key").await? {
        Some(v) => v,
        None => {
            let check = tokio::task::spawn_blocking(|| ai::key().is_ok());
            let v = tokio::time::timeout(std::time::Duration::from_millis(1500), check).await.map(|r| r.unwrap_or(false)).unwrap_or(true);
            db::set(&st.db, "has_key", &v).await?;
            v
        }
    };
    Ok(Bootstrap {
        settings: scan::settings(&st.db).await?,
        has_key,
        has_profile: scan::load_profile(&st.db).await?.is_some(),
        platform: std::env::consts::OS.into(),
        version: env!("CARGO_PKG_VERSION").into(),
    })
}

#[tauri::command]
pub async fn save_settings(app: AppHandle, st: State<'_, AppState>, settings: Settings) -> Result<Settings> {
    let old = scan::settings(&st.db).await?;
    db::set(&st.db, "settings", &settings).await?;
    // The floating button is its own window: tell it when the look changes (theme, accent, density).
    if serde_json::to_string(&old.ui)? != serde_json::to_string(&settings.ui)? {
        let _ = app.emit_to("bubble", "ui-changed", &settings.ui);
    }
    if serde_json::to_string(&old.prefs)? != serde_json::to_string(&settings.prefs)? {
        scan::rescore(&st.db).await?;
    }
    Ok(settings)
}

#[tauri::command]
pub async fn set_ai_key(st: State<'_, AppState>, key: String) -> Result<()> {
    let k = key.trim().to_string();
    if k.is_empty() {
        return Err(msg("Paste your API key first."));
    }
    tokio::task::spawn_blocking(move || secrets::set(secrets::AI_KEY, &k)).await.map_err(|_| msg("Saving the key failed."))??;
    db::set(&st.db, "has_key", &true).await
}

#[tauri::command]
pub async fn clear_ai_key(st: State<'_, AppState>) -> Result<()> {
    secrets::delete(secrets::AI_KEY)?;
    db::set(&st.db, "has_key", &false).await?;
    db::log(&st.db, "ai", "AI key removed from the keychain.").await;
    Ok(())
}

/// Tests a key without saving it, or the saved key when none is given.
#[tauri::command]
pub async fn test_ai(st: State<'_, AppState>, base_url: String, key: Option<String>) -> Result<Vec<String>> {
    let key = match key.filter(|k| !k.trim().is_empty()) {
        Some(k) => k.trim().to_string(),
        None => ai::key_async().await?,
    };
    let cfg = AiSettings { base_url, ..Default::default() };
    ai::list_models(&st.http, &cfg, &key).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelList {
    models: Vec<String>,
    recommended: Option<String>,
}

/// Lists only chat models, with the one Career Agent recommends.
#[tauri::command]
pub async fn list_chat_models(st: State<'_, AppState>, base_url: String, key: Option<String>) -> Result<ModelList> {
    let all = test_ai(st, base_url, key).await?;
    let models: Vec<String> = all.into_iter().filter(|m| ai::is_chat_model(m)).collect();
    let recommended = ai::recommend_model(&models);
    Ok(ModelList { models, recommended })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    /// None for an address that isn't one of the known providers (a custom or local server).
    provider: Option<crate::providers::Provider>,
    base_url: String,
    models: Vec<String>,
    recommended: Option<String>,
}

/// The providers Career Agent knows, for the manual picker.
#[tauri::command]
pub fn ai_providers() -> Vec<crate::providers::Provider> {
    crate::providers::PROVIDERS.to_vec()
}

/// Finds which provider a key belongs to and confirms it by listing the key's models there. With `base_url` (the user
/// picked a provider or typed an address), only that address is asked. Without a key, the saved one is used.
#[tauri::command]
pub async fn ai_detect(st: State<'_, AppState>, key: Option<String>, base_url: Option<String>) -> Result<Detected> {
    let key = match key.filter(|k| !k.trim().is_empty()) {
        Some(k) => k.trim().to_string(),
        None => ai::key_async().await?,
    };
    let tries: Vec<(Option<crate::providers::Provider>, String)> = match base_url.filter(|u| !u.trim().is_empty()) {
        Some(u) => {
            let u = u.trim().trim_end_matches('/').to_string();
            vec![(crate::providers::by_base_url(&u).copied(), u)]
        }
        None => {
            let c = crate::providers::candidates(&key);
            if c.is_empty() {
                return Err(msg("Couldn't tell which provider this key is for. Choose your provider below."));
            }
            c.into_iter().map(|p| (Some(*p), p.base_url.to_string())).collect()
        }
    };
    let mut last = None;
    for (provider, base) in tries {
        let cfg = AiSettings { base_url: base.clone(), ..Default::default() };
        match ai::list_models(&st.http, &cfg, &key).await {
            Ok(all) => {
                let models: Vec<String> = all.into_iter().filter(|m| ai::is_chat_model(m)).collect();
                let recommended = ai::recommend_model(&models);
                return Ok(Detected { provider, base_url: base, models, recommended });
            }
            Err(e) => {
                let who = provider.map(|p| p.name.to_string()).unwrap_or_else(|| base.clone());
                last = Some(msg(format!("{who}: {e}")));
            }
        }
    }
    Err(last.unwrap_or_else(|| msg("No provider accepted this key.")))
}

#[derive(Deserialize)]
struct Ok_ {
    ok: bool,
}

/// One tiny request that proves the model can return structured JSON. Runs before setup continues.
#[tauri::command]
pub async fn check_model(st: State<'_, AppState>, base_url: String, model: String, key: Option<String>) -> Result<()> {
    let token_param = scan::settings(&st.db).await.map(|s| s.ai.token_param).unwrap_or_else(|_| "auto".into());
    let cfg = AiSettings { base_url, model: model.clone(), monthly_token_limit: 0, token_param, ..Default::default() };
    // A new key is checked before it's saved, so a failed check never replaces a working key.
    let key = match key.filter(|k| !k.trim().is_empty()) { Some(k) => k.trim().to_string(), None => ai::key_async().await? };
    let ai = Ai { db: &st.db, http: &st.http, cfg, key };
    let r: Ok_ = ai.chat_json("model_check", "You are a JSON API.", "Return {\"ok\": true}", 1500).await?;
    if r.ok { Ok(()) } else { Err(msg(format!("The model \"{model}\" did not answer correctly. Choose another model."))) }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    tokens_this_month: i64,
    limit: u64,
}

#[tauri::command]
pub async fn ai_usage(st: State<'_, AppState>) -> Result<Usage> {
    Ok(Usage { tokens_this_month: ai::tokens_this_month(&st.db).await?, limit: scan::settings(&st.db).await?.ai.monthly_token_limit })
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ResumeStep {
    step: String,
    done: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    profile: Profile,
    ats: AtsReport,
    pages: Option<usize>,
    words: usize,
    file_name: String,
    /// Set when the AI could not finish and a basic, rules-only profile was saved instead.
    ai_error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct AiProgress {
    chars: usize,
}

#[tauri::command]
pub async fn cancel_import(st: State<'_, AppState>) -> Result<()> {
    st.import_gen.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn import_resume(app: AppHandle, st: State<'_, AppState>, path: String) -> Result<ImportResult> {
    let emit = |step: String, done: bool| {
        let _ = app.emit("resume-progress", ResumeStep { step, done });
    };
    let path = PathBuf::from(path);
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("resume").to_string();
    emit("Reading the file".into(), false);
    let ex = resume::extract_text(&path).await?;
    let words = ex.text.split_whitespace().count();
    emit(match ex.pages { Some(n) => format!("Read {n} page{} of text", if n == 1 { "" } else { "s" }), None => format!("Read {words} words") }, true);
    emit("Understanding your experience".into(), false);
    let my_gen = st.import_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let cfg = scan::settings(&st.db).await?.ai;
    let last_emit = std::sync::Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
    let on_progress = |chars: usize| {
        if let Ok(mut t) = last_emit.lock() {
            if t.elapsed() >= std::time::Duration::from_millis(400) {
                *t = std::time::Instant::now();
                let _ = app.emit("resume-ai-progress", AiProgress { chars });
            }
        }
    };
    let parsed = match ai::key_async().await {
        Ok(key) => {
            let ai = Ai { db: &st.db, http: &st.http, cfg, key };
            resume::parse_profile(&ai, &ex.text, &on_progress).await
        }
        Err(e) => Err(e),
    };
    if st.import_gen.load(Ordering::SeqCst) != my_gen {
        return Err(msg("Import cancelled."));
    }
    let (profile, ai_error) = match parsed {
        Ok(p) => {
            emit(format!("Found {} roles", p.experience.len()), true);
            emit(format!("Found {} skills", p.skills.len()), true);
            (p, None)
        }
        Err(e) => {
            tracing::warn!("resume parse failed, using basic profile: {e}");
            db::log(&st.db, "resume", format!("AI could not read the resume ({e}). Saved the basics instead.")).await;
            let p = resume::basic_profile(&ex.text);
            emit(format!("Filled in the basics without AI: {} skills found", p.skills.len()), true);
            (p, Some(e.to_string()))
        }
    };
    // A resume has no street address or postal code: keep the ones already on your profile.
    let mut profile = profile;
    if let Ok(Some(old)) = sqlx::query_scalar::<_, String>("SELECT data FROM profile WHERE id = 1").fetch_optional(&st.db).await {
        if let Ok(old) = serde_json::from_str::<Profile>(&old) {
            if profile.address.is_empty() { profile.address = old.address; }
            if profile.postal.is_empty() { profile.postal = old.postal; }
        }
    }
    emit("Checking how ATS software reads it".into(), false);
    let ats = resume::ats_check(&ex.text, Some(&profile));
    emit(format!("ATS score {}", ats.score), true);

    let now = db::now();
    sqlx::query("INSERT INTO profile (id, data, raw_text, source_file, updated_at) VALUES (1, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data, raw_text = excluded.raw_text, source_file = excluded.source_file, updated_at = excluded.updated_at")
        .bind(serde_json::to_string(&profile)?).bind(&ex.text).bind(&file_name).bind(&now).execute(&st.db).await?;
    // Keep the original file untouched, so it can be sent exactly as the user made it.
    let kept = keep_original(&app, &path, &file_name).await;
    if let Err(e) = &kept {
        tracing::warn!("could not keep a copy of the original resume: {e}");
    }
    let template = if kept.is_ok() { "original" } else { "jake" };
    sqlx::query("UPDATE resumes SET status = 'replaced' WHERE kind = 'master'").execute(&st.db).await?;
    sqlx::query("INSERT INTO resumes (id, name, kind, template, content, ats_score, status, created_at, updated_at) VALUES (?, ?, 'master', ?, ?, ?, 'approved', ?, ?)")
        .bind(uuid::Uuid::new_v4().to_string()).bind("My resume").bind(template).bind(serde_json::to_string(&profile)?).bind(ats.score as i64).bind(&now).bind(&now)
        .execute(&st.db).await?;

    // Suggest target roles from the current title if the user has none yet.
    let mut settings = scan::settings(&st.db).await?;
    if settings.prefs.roles.is_empty() && !profile.headline.is_empty() {
        settings.prefs.roles = vec![profile.headline.clone()];
        db::set(&st.db, "settings", &settings).await?;
    }
    db::log(&st.db, "resume", format!("Imported {file_name}.")).await;
    Ok(ImportResult { profile, ats, pages: ex.pages, words, file_name, ai_error })
}

#[tauri::command]
pub async fn get_profile(st: State<'_, AppState>) -> Result<Option<Profile>> {
    scan::load_profile(&st.db).await
}

#[tauri::command]
pub async fn save_profile(st: State<'_, AppState>, profile: Profile) -> Result<()> {
    let data = serde_json::to_string(&profile)?;
    let n = sqlx::query("UPDATE profile SET data = ?, updated_at = ? WHERE id = 1").bind(&data).bind(db::now()).execute(&st.db).await?.rows_affected();
    if n == 0 {
        sqlx::query("INSERT INTO profile (id, data, updated_at) VALUES (1, ?, ?)").bind(&data).bind(db::now()).execute(&st.db).await?;
    }
    sqlx::query("UPDATE resumes SET content = ?, updated_at = ? WHERE kind = 'master' AND status = 'approved'").bind(&data).bind(db::now()).execute(&st.db).await?;
    scan::rescore(&st.db).await?;
    Ok(())
}

#[tauri::command]
pub async fn ats_master(st: State<'_, AppState>) -> Result<AtsReport> {
    let raw: Option<String> = sqlx::query_scalar("SELECT raw_text FROM profile WHERE id = 1").fetch_optional(&st.db).await?;
    let profile = scan::load_profile(&st.db).await?;
    Ok(resume::ats_check(&raw.unwrap_or_default(), profile.as_ref()))
}

#[derive(Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub key: String,
    pub question: String,
    pub value: String,
}

#[tauri::command]
pub async fn list_answers(st: State<'_, AppState>) -> Result<Vec<Answer>> {
    Ok(sqlx::query_as("SELECT key, question, value FROM answers ORDER BY rowid").fetch_all(&st.db).await?)
}

#[tauri::command]
pub async fn save_answers(st: State<'_, AppState>, answers: Vec<Answer>) -> Result<()> {
    for a in answers {
        sqlx::query("INSERT INTO answers (key, question, value) VALUES (?, ?, ?) ON CONFLICT(key) DO UPDATE SET question = excluded.question, value = excluded.value")
            .bind(a.key).bind(a.question).bind(a.value).execute(&st.db).await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn companies_list(st: State<'_, AppState>) -> Result<Vec<Company>> {
    Ok(sqlx::query_as("SELECT id, name, ats, slug, enabled, status, last_checked FROM companies ORDER BY name COLLATE NOCASE").fetch_all(&st.db).await?)
}

#[tauri::command]
pub async fn company_add(st: State<'_, AppState>, url: String, name: Option<String>) -> Result<Company> {
    let (ats, slug) = sources::detect(&url)?;
    let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
        let mut c = slug.replace(['-', '_'], " ");
        if let Some(f) = c.get_mut(0..1) {
            f.make_ascii_uppercase();
        }
        c
    });
    sqlx::query("INSERT INTO companies (name, ats, slug) VALUES (?, ?, ?) ON CONFLICT(ats, slug) DO UPDATE SET enabled = 1, status = 'unchecked'")
        .bind(&name).bind(&ats).bind(&slug).execute(&st.db).await?;
    Ok(sqlx::query_as("SELECT id, name, ats, slug, enabled, status, last_checked FROM companies WHERE ats = ? AND slug = ?").bind(&ats).bind(&slug).fetch_one(&st.db).await?)
}

#[tauri::command]
pub async fn company_toggle(st: State<'_, AppState>, id: i64, enabled: bool) -> Result<()> {
    sqlx::query("UPDATE companies SET enabled = ? WHERE id = ?").bind(enabled).bind(id).execute(&st.db).await?;
    Ok(())
}

pub async fn start_scan(app: &AppHandle) -> Result<ScanProgress> {
    let st = app.state::<AppState>();
    if st.scanning.swap(true, Ordering::SeqCst) {
        return Ok(st.last_progress.lock().await.clone().unwrap_or_default());
    }
    let (db, http, flag, last) = (st.db.clone(), st.http.clone(), st.scanning.clone(), st.last_progress.clone());
    let app2 = app.clone();
    let initial = ScanProgress { running: true, phase: "checking".into(), message: "Starting your search".into(), started_at: db::now(), ..Default::default() };
    *last.lock().await = Some(initial.clone());
    tauri::async_runtime::spawn(async move {
        let last2 = last.clone();
        let app3 = app2.clone();
        let on: Arc<dyn Fn(ScanProgress) + Send + Sync> = Arc::new(move |p: ScanProgress| {
            let _ = app3.emit("scan-progress", &p);
            if let Ok(mut l) = last2.try_lock() {
                *l = Some(p);
            }
        });
        let res = scan::run(&db, &http, on).await;
        flag.store(false, Ordering::SeqCst);
        match res {
            Ok(p) => {
                *last.lock().await = Some(p.clone());
                crate::notify::after_scan(&app2, &db, &p).await;
            }
            Err(e) => {
                let p = ScanProgress { running: false, error: Some(e.to_string()), message: "Scan failed".into(), ..Default::default() };
                let _ = app2.emit("scan-progress", &p);
                *last.lock().await = Some(p);
            }
        }
    });
    Ok(initial)
}

#[tauri::command]
pub async fn scan_now(app: AppHandle) -> Result<ScanProgress> {
    start_scan(&app).await
}

/// Starts a search with these options: saves them as the user's preferences (without the separate rescore a
/// preferences change normally triggers, because the search rescores anyway) and starts at once.
#[tauri::command]
pub async fn search_start(app: AppHandle, st: State<'_, AppState>, prefs: crate::model::Preferences) -> Result<ScanProgress> {
    if st.scanning.load(Ordering::SeqCst) {
        return Ok(st.last_progress.lock().await.clone().unwrap_or_default());
    }
    update_settings(&app, &st.db, |s| {
        let custom = s.prefs.custom_roles.clone();
        s.prefs = prefs;
        s.prefs.custom_roles = custom;
    }).await?;
    start_scan(&app).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStatus {
    current: Option<ScanProgress>,
    last_finished: Option<String>,
    next_scan: Option<String>,
}

#[tauri::command]
pub async fn scan_status(st: State<'_, AppState>) -> Result<ScanStatus> {
    let last: Option<(i64, Option<String>)> = sqlx::query_as("SELECT id, finished_at FROM scans WHERE finished_at IS NOT NULL ORDER BY id DESC LIMIT 1").fetch_optional(&st.db).await?;
    let settings = scan::settings(&st.db).await?;
    let last_finished = last.as_ref().and_then(|l| l.1.clone());
    let next_scan = match (scan::interval_secs(&settings.agent.frequency), &last_finished) {
        (Some(secs), Some(f)) if !settings.agent.paused => chrono::DateTime::parse_from_rfc3339(f).ok().map(|d| (d + chrono::Duration::seconds(secs)).to_rfc3339()),
        _ => None,
    };
    Ok(ScanStatus { current: st.last_progress.lock().await.clone().filter(|p| p.running), last_finished, next_scan })
}

const JOB_COLS: &str = "id, company, title, location, remote, url, source, description, salary_min, salary_max, currency, posted_at, first_seen, local_score, ai_score, ai_reasons, ai_gaps, state, closed, final_score, shortlist, COALESCE(ai_reject, reject) AS reject, dup_count, level, years_min, sponsor, \
    (SELECT a.status FROM applications a WHERE a.job_id = jobs.id) AS app_status, \
    (SELECT r.status FROM apply_runs r WHERE r.job_id = jobs.id AND r.status != 'confirmed' ORDER BY r.updated_at DESC LIMIT 1) AS draft_status, \
    EXISTS (SELECT 1 FROM applied_undo u JOIN applications a ON a.job_id = u.job_id WHERE u.job_id = jobs.id AND a.status = 'applied') AS can_undo";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobQuery {
    tab: String,
    search: Option<String>,
    limit: Option<i64>,
}

fn fts_query(s: &str) -> String {
    s.split_whitespace().map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>()).filter(|w| !w.is_empty()).map(|w| format!("\"{w}\"*")).collect::<Vec<_>>().join(" ")
}

pub async fn query_jobs(db: &Db, tab: &str, search: Option<&str>, limit: i64) -> Result<Vec<Job>> {
    let search = search.map(fts_query).filter(|q| !q.is_empty());
    // "For you" is the top-100 shortlist. A search looks through every visible job, best first.
    // Saved and applied jobs stay listed after the posting closes.
    let (where_state, order) = match tab {
        "saved" => ("state = 'saved'", "first_seen DESC"),
        "hidden" => ("closed = 0 AND (state = 'hidden' OR excluded = 1 OR ai_reject IS NOT NULL)", "first_seen DESC"),
        "applied" => ("state = 'applied'", "first_seen DESC"),
        _ if search.is_some() => ("closed = 0 AND state = 'new' AND excluded = 0 AND ai_reject IS NULL AND dup_of IS NULL", "final_score DESC, first_seen DESC"),
        _ => ("closed = 0 AND shortlist IS NOT NULL", "shortlist ASC"),
    };
    let jobs = match &search {
        Some(q) => {
            let sql = format!("SELECT {JOB_COLS} FROM jobs WHERE {where_state} AND id IN (SELECT job_id FROM jobs_fts WHERE jobs_fts MATCH ?) ORDER BY {order} LIMIT ?");
            sqlx::query_as::<_, Job>(sqlx::AssertSqlSafe(sql)).bind(q).bind(limit).fetch_all(db).await?
        }
        None => {
            let sql = format!("SELECT {JOB_COLS} FROM jobs WHERE {where_state} ORDER BY {order} LIMIT ?");
            sqlx::query_as::<_, Job>(sqlx::AssertSqlSafe(sql)).bind(limit).fetch_all(db).await?
        }
    };
    tracing::info!(tab, search = ?search, results = jobs.len(), "jobs query");
    Ok(jobs)
}

#[tauri::command]
pub async fn jobs_list(st: State<'_, AppState>, query: JobQuery) -> Result<Vec<Job>> {
    query_jobs(&st.db, &query.tab, query.search.as_deref(), query.limit.unwrap_or(300)).await
}

#[tauri::command]
pub async fn job_get(st: State<'_, AppState>, id: String) -> Result<Job> {
    Ok(sqlx::query_as::<_, Job>(sqlx::AssertSqlSafe(format!("SELECT {JOB_COLS} FROM jobs WHERE id = ?"))).bind(id).fetch_one(&st.db).await?)
}

#[tauri::command]
pub async fn job_set_state(st: State<'_, AppState>, id: String, state: String) -> Result<()> {
    if !["new", "saved", "hidden", "applied"].contains(&state.as_str()) {
        return Err(msg("Unknown job state"));
    }
    if state == "applied" {
        mark_applied(&st.db, &id, None).await?;
    } else {
        sqlx::query("UPDATE jobs SET state = ? WHERE id = ?").bind(&state).bind(&id).execute(&st.db).await?;
    }
    Ok(())
}

/// Marks a job Applied (the user's own word: "I applied" or "I pressed Submit") and keeps what it looked like before,
/// so a mistake can be undone exactly.
pub async fn mark_applied(db: &Db, job_id: &str, run_id: Option<&str>) -> Result<()> {
    let prev_state: String = sqlx::query_scalar("SELECT state FROM jobs WHERE id = ?").bind(job_id).fetch_optional(db).await?.unwrap_or_else(|| "new".into());
    let prev_app: Option<(String, String)> = sqlx::query_as("SELECT id, status FROM applications WHERE job_id = ?").bind(job_id).fetch_optional(db).await?;
    if prev_app.as_ref().map(|a| a.1.as_str()) == Some("applied") && prev_state == "applied" {
        return Ok(());
    }
    upsert_application(db, job_id, "applied", None).await?;
    sqlx::query("UPDATE jobs SET state = 'applied' WHERE id = ?").bind(job_id).execute(db).await?;
    let app_id: String = sqlx::query_scalar("SELECT id FROM applications WHERE job_id = ?").bind(job_id).fetch_one(db).await?;
    sqlx::query("INSERT INTO applied_undo (job_id, app_id, prev_job_state, prev_app_status, run_id, at) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT(job_id) DO UPDATE SET app_id = excluded.app_id, prev_job_state = excluded.prev_job_state, prev_app_status = excluded.prev_app_status, run_id = excluded.run_id, at = excluded.at")
        .bind(job_id).bind(&app_id).bind(if prev_state == "applied" { "saved".to_string() } else { prev_state }).bind(prev_app.map(|a| a.1)).bind(run_id).bind(db::now())
        .execute(db).await?;
    Ok(())
}

/// Undoes a mistaken Applied: the application, its Applied event and the job go back to how they were. Only while
/// the application is still at Applied (a reply from the employer makes it real).
pub async fn undo_applied(db: &Db, job_id: &str) -> Result<()> {
    let snap: Option<(String, String, Option<String>, Option<String>)> = sqlx::query_as("SELECT app_id, prev_job_state, prev_app_status, run_id FROM applied_undo WHERE job_id = ?").bind(job_id).fetch_optional(db).await?;
    let Some((app_id, prev_state, prev_app, run_id)) = snap else { return Err(msg("There's nothing to undo for this job.")) };
    let now: Option<String> = sqlx::query_scalar("SELECT status FROM applications WHERE id = ?").bind(&app_id).fetch_optional(db).await?;
    if now.as_deref() != Some("applied") {
        sqlx::query("DELETE FROM applied_undo WHERE job_id = ?").bind(job_id).execute(db).await?;
        return Err(msg("This application has moved past Applied, so it can't be undone."));
    }
    let mut tx = db.begin().await?;
    let last_applied: Option<i64> = sqlx::query_scalar("SELECT id FROM app_events WHERE application_id = ? AND kind = 'applied' ORDER BY at DESC, id DESC LIMIT 1").bind(&app_id).fetch_optional(&mut *tx).await?;
    if let Some(e) = last_applied {
        sqlx::query("DELETE FROM app_events WHERE id = ?").bind(e).execute(&mut *tx).await?;
    }
    match &prev_app {
        None => {
            sqlx::query("DELETE FROM app_events WHERE application_id = ?").bind(&app_id).execute(&mut *tx).await?;
            sqlx::query("DELETE FROM applications WHERE id = ?").bind(&app_id).execute(&mut *tx).await?;
        }
        Some(p) => {
            sqlx::query("UPDATE applications SET status = ?, updated_at = ? WHERE id = ?").bind(p).bind(db::now()).bind(&app_id).execute(&mut *tx).await?;
        }
    }
    sqlx::query("UPDATE jobs SET state = ? WHERE id = ?").bind(&prev_state).bind(job_id).execute(&mut *tx).await?;
    if let Some(r) = &run_id {
        // The draft goes back to the employer's Review page, where it was.
        sqlx::query("UPDATE apply_runs SET status = 'review', attention = 'You undid “I submitted it”. Check the page, then press Submit yourself when you mean to.', finished_at = NULL, updated_at = ? WHERE id = ?").bind(db::now()).bind(r).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO apply_events (run_id, at, kind, detail) VALUES (?, ?, 'user-undid-submission', '')").bind(r).bind(db::now()).execute(&mut *tx).await?;
    }
    sqlx::query("DELETE FROM applied_undo WHERE job_id = ?").bind(job_id).execute(&mut *tx).await?;
    tx.commit().await?;
    db::log(db, "apply", format!("Undid Applied for {job_id}.")).await;
    Ok(())
}

#[tauri::command]
pub async fn applied_undo(app: AppHandle, st: State<'_, AppState>, job_id: String) -> Result<()> {
    undo_applied(&st.db, &job_id).await?;
    let _ = app.emit("applications-changed", &job_id);
    Ok(())
}

/// Ranks one job with the AI on demand (e.g. when the user opens a job that has no explanation yet).
#[tauri::command]
pub async fn job_rank(st: State<'_, AppState>, id: String) -> Result<Job> {
    let job = job_get(st.clone(), id.clone()).await?;
    let settings = scan::settings(&st.db).await?;
    let profile = scan::load_profile(&st.db).await?.ok_or_else(|| msg("Import your resume first."))?;
    let ai = Ai { db: &st.db, http: &st.http, cfg: settings.ai.clone(), key: ai::key_async().await? };
    let _ = &job;
    crate::rank::one(&st.db, &ai, &profile, &settings.prefs, &id).await?;
    job_get(st, id).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pipeline {
    saved: i64,
    applied: i64,
    interviewing: i64,
    offers: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    strong: Vec<Job>,
    strong_count: i64,
    pipeline: Pipeline,
    needs_approval: Vec<ResumeRow>,
    last_scan: Option<ScanProgress>,
    jobs_tracked: i64,
}

#[tauri::command]
pub async fn today(st: State<'_, AppState>) -> Result<Today> {
    let strong_sql = format!("SELECT {JOB_COLS} FROM jobs WHERE closed = 0 AND shortlist IS NOT NULL AND final_score >= ? ORDER BY shortlist LIMIT 6");
    let strong = sqlx::query_as::<_, Job>(sqlx::AssertSqlSafe(strong_sql)).bind(scan::STRONG).fetch_all(&st.db).await?;
    let strong_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE closed = 0 AND shortlist IS NOT NULL AND final_score >= ?").bind(scan::STRONG).fetch_one(&st.db).await?;
    let pipeline = Pipeline {
        saved: count(&st.db, "SELECT COUNT(*) FROM jobs WHERE state = 'saved' AND closed = 0").await?,
        applied: count(&st.db, "SELECT COUNT(*) FROM applications WHERE status = 'applied'").await?,
        interviewing: count(&st.db, "SELECT COUNT(*) FROM applications WHERE status = 'interviewing'").await?,
        offers: count(&st.db, "SELECT COUNT(*) FROM applications WHERE status = 'offer'").await?,
    };
    let needs_approval = sqlx::query_as::<_, ResumeRow>("SELECT * FROM resumes WHERE status = 'needs_approval' ORDER BY created_at DESC LIMIT 5").fetch_all(&st.db).await?;
    let last: Option<(i64, String, Option<String>, i64, i64, i64, i64, i64, i64, Option<String>)> = sqlx::query_as(
        "SELECT id, started_at, finished_at, companies_total, companies_checked, jobs_found, new_jobs, matched, strong, error FROM scans WHERE finished_at IS NOT NULL ORDER BY id DESC LIMIT 1",
    ).fetch_optional(&st.db).await?;
    let last_scan = last.map(|l| ScanProgress { scan_id: l.0, started_at: l.1, finished_at: l.2, companies_total: l.3, companies_checked: l.4, jobs_found: l.5, new_jobs: l.6, matched: l.7, strong: l.8, error: l.9, running: false, message: String::new(), phase: "done".into(), ..Default::default() });
    let jobs_tracked: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE closed = 0").fetch_one(&st.db).await?;
    Ok(Today { strong, strong_count, pipeline, needs_approval, last_scan, jobs_tracked })
}

#[tauri::command]
pub async fn resumes_list(st: State<'_, AppState>) -> Result<Vec<ResumeRow>> {
    Ok(sqlx::query_as::<_, ResumeRow>("SELECT * FROM resumes ORDER BY CASE kind WHEN 'master' THEN 0 ELSE 1 END, created_at DESC").fetch_all(&st.db).await?)
}

#[tauri::command]
pub async fn resume_tailor(st: State<'_, AppState>, job_id: String) -> Result<ResumeRow> {
    let job = job_get(st.clone(), job_id.clone()).await?;
    let settings = scan::settings(&st.db).await?;
    // Start from the resume assigned to this kind of role, so a frontend job starts from the frontend version.
    let (base, template) = resume_for_job(&st.db, &settings, &job.title).await?;
    let profile: Profile = match &base {
        Some(r) => serde_json::from_str(&r.content)?,
        None => scan::load_profile(&st.db).await?.ok_or_else(|| msg("Import your resume first."))?,
    };
    let ai = Ai { db: &st.db, http: &st.http, cfg: settings.ai.clone(), key: ai::key_async().await? };
    let (tailored, changes) = tailor::tailor(&ai, &profile, &job.title, &job.company, &job.description).await?;
    let ats = resume::ats_check(&resume::profile_text(&tailored), Some(&tailored));
    let id = uuid::Uuid::new_v4().to_string();
    let now = db::now();
    sqlx::query("INSERT INTO resumes (id, name, kind, job_id, template, content, changes, ats_score, status, created_at, updated_at) VALUES (?, ?, 'tailored', ?, ?, ?, ?, ?, 'needs_approval', ?, ?)")
        .bind(&id).bind(format!("{} · {}", job.company, job.title)).bind(&job_id).bind(&template)
        .bind(serde_json::to_string(&tailored)?).bind(serde_json::to_string(&changes)?).bind(ats.score as i64).bind(&now).bind(&now)
        .execute(&st.db).await?;
    db::log(&st.db, "resume", format!("Tailored a resume for {} at {}.", job.title, job.company)).await;
    Ok(sqlx::query_as::<_, ResumeRow>("SELECT * FROM resumes WHERE id = ?").bind(&id).fetch_one(&st.db).await?)
}

#[tauri::command]
pub async fn resume_set_status(st: State<'_, AppState>, id: String, status: String) -> Result<()> {
    if !["approved", "needs_approval", "replaced", "discarded"].contains(&status.as_str()) {
        return Err(msg("Unknown resume status"));
    }
    if status == "discarded" {
        sqlx::query("DELETE FROM resumes WHERE id = ? AND kind = 'tailored'").bind(&id).execute(&st.db).await?;
    } else {
        sqlx::query("UPDATE resumes SET status = ?, updated_at = ? WHERE id = ?").bind(&status).bind(db::now()).bind(&id).execute(&st.db).await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn resume_export(st: State<'_, AppState>, id: String, template: String, path: String) -> Result<String> {
    let content: String = sqlx::query_scalar("SELECT content FROM resumes WHERE id = ?").bind(&id).fetch_one(&st.db).await?;
    let profile: Profile = serde_json::from_str(&content)?;
    let mut p = PathBuf::from(&path);
    if p.extension().is_none() {
        p.set_extension("docx");
    }
    resume::export_docx(&profile, &template, &p)?;
    db::log(&st.db, "resume", format!("Exported {}.", p.display())).await;
    Ok(p.to_string_lossy().into())
}

async fn count(db: &Db, sql: &'static str) -> Result<i64> {
    Ok(sqlx::query_scalar::<_, i64>(sql).fetch_one(db).await?)
}

pub async fn upsert_application(db: &Db, job_id: &str, status: &str, notes: Option<String>) -> Result<()> {
    let now = db::now();
    let before: Option<(String, String)> = sqlx::query_as("SELECT id, status FROM applications WHERE job_id = ?").bind(job_id).fetch_optional(db).await?;
    let id = before.as_ref().map(|b| b.0.clone()).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    sqlx::query("INSERT INTO applications (id, job_id, status, notes, created_at, updated_at, stage_at) VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT(job_id) DO UPDATE SET status = excluded.status, notes = CASE WHEN excluded.notes = '' THEN applications.notes ELSE excluded.notes END, updated_at = excluded.updated_at, stage_at = CASE WHEN applications.status = excluded.status THEN applications.stage_at ELSE excluded.updated_at END")
        .bind(&id).bind(job_id).bind(status).bind(notes.unwrap_or_default()).bind(&now).bind(&now).bind(&now)
        .execute(db).await?;
    // The timeline gets an entry whenever the status changes.
    if before.as_ref().map(|b| b.1.as_str()) != Some(status) {
        let title = match status {
            "applied" => "Applied",
            "assessment" => "Assessment",
            "interviewing" => "Interviewing",
            "offer" => "Offer",
            "rejected" => "Not moving forward",
            "withdrawn" => "Withdrew",
            _ => "Status changed",
        };
        sqlx::query("INSERT INTO app_events (application_id, at, kind, title, detail, source) VALUES (?, ?, ?, ?, '', 'user')").bind(&id).bind(&now).bind(status).bind(title).execute(db).await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn applications_list(st: State<'_, AppState>) -> Result<Vec<Application>> {
    Ok(sqlx::query_as::<_, Application>(
        "SELECT a.id, a.job_id, a.status, a.resume_id, a.notes, a.created_at, a.updated_at, j.title, j.company, j.url, j.location, COALESCE(a.stage_at, a.updated_at) AS stage_at, a.source,
           (SELECT title FROM app_events e WHERE e.application_id = a.id ORDER BY at DESC, id DESC LIMIT 1) AS last_event,
           (SELECT at FROM app_events e WHERE e.application_id = a.id ORDER BY at DESC, id DESC LIMIT 1) AS last_event_at,
           (SELECT COUNT(*) FROM emails m WHERE m.application_id = a.id) AS emails,
           (a.status = 'applied' AND EXISTS (SELECT 1 FROM applied_undo u WHERE u.job_id = a.job_id)) AS can_undo
         FROM applications a JOIN jobs j ON j.id = a.job_id ORDER BY a.updated_at DESC",
    ).fetch_all(&st.db).await?)
}

#[tauri::command]
pub async fn application_set(st: State<'_, AppState>, job_id: String, status: String, notes: Option<String>) -> Result<()> {
    if !["applied", "interviewing", "offer", "rejected", "withdrawn"].contains(&status.as_str()) {
        return Err(msg("Unknown application status"));
    }
    upsert_application(&st.db, &job_id, &status, notes).await?;
    sqlx::query("UPDATE jobs SET state = 'applied' WHERE id = ?").bind(&job_id).execute(&st.db).await?;
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Activity {
    ts: String,
    kind: String,
    message: String,
}

#[tauri::command]
pub async fn activity_list(st: State<'_, AppState>, limit: Option<i64>) -> Result<Vec<Activity>> {
    Ok(sqlx::query_as("SELECT ts, kind, message FROM activity ORDER BY id DESC LIMIT ?").bind(limit.unwrap_or(100)).fetch_all(&st.db).await?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataStats {
    jobs: i64,
    applications: i64,
    resumes: i64,
    bytes: u64,
    path: String,
    log_path: String,
}

#[tauri::command]
pub async fn data_stats(app: AppHandle, st: State<'_, AppState>) -> Result<DataStats> {
    let dir = app.path().app_data_dir().map_err(|e| msg(e.to_string()))?;
    let db_path = dir.join("career-agent.db");
    let bytes = ["", "-wal"].iter().filter_map(|s| std::fs::metadata(format!("{}{s}", db_path.display())).ok()).map(|m| m.len()).sum();
    Ok(DataStats {
        jobs: count(&st.db, "SELECT COUNT(*) FROM jobs").await?,
        applications: count(&st.db, "SELECT COUNT(*) FROM applications").await?,
        resumes: count(&st.db, "SELECT COUNT(*) FROM resumes").await?,
        bytes,
        log_path: dir.join("logs").join("career-agent.log").to_string_lossy().into(),
        path: dir.to_string_lossy().into(),
    })
}

/// Exports everything except secrets to one JSON file the user owns.
#[tauri::command]
pub async fn export_data(st: State<'_, AppState>, path: String) -> Result<String> {
    let profile = scan::load_profile(&st.db).await?;
    let settings = scan::settings(&st.db).await?;
    let resumes = resumes_list(st.clone()).await?;
    let applications = applications_list(st.clone()).await?;
    let answers = list_answers(st.clone()).await?;
    let saved = sqlx::query_as::<_, Job>(sqlx::AssertSqlSafe(format!("SELECT {JOB_COLS} FROM jobs WHERE state IN ('saved', 'applied')"))).fetch_all(&st.db).await?;
    let out = serde_json::json!({
        "exportedAt": db::now(), "version": env!("CARGO_PKG_VERSION"),
        "profile": profile, "settings": settings, "resumes": resumes, "applications": applications, "answers": answers, "savedJobs": saved
    });
    let mut p = PathBuf::from(path);
    if p.extension().is_none() {
        p.set_extension("json");
    }
    std::fs::write(&p, serde_json::to_vec_pretty(&out)?)?;
    Ok(p.to_string_lossy().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn search_through_command_path() {
        let db = crate::db::open_memory().await.unwrap();
        sqlx::query("INSERT INTO companies (id, name, ats, slug) VALUES (101, 'Twilio', 'greenhouse', 'twilio')").execute(&db).await.unwrap();
        let job = crate::sources::RawJob { ext_id: "9".into(), title: "Software Engineer (L2)".into(), location: "Remote - US".into(), remote: true, url: "https://x".into(), description: "We use Python and Spring Boot".into(), ..Default::default() };
        scan::store_jobs(&db, 101, "Twilio", "greenhouse", &[job]).await.unwrap();
        sqlx::query("UPDATE jobs SET local_score = 90").execute(&db).await.unwrap();
        crate::rank::shortlist(&db, 50.0, 100).await.unwrap();
        assert_eq!(query_jobs(&db, "new", Some("python"), 400).await.unwrap().len(), 1);
        assert_eq!(query_jobs(&db, "new", Some("spring boot"), 400).await.unwrap().len(), 1);
        assert_eq!(query_jobs(&db, "new", None, 400).await.unwrap().len(), 1);
    }

    /// The contract the browser preview copies (src/lib/search.ts): case-insensitive, word-prefix, every word,
    /// over title, company and description; an unmatched search returns nothing; a blank one returns the list.
    #[tokio::test]
    async fn search_contract() {
        let db = crate::db::open_memory().await.unwrap();
        sqlx::query("INSERT INTO companies (id, name, ats, slug) VALUES (101, 'Northbeam', 'greenhouse', 'northbeam')").execute(&db).await.unwrap();
        let mk = |id: &str, title: &str, d: &str| crate::sources::RawJob { ext_id: id.into(), title: title.into(), location: "Remote - US".into(), remote: true, url: format!("https://x/{id}"), description: d.into(), ..Default::default() };
        scan::store_jobs(&db, 101, "Northbeam", "greenhouse", &[mk("1", "Senior Frontend Engineer", "React and TypeScript"), mk("2", "Backend Engineer", "Rust services")]).await.unwrap();
        sqlx::query("UPDATE jobs SET local_score = 90").execute(&db).await.unwrap();
        crate::rank::shortlist(&db, 50.0, 100).await.unwrap();
        let n = |q: Option<&'static str>| { let db = db.clone(); async move { query_jobs(&db, "new", q, 400).await.unwrap().len() } };
        assert_eq!(n(Some("FRONTEND")).await, 1, "case-insensitive");
        assert_eq!(n(Some("fronten")).await, 1, "word prefix");
        // Every prefix of a word finds it, however far it is typed (the stemmer used to break "enginee").
        for q in ["engin", "enginee", "engineer", "ENGINEER"] { assert_eq!(n(Some(q)).await, 2, "{q}"); }
        assert_eq!(n(Some("ontend")).await, 0, "not the middle of a word");
        assert_eq!(n(Some("northbeam")).await, 2, "company");
        assert_eq!(n(Some("react northbeam")).await, 1, "every word");
        assert_eq!(n(Some("zzzz")).await, 0, "unmatched");
        assert_eq!(n(Some("  ")).await, 2, "blank search is no search");
        assert_eq!(n(None).await, 2);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Resume versions. The master resume is the imported one; "version" rows are the user's own variants of it
// (a frontend-focused one, an AI-focused one...). Tailored rows are per-job and need approval.

#[tauri::command]
pub async fn resume_create(st: State<'_, AppState>, name: String, from_id: Option<String>, template: String) -> Result<ResumeRow> {
    let content: String = match from_id {
        Some(id) => sqlx::query_scalar("SELECT content FROM resumes WHERE id = ?").bind(&id).fetch_one(&st.db).await?,
        None => serde_json::to_string(&scan::load_profile(&st.db).await?.ok_or_else(|| msg("Import your resume first."))?)?,
    };
    let profile: Profile = serde_json::from_str(&content)?;
    let ats = resume::ats_check(&resume::profile_text(&profile), Some(&profile));
    let id = uuid::Uuid::new_v4().to_string();
    let now = db::now();
    let name = if name.trim().is_empty() { "New version".to_string() } else { name.trim().to_string() };
    sqlx::query("INSERT INTO resumes (id, name, kind, template, content, ats_score, status, created_at, updated_at) VALUES (?, ?, 'version', ?, ?, ?, 'approved', ?, ?)")
        .bind(&id).bind(&name).bind(&template).bind(&content).bind(ats.score as i64).bind(&now).bind(&now)
        .execute(&st.db).await?;
    db::log(&st.db, "resume", format!("Created resume version {name}.")).await;
    Ok(sqlx::query_as::<_, ResumeRow>("SELECT * FROM resumes WHERE id = ?").bind(&id).fetch_one(&st.db).await?)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumePatch {
    name: Option<String>,
    template: Option<String>,
    profile: Option<Profile>,
}

#[tauri::command]
pub async fn resume_update(st: State<'_, AppState>, id: String, patch: ResumePatch) -> Result<ResumeRow> {
    let row = sqlx::query_as::<_, ResumeRow>("SELECT * FROM resumes WHERE id = ?").bind(&id).fetch_optional(&st.db).await?.ok_or_else(|| msg("That resume no longer exists."))?;
    let now = db::now();
    if let Some(n) = patch.name.filter(|n| !n.trim().is_empty()) {
        sqlx::query("UPDATE resumes SET name = ?, updated_at = ? WHERE id = ?").bind(n.trim()).bind(&now).bind(&id).execute(&st.db).await?;
    }
    if let Some(t) = patch.template.filter(|t| !t.is_empty()) {
        sqlx::query("UPDATE resumes SET template = ?, updated_at = ? WHERE id = ?").bind(&t).bind(&now).bind(&id).execute(&st.db).await?;
    }
    if let Some(p) = patch.profile {
        let data = serde_json::to_string(&p)?;
        let ats = resume::ats_check(&resume::profile_text(&p), Some(&p));
        sqlx::query("UPDATE resumes SET content = ?, ats_score = ?, updated_at = ? WHERE id = ?").bind(&data).bind(ats.score as i64).bind(&now).bind(&id).execute(&st.db).await?;
        if row.kind == "master" {
            // The master resume and the profile are the same thing.
            sqlx::query("UPDATE profile SET data = ?, updated_at = ? WHERE id = 1").bind(&data).bind(&now).execute(&st.db).await?;
            scan::rescore(&st.db).await?;
        }
    }
    Ok(sqlx::query_as::<_, ResumeRow>("SELECT * FROM resumes WHERE id = ?").bind(&id).fetch_one(&st.db).await?)
}

#[tauri::command]
pub async fn resume_delete(st: State<'_, AppState>, id: String) -> Result<()> {
    let kind: Option<String> = sqlx::query_scalar("SELECT kind FROM resumes WHERE id = ?").bind(&id).fetch_optional(&st.db).await?;
    if kind.as_deref() == Some("master") {
        return Err(msg("The imported resume can't be deleted. Re-import a resume to replace it."));
    }
    sqlx::query("DELETE FROM resumes WHERE id = ? AND kind != 'master'").bind(&id).execute(&st.db).await?;
    let mut s = scan::settings(&st.db).await?;
    let mut changed = false;
    if s.primary_resume.as_deref() == Some(id.as_str()) {
        s.primary_resume = None;
        changed = true;
    }
    for r in s.role_resumes.iter_mut() {
        if r.resume_id.as_deref() == Some(id.as_str()) {
            r.resume_id = None;
            changed = true;
        }
    }
    if changed {
        db::set(&st.db, "settings", &s).await?;
    }
    Ok(())
}

/// The resume and template to use for a job: the version assigned to the closest target role,
/// else the primary resume, else the master.
pub async fn resume_for_job(db: &Db, settings: &Settings, job_title: &str) -> Result<(Option<ResumeRow>, String)> {
    let best = settings
        .role_resumes
        .iter()
        .map(|r| (crate::normalize::title_fit(job_title, &r.role), r))
        .filter(|(f, _)| *f >= 0.5)
        .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(_, r)| r.clone());
    let pick = best.as_ref().and_then(|r| r.resume_id.clone()).or_else(|| settings.primary_resume.clone());
    let mut row = match pick {
        Some(id) => sqlx::query_as::<_, ResumeRow>("SELECT * FROM resumes WHERE id = ?").bind(&id).fetch_optional(db).await?,
        None => None,
    };
    if row.is_none() {
        row = sqlx::query_as::<_, ResumeRow>("SELECT * FROM resumes WHERE kind = 'master' AND status = 'approved' ORDER BY created_at DESC LIMIT 1").fetch_optional(db).await?;
    }
    let template = best.map(|r| r.template).filter(|t| !t.is_empty()).or_else(|| row.as_ref().map(|r| r.template.clone())).unwrap_or_else(|| settings.template.clone());
    Ok((row, template))
}

#[tauri::command]
pub async fn resume_for_job_cmd(st: State<'_, AppState>, job_id: String) -> Result<serde_json::Value> {
    let job = job_get(st.clone(), job_id).await?;
    let settings = scan::settings(&st.db).await?;
    let (row, template) = resume_for_job(&st.db, &settings, &job.title).await?;
    Ok(serde_json::json!({ "resume": row, "template": template }))
}

/// Holds rendered resume pages for the resume:// protocol (preview frames and the print window).
#[derive(Default)]
pub struct Previews(pub std::sync::Mutex<std::collections::HashMap<String, String>>);

#[tauri::command]
pub fn resume_preview_set(previews: State<'_, Previews>, key: String, html: String) -> Result<()> {
    let mut m = previews.0.lock().map_err(|_| msg("preview lock"))?;
    if m.len() > 40 {
        m.clear();
    }
    m.insert(key, html);
    Ok(())
}

/// Opens the rendered resume in its own window and shows the system print panel, where "Save as PDF" writes the file.
#[tauri::command]
pub async fn resume_print(app: AppHandle, key: String, title: String) -> Result<()> {
    let label = format!("print-{}", key.chars().filter(|c| c.is_ascii_alphanumeric()).take(24).collect::<String>());
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.close();
    }
    let url = if cfg!(windows) { format!("http://resume.localhost/{key}") } else { format!("resume://localhost/{key}") };
    let printed = Arc::new(AtomicBool::new(false));
    tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::CustomProtocol(url.parse().map_err(|_| msg("bad url"))?))
        .title(title)
        .inner_size(860.0, 1000.0)
        .on_page_load(move |w, p| {
            if matches!(p.event(), tauri::webview::PageLoadEvent::Finished) && !printed.swap(true, Ordering::SeqCst) {
                let w = w.clone();
                // Give the template a moment to paginate before printing.
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(900));
                    if cfg!(target_os = "macos") {
                        let _ = w.print();
                    } else {
                        let _ = w.eval("window.print()");
                    }
                });
            }
        })
        .build()?;
    Ok(())
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct OriginalFile {
    pub path: String,
    pub file_name: String,
    pub mime: String,
}

async fn keep_original(app: &AppHandle, src: &std::path::Path, file_name: &str) -> Result<()> {
    let st = app.state::<AppState>();
    let dir = app.path().app_data_dir().map_err(|e| msg(e.to_string()))?.join("resumes");
    tokio::fs::create_dir_all(&dir).await?;
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("pdf").to_ascii_lowercase();
    // Remove the previous original so only the current one is kept.
    if let Some(old) = db::get::<OriginalFile>(&st.db, "original_resume").await? {
        let _ = tokio::fs::remove_file(&old.path).await;
    }
    let dest = dir.join(format!("original-{}.{ext}", &uuid::Uuid::new_v4().to_string()[..8]));
    tokio::fs::copy(src, &dest).await?;
    let mime = match ext.as_str() {
        "pdf" => "application/pdf",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "doc" => "application/msword",
        _ => "text/plain",
    };
    db::set(&st.db, "original_resume", &OriginalFile { path: dest.to_string_lossy().into(), file_name: file_name.to_string(), mime: mime.into() }).await?;
    Ok(())
}

#[tauri::command]
pub async fn original_resume(st: State<'_, AppState>) -> Result<Option<OriginalFile>> {
    let f = db::get::<OriginalFile>(&st.db, "original_resume").await?;
    Ok(f.filter(|f| std::path::Path::new(&f.path).exists()))
}

/// The file to upload for a job: the user's original when the chosen template is "original",
/// otherwise a Word file of the chosen version. Returns (file name, mime, bytes).
pub async fn upload_file_for_job(app: &AppHandle, job_id: &str, job_title: &str) -> Result<(String, String, Vec<u8>, String)> {
    let st = app.state::<AppState>();
    let settings = scan::settings(&st.db).await?;
    let (row, mut template) = resume_for_job(&st.db, &settings, job_title).await?;
    // A resume tailored to this job and approved goes instead, in the same template as the one it came from.
    let tailored = sqlx::query_as::<_, ResumeRow>("SELECT * FROM resumes WHERE kind = 'tailored' AND job_id = ? AND status = 'approved' ORDER BY updated_at DESC LIMIT 1").bind(job_id).fetch_optional(&st.db).await?;
    if let Some(t) = &tailored {
        if template == "original" || template.is_empty() {
            template = if t.template.is_empty() || t.template == "original" { settings.template.clone() } else { t.template.clone() };
        }
    }
    let row = tailored.or(row).ok_or_else(|| msg("Import your resume first."))?;
    if template == "original" {
        if let Some(f) = original_resume(st.clone()).await? {
            let bytes = tokio::fs::read(&f.path).await?;
            return Ok((f.file_name, f.mime, bytes, row.name));
        }
    }
    let profile: Profile = serde_json::from_str(&row.content)?;
    let dir = app.path().app_cache_dir().map_err(|e| msg(e.to_string()))?.join("uploads");
    tokio::fs::create_dir_all(&dir).await?;
    let base: String = profile.name.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect::<String>().trim().replace(' ', "_");
    let name = format!("{}_Resume.docx", if base.is_empty() { "My" } else { &base });
    let path = dir.join(&name);
    resume::export_docx(&profile, &template, &path)?;
    let bytes = tokio::fs::read(&path).await?;
    Ok((name, "application/vnd.openxmlformats-officedocument.wordprocessingml.document".into(), bytes, row.name))
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Discovered {
    ats: String,
    slug: String,
    name: String,
    source: String,
    jobs: i64,
    first_seen: String,
}

#[tauri::command]
pub async fn discovered_list(st: State<'_, AppState>) -> Result<Vec<Discovered>> {
    Ok(sqlx::query_as("SELECT ats, slug, name, source, jobs, first_seen FROM discovered WHERE status = 'new' ORDER BY jobs DESC, first_seen DESC").fetch_all(&st.db).await?)
}

/// Adds suggested companies to the watch list, or declines them so they are not suggested again.
#[tauri::command]
pub async fn discovered_decide(st: State<'_, AppState>, items: Vec<(String, String)>, add: bool) -> Result<i64> {
    let mut n = 0;
    for (ats, slug) in items {
        let name: Option<String> = sqlx::query_scalar("SELECT name FROM discovered WHERE ats = ? AND slug = ?").bind(&ats).bind(&slug).fetch_optional(&st.db).await?;
        let Some(name) = name else { continue };
        if add {
            sqlx::query("INSERT INTO companies (name, ats, slug) VALUES (?, ?, ?) ON CONFLICT(ats, slug) DO UPDATE SET enabled = 1").bind(&name).bind(&ats).bind(&slug).execute(&st.db).await?;
        }
        sqlx::query("UPDATE discovered SET status = ? WHERE ats = ? AND slug = ?").bind(if add { "added" } else { "declined" }).bind(&ats).bind(&slug).execute(&st.db).await?;
        n += 1;
    }
    if n > 0 {
        db::log(&st.db, "companies", format!("{} {n} suggested compan{}.", if add { "Added" } else { "Declined" }, if n == 1 { "y" } else { "ies" })).await;
    }
    Ok(n)
}

/// Erases everything Career Agent keeps on this computer: profile, resumes, jobs, applications, answers, settings,
/// the activity log and the AI key. Watched companies go back to the starting list. The app then starts from onboarding.
#[tauri::command]
pub async fn erase_all_data(app: AppHandle, st: State<'_, AppState>) -> Result<()> {
    if st.scanning.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(msg("A scan is running. Wait for it to finish, then erase."));
    }
    if let Some(w) = app.get_webview(crate::browser::LABEL) {
        let _ = w.close();
    }
    let mut tx = st.db.begin().await?;
    for sql in [
        "DELETE FROM applications", "DELETE FROM jobs_fts", "DELETE FROM jobs", "DELETE FROM resumes", "DELETE FROM profile",
        "DELETE FROM answers", "DELETE FROM ai_usage", "DELETE FROM activity", "DELETE FROM scans", "DELETE FROM discovered",
        "DELETE FROM companies", "DELETE FROM settings",
    ] {
        sqlx::query(sql).execute(&mut *tx).await?;
    }
    sqlx::query("INSERT OR IGNORE INTO companies (name, ats, slug) VALUES ('Hacker News: Who is hiring', 'hn', 'whoishiring'), ('Hacker News: YC startup jobs', 'hn', 'jobs')").execute(&mut *tx).await?;
    tx.commit().await?;
    crate::scan::seed_companies(&st.db).await?;
    *st.last_progress.lock().await = None;
    secrets::delete(secrets::AI_KEY)?;
    let dir = app.path().app_data_dir().map_err(|e| msg(e.to_string()))?;
    for sub in ["resumes", "original"] {
        let _ = std::fs::remove_dir_all(dir.join(sub));
    }
    if let Ok(mut m) = app.state::<Previews>().0.lock() {
        m.clear();
    }
    let _ = sqlx::query("VACUUM").execute(&st.db).await;
    tracing::info!("all data erased by the user");
    Ok(())
}


// ---------- application tracker ----------

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AppEvent {
    pub id: i64,
    pub at: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub email_id: Option<String>,
    pub source: String,
}

#[tauri::command]
pub async fn application_events(st: State<'_, AppState>, id: String) -> Result<Vec<AppEvent>> {
    Ok(sqlx::query_as("SELECT id, at, kind, title, detail, email_id, source FROM app_events WHERE application_id = ? ORDER BY at DESC, id DESC").bind(id).fetch_all(&st.db).await?)
}

/// An application made somewhere else, added by hand.
#[tauri::command]
pub async fn application_add(st: State<'_, AppState>, company: String, title: String, url: String, status: String) -> Result<()> {
    let (company, title) = (company.trim().to_string(), title.trim().to_string());
    if company.is_empty() || title.is_empty() {
        return Err(msg("Add the company and the role."));
    }
    let job_id = format!("manual:{}", uuid::Uuid::new_v4().simple());
    let now = db::now();
    sqlx::query("INSERT INTO jobs (id, company_id, company, title, location, remote, url, source, description, first_seen, last_seen, content_hash, state, closed, detail) VALUES (?, NULL, ?, ?, '', 0, ?, 'manual', '', ?, ?, '', 'applied', 1, 1)")
        .bind(&job_id).bind(&company).bind(&title).bind(url.trim()).bind(&now).bind(&now).execute(&st.db).await?;
    upsert_application(&st.db, &job_id, if status.is_empty() { "applied" } else { &status }, None).await?;
    sqlx::query("UPDATE applications SET source = 'manual' WHERE job_id = ?").bind(&job_id).execute(&st.db).await?;
    Ok(())
}

#[tauri::command]
pub async fn application_note(st: State<'_, AppState>, id: String, note: String) -> Result<()> {
    sqlx::query("UPDATE applications SET notes = ?, updated_at = ? WHERE id = ?").bind(note).bind(db::now()).bind(id).execute(&st.db).await?;
    Ok(())
}

// ---------- Gmail ----------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GmailStatus {
    /// "setup": no Google client in this build or added by the user. "off": ready to connect. "on": reading.
    /// "reconnect": Google stopped honouring the permission; Connect again.
    pub state: String,
    /// "built-in" (Career Agent's client) or "own" (one the user added).
    pub client: String,
    /// Google still shows its "unverified app" screen for the built-in client.
    pub unverified: bool,
    pub connecting: bool,
    pub email: String,
    pub last_sync: Option<String>,
    /// Why the last sync failed, if it did (cleared by the next good one).
    pub last_error: Option<String>,
    pub last_attempt: Option<String>,
    pub unclear: String,
    pub held: i64,
    pub read: i64,
}

#[tauri::command]
pub async fn gmail_status(st: State<'_, AppState>) -> Result<GmailStatus> {
    let s = scan::settings(&st.db).await?;
    let g = s.gmail.clone();
    let (client, refresh) = tokio::task::spawn_blocking(move || (crate::gmail::client(&g).map(|c| c.source), secrets::get(crate::gmail::REFRESH).ok().flatten().is_some()))
        .await
        .map_err(|_| msg("Keychain error"))?;
    let state = match (client, refresh && !s.gmail.email.is_empty()) {
        (None, _) => "setup",
        (Some(_), true) if s.gmail.needs_reconnect => "reconnect",
        (Some(_), true) => "on",
        (Some(_), false) => "off",
    };
    Ok(GmailStatus {
        state: state.into(),
        client: client.unwrap_or("").into(),
        unverified: client == Some("built-in") && !crate::gmail::BUILT_IN_VERIFIED,
        connecting: crate::gmail::is_connecting(),
        email: s.gmail.email.clone(),
        last_sync: s.gmail.last_sync.clone(),
        last_error: s.gmail.last_error.clone(),
        last_attempt: s.gmail.last_attempt.clone(),
        unclear: if s.gmail.unclear.is_empty() { "ask".into() } else { s.gmail.unclear.clone() },
        held: sqlx::query_scalar("SELECT COUNT(*) FROM emails WHERE state = 'held'").fetch_one(&st.db).await?,
        read: sqlx::query_scalar("SELECT COUNT(*) FROM emails").fetch_one(&st.db).await?,
    })
}

/// Adds the user's own Google client from the JSON file Google Cloud gives for a Desktop client (advanced; the app's
/// built-in client is used otherwise).
#[tauri::command]
pub async fn gmail_set_client(app: AppHandle, st: State<'_, AppState>, json: String) -> Result<()> {
    let (id, secret) = crate::gmail::parse_client_file(&json)?;
    tokio::task::spawn_blocking(move || secrets::set(crate::gmail::SECRET, &secret)).await.map_err(|_| msg("Keychain error"))??;
    update_settings(&app, &st.db, |s| s.gmail.client_id = id.clone()).await?;
    Ok(())
}

/// Goes back to Career Agent's built-in client.
#[tauri::command]
pub async fn gmail_clear_client(app: AppHandle, st: State<'_, AppState>) -> Result<()> {
    tokio::task::spawn_blocking(|| secrets::delete(crate::gmail::SECRET)).await.map_err(|_| msg("Keychain error"))??;
    update_settings(&app, &st.db, |s| s.gmail.client_id.clear()).await?;
    Ok(())
}

/// Opens Google's permission page in the user's default browser and waits for them to finish there.
#[tauri::command]
pub async fn gmail_connect(app: AppHandle, st: State<'_, AppState>, hint: Option<String>) -> Result<String> {
    let s = scan::settings(&st.db).await?;
    let g = s.gmail.clone();
    let client = tokio::task::spawn_blocking(move || crate::gmail::client(&g)).await.map_err(|_| msg("Keychain error"))?
        .ok_or_else(|| msg("This build of Career Agent has no Google client. Add your own under Advanced."))?;
    let opener = app.clone();
    let (refresh, email) = crate::gmail::connect(&st.http, &client, hint.as_deref(), move |url| {
        use tauri_plugin_opener::OpenerExt;
        let _ = opener.opener().open_url(url, None::<&str>);
    }).await?;
    // Replacing an earlier permission: revoke the old one so only one stays active at Google.
    let old = tokio::task::spawn_blocking(|| secrets::get(crate::gmail::REFRESH)).await.map_err(|_| msg("Keychain error"))?.ok().flatten();
    if let Some(old) = old.filter(|o| *o != refresh) {
        crate::gmail::revoke(&st.http, &old).await;
    }
    tokio::task::spawn_blocking(move || secrets::set(crate::gmail::REFRESH, &refresh)).await.map_err(|_| msg("Keychain error"))??;
    let e = email.clone();
    let same = s.gmail.email.eq_ignore_ascii_case(&email);
    update_settings(&app, &st.db, |s| {
        s.gmail.email = e.clone();
        s.gmail.needs_reconnect = false;
        // A different inbox starts fresh; reconnecting the same one carries on where it left off.
        if !same { s.gmail.last_sync = None; }
    }).await?;
    db::log(&st.db, "gmail", format!("Connected Gmail ({email}), read-only, using {} Google client.", if client.source == "own" { "your own" } else { "Career Agent's" })).await;
    // Bring Career Agent back to the front after the browser.
    use tauri::Manager;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    Ok(email)
}

#[tauri::command]
pub fn gmail_cancel() {
    crate::gmail::cancel_connect();
}

#[tauri::command]
pub async fn gmail_disconnect(app: AppHandle, st: State<'_, AppState>) -> Result<()> {
    // Revoke at Google first, so the access is gone there too, not only forgotten here.
    let token = tokio::task::spawn_blocking(|| secrets::get(crate::gmail::REFRESH)).await.map_err(|_| msg("Keychain error"))??;
    if let Some(t) = token {
        crate::gmail::revoke(&st.http, &t).await;
    }
    tokio::task::spawn_blocking(|| secrets::delete(crate::gmail::REFRESH)).await.map_err(|_| msg("Keychain error"))??;
    update_settings(&app, &st.db, |s| { s.gmail.email.clear(); s.gmail.last_sync = None; s.gmail.needs_reconnect = false; }).await?;
    db::log(&st.db, "gmail", "Disconnected Gmail. Emails already read stay on this computer until you erase data.").await;
    Ok(())
}

#[tauri::command]
pub async fn gmail_sync(app: AppHandle, st: State<'_, AppState>) -> Result<crate::gmail::SyncReport> {
    run_gmail_sync(&app, &st.db, &st.http).await
}

static GMAIL_SYNCING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// One Gmail sync, from the Sync button or the background timer. Only one runs at a time; a failure is
/// recorded so the Gmail sheet can say what went wrong instead of looking idle.
pub async fn run_gmail_sync(app: &AppHandle, db: &crate::db::Db, http: &reqwest::Client) -> Result<crate::gmail::SyncReport> {
    use std::sync::atomic::Ordering;
    if GMAIL_SYNCING.swap(true, Ordering::SeqCst) {
        return Err(msg("Gmail is already syncing."));
    }
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            GMAIL_SYNCING.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let _done = Done;
    let s = scan::settings(db).await?;
    if s.gmail.email.is_empty() {
        return Err(msg("Connect Gmail first."));
    }
    let token = match crate::gmail::access_token(http, &s.gmail).await {
        Ok(t) => t,
        Err(crate::gmail::TokenError::Revoked) => {
            update_settings(app, db, |s| { s.gmail.needs_reconnect = true; s.gmail.last_error = Some("Google stopped Career Agent's access. Press Reconnect.".into()); s.gmail.last_attempt = Some(db::now()); }).await?;
            db::log(db, "gmail", "Google stopped Career Agent's access to Gmail. Reconnect to keep reading job emails.").await;
            return Err(msg("Google stopped Career Agent's access to your Gmail (it was removed in your Google account, or your password changed). Press Reconnect."));
        }
        Err(crate::gmail::TokenError::Other(e)) => {
            let e2 = e.clone();
            update_settings(app, db, |s| { s.gmail.last_error = Some(e2); s.gmail.last_attempt = Some(db::now()); }).await?;
            return Err(msg(e));
        }
    };
    let started = db::now();
    let rep = match crate::gmail::sync(db, http, &s.gmail, &token).await {
        Ok(r) => r,
        Err(e) => {
            let text = e.to_string();
            update_settings(app, db, |s| { s.gmail.last_error = Some(text); s.gmail.last_attempt = Some(db::now()); }).await?;
            return Err(e);
        }
    };
    // When some emails couldn't be read, keep the old starting point so they're listed again next time.
    let advance = rep.failed == 0;
    update_settings(app, db, |s| { if advance { s.gmail.last_sync = Some(started.clone()); } s.gmail.needs_reconnect = false; s.gmail.last_error = None; s.gmail.last_attempt = Some(db::now()); }).await?;
    if rep.checked > 0 || rep.failed > 0 {
        db::log(db, "gmail", format!("Read {} new job emails: {} applications updated, {} added, {} waiting for you{}.", rep.checked, rep.updated, rep.added, rep.held,
            if rep.failed > 0 { format!(", {} to retry", rep.failed) } else { String::new() })).await;
    }
    let _ = app.emit("applications-changed", ());
    Ok(rep)
}

/// Syncs Gmail a minute after launch and every 15 minutes while Career Agent runs, when Gmail is connected.
pub fn start_gmail_autosync(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        loop {
            let st = app.state::<AppState>();
            if let Ok(s) = scan::settings(&st.db).await {
                if !s.gmail.email.is_empty() && !s.gmail.needs_reconnect {
                    if let Err(e) = run_gmail_sync(&app, &st.db, &st.http).await {
                        tracing::warn!("gmail auto-sync: {e}");
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(15 * 60)).await;
        }
    });
}

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct HeldEmail {
    pub id: String,
    pub from_name: String,
    pub from_addr: String,
    pub subject: String,
    pub snippet: String,
    pub received_at: String,
    pub kind: Option<String>,
    pub company: Option<String>,
    pub role: Option<String>,
    pub ai_note: Option<String>,
    pub hold_reason: Option<String>,
    #[sqlx(skip)]
    pub choices: Vec<AppChoice>,
    #[serde(skip)]
    pub candidates: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AppChoice {
    pub id: String,
    pub title: String,
    pub status: String,
}

#[tauri::command]
pub async fn emails_held(st: State<'_, AppState>) -> Result<Vec<HeldEmail>> {
    let mut rows: Vec<HeldEmail> = sqlx::query_as("SELECT id, from_name, from_addr, subject, snippet, received_at, kind, company, role, ai_note, hold_reason, candidates FROM emails WHERE state = 'held' ORDER BY received_at DESC LIMIT 200").fetch_all(&st.db).await?;
    for r in rows.iter_mut() {
        let ids: Vec<String> = r.candidates.as_deref().and_then(|c| serde_json::from_str(c).ok()).unwrap_or_default();
        for id in ids {
            if let Some((title, status)) = sqlx::query_as::<_, (String, String)>("SELECT j.title, a.status FROM applications a JOIN jobs j ON j.id = a.job_id WHERE a.id = ?").bind(&id).fetch_optional(&st.db).await? {
                r.choices.push(AppChoice { id, title, status });
            }
        }
    }
    Ok(rows)
}

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct EmailView {
    pub id: String,
    pub from_name: String,
    pub from_addr: String,
    pub subject: String,
    pub body: String,
    pub received_at: String,
    pub thread_id: String,
}

#[tauri::command]
pub async fn email_get(st: State<'_, AppState>, id: String) -> Result<EmailView> {
    Ok(sqlx::query_as("SELECT id, from_name, from_addr, subject, body, received_at, thread_id FROM emails WHERE id = ?").bind(id).fetch_one(&st.db).await?)
}

/// The user decides what a held email means (or that it isn't about an application).
#[tauri::command]
pub async fn email_decide(st: State<'_, AppState>, id: String, kind: String, company: Option<String>, application_id: Option<String>) -> Result<()> {
    let k = crate::mailclass::Kind::parse(&kind).ok_or_else(|| msg("Unknown choice"))?;
    let (subject, received, guess, role): (String, String, Option<String>, Option<String>) = sqlx::query_as("SELECT subject, received_at, company, role FROM emails WHERE id = ?").bind(&id).fetch_one(&st.db).await?;
    let company = company.filter(|c| !c.trim().is_empty()).or(guess);
    if k != crate::mailclass::Kind::NotJob && company.is_none() {
        return Err(msg("Which company is this from? Add the company name."));
    }
    sqlx::query("UPDATE emails SET company = ? WHERE id = ?").bind(&company).bind(&id).execute(&st.db).await?;
    crate::gmail::apply_to(&st.db, &id, k, company.as_deref(), role.as_deref(), &received, &subject, "user", application_id.as_deref().filter(|s| !s.is_empty())).await?;
    if k == crate::mailclass::Kind::NotJob {
        sqlx::query("UPDATE emails SET state = 'ignored' WHERE id = ?").bind(&id).execute(&st.db).await?;
    }
    Ok(())
}

/// Only when the user asks: sends trimmed, redacted text of held emails to the AI, then applies its reading.
#[tauri::command]
pub async fn email_ask_ai(st: State<'_, AppState>, ids: Vec<String>) -> Result<i64> {
    let s = scan::settings(&st.db).await?;
    if s.gmail.unclear == "never" {
        return Err(msg("Sending emails to the AI is turned off in Gmail settings."));
    }
    let key = crate::ai::key_async().await?;
    let profile = scan::load_profile(&st.db).await?.unwrap_or_default();
    let own: Vec<String> = [profile.name.clone(), profile.email.clone(), profile.phone.clone()].into_iter().chain(profile.name.split_whitespace().map(String::from)).filter(|x| x.len() > 2).collect();
    let own_refs: Vec<&str> = own.iter().map(String::as_str).collect();
    let ai = crate::ai::Ai { db: &st.db, http: &st.http, cfg: s.ai.clone(), key };
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct One { id: String, status: String, company: Option<String>, role: Option<String>, note: String }
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Out { results: Vec<One> }
    let mut done = 0;
    for chunk in ids.chunks(6) {
        let mut items = vec![];
        for id in chunk {
            let (from, subject, body): (String, String, String) = sqlx::query_as("SELECT from_name || ' <' || from_addr || '>', subject, body FROM emails WHERE id = ? AND state = 'held'").bind(id).fetch_one(&st.db).await?;
            let text: String = crate::gmail::redact(&body, &own_refs).chars().take(1200).collect();
            items.push(format!("<email id=\"{id}\">\nFrom: {}\nSubject: {}\n{text}\n</email>", crate::gmail::redact(&from, &own_refs), crate::gmail::redact(&subject, &own_refs)));
        }
        let user = format!("{}\n\nFor each email return {{\"results\": [{{\"id\", \"status\": one of applied|assessment|interviewing|offer|rejected|not_job, \"company\": the hiring company or null, \"role\": job title or null, \"note\": under 12 words saying what the email asks or tells}}]}}.", items.join("\n"));
        let out: Out = ai.chat_json("email", "You read job-application emails and say what each means for the application. Be literal; use not_job for job alerts, newsletters and anything not about an application the candidate made.", &user, 160 * chunk.len() as u32 + 100).await?;
        for r in out.results {
            if !chunk.contains(&r.id) {
                continue;
            }
            let Some(k) = crate::mailclass::Kind::parse(&r.status) else { continue };
            let (subject, received, guess, role): (String, String, Option<String>, Option<String>) = sqlx::query_as("SELECT subject, received_at, company, role FROM emails WHERE id = ?").bind(&r.id).fetch_one(&st.db).await?;
            let company = r.company.filter(|c| !c.trim().is_empty()).or(guess);
            sqlx::query("UPDATE emails SET ai_note = ?, company = ? WHERE id = ?").bind(&r.note).bind(&company).bind(&r.id).execute(&st.db).await?;
            if k == crate::mailclass::Kind::NotJob {
                sqlx::query("UPDATE emails SET kind = 'not_job', state = 'ignored' WHERE id = ?").bind(&r.id).execute(&st.db).await?;
            } else if company.is_some() {
                crate::gmail::apply(&st.db, &r.id, k, company.as_deref(), r.role.or(role).as_deref(), &received, &subject, "ai").await?;
            } else {
                // The AI couldn't tell the company either: stays held, now with a note.
                continue;
            }
            done += 1;
        }
    }
    Ok(done)
}

/// Changes stored settings from the backend and tells the window, so the UI never holds a stale copy.
pub async fn update_settings(app: &AppHandle, db: &Db, f: impl FnOnce(&mut Settings)) -> Result<()> {
    let mut s = scan::settings(db).await?;
    f(&mut s);
    db::set(db, "settings", &s).await?;
    use tauri::Emitter;
    let _ = app.emit("settings-changed", &s);
    Ok(())
}

/// Role suggestions while typing: the user's own roles, titles from real postings and common roles.
#[tauri::command]
pub async fn role_suggest(st: State<'_, AppState>, q: String, exclude: Vec<String>) -> Result<Vec<crate::roles::RoleSuggestion>> {
    let s = scan::settings(&st.db).await?;
    crate::roles::suggest(&st.db, &q, &s.prefs.custom_roles, &exclude, 8).await
}
