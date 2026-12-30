//! A scan, as a pipeline:
//!   1. fetch    every enabled board, politely, with conditional requests; store with one upsert pass per board
//!   2. discover new company boards linked from hiring posts
//!   3. details  download full descriptions only for jobs that pass the cheap filters (title, place, level)
//!   4. score    locally, only jobs that are new or changed, or all of them when the profile or preferences change
//!   5. dedup    one posting per company and role
//!   6. rank     the AI judges only shortlist candidates it hasn't judged for this profile, in batches
//!   7. shortlist the top 100
//! Jobs are never closed on a failed or suspicious fetch, and saved or applied jobs are never closed by a scan.
use crate::ai::{self, Ai};
use crate::db::{self, Db};
use crate::error::Result;
use crate::matching::{self, JobLite};
use crate::model::{Profile, ScanItem, ScanProgress, Settings};
use crate::normalize;
use crate::rank;
use crate::sources::{self, Cond, FetchError, Fetched, RawJob};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, Semaphore};

pub const STRONG: i64 = 85;
/// Most jobs the AI judges in one scan. In steady state far fewer are needed: only new candidates near the top.
const AI_PER_SCAN: i64 = 60;
/// Most full descriptions downloaded in one scan.
const DETAILS_PER_SCAN: usize = 300;
/// Jobs from searched sources (Workday) close when not seen for this long.
const SEARCH_STALE_DAYS: i64 = 21;

pub async fn seed_companies(db: &Db) -> Result<()> {
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM companies WHERE ats NOT IN ('hn', 'newgrad', 'fixture')").fetch_one(db).await?;
    if n == 0 {
        for (name, ats, slug) in sources::SEED {
            sqlx::query("INSERT OR IGNORE INTO companies (name, ats, slug) VALUES (?, ?, ?)").bind(name).bind(ats).bind(slug).execute(db).await?;
        }
    }
    Ok(())
}

pub async fn load_profile(db: &Db) -> Result<Option<Profile>> {
    let s: Option<String> = sqlx::query_scalar("SELECT data FROM profile WHERE id = 1").fetch_optional(db).await?;
    Ok(match s {
        Some(s) => Some(serde_json::from_str(&s)?),
        None => None,
    })
}

pub async fn settings(db: &Db) -> Result<Settings> {
    Ok(db::get::<Settings>(db, "settings").await?.unwrap_or_default())
}

/// Upserts one board's jobs in a single transaction: new jobs are inserted with their facts, changed jobs are
/// updated and re-queued for scoring, unchanged jobs only get their last-seen time bumped (one statement).
pub async fn store_jobs(db: &Db, company_id: i64, company: &str, source: &str, jobs: &[RawJob]) -> Result<(i64, i64)> {
    let now = db::now();
    let existing: HashMap<String, String> = sqlx::query_as::<_, (String, String)>("SELECT id, content_hash FROM jobs WHERE company_id = ?")
        .bind(company_id).fetch_all(db).await?.into_iter().collect();
    let mut new = 0;
    let mut unchanged: Vec<String> = vec![];
    // Some boards list the same posting twice; the first copy wins.
    let mut seen = std::collections::HashSet::new();
    let mut tx = db.begin().await?;
    for j in jobs {
        if j.title.is_empty() || j.url.is_empty() {
            continue;
        }
        let company = j.company.as_deref().unwrap_or(company);
        let id = format!("{source}:{company_id}:{}", j.ext_id);
        if !seen.insert(id.clone()) {
            continue;
        }
        // List-only postings are fingerprinted without a description, so fetching details later doesn't look like a change.
        let hash = if j.needs_detail { matching::content_hash(&j.title, &j.location, j.posted_at.as_deref().unwrap_or("")) } else { matching::content_hash(&j.title, &j.location, &j.description) };
        let f = matching::facts(&j.title, &j.location, &j.description);
        let key = normalize::dedup_key(company, &j.title);
        match existing.get(&id) {
            Some(old) if *old == hash => unchanged.push(id),
            Some(_) => {
                sqlx::query("UPDATE jobs SET last_seen = ?, closed = 0, title = ?, location = ?, remote = ?, url = ?, description = CASE WHEN ? THEN description ELSE ? END, salary_min = ?, salary_max = ?, currency = ?, content_hash = ?, countries = ?, level = ?, years_min = CASE WHEN ? THEN years_min ELSE ? END, sponsor = CASE WHEN ? THEN sponsor ELSE ? END, dedup_key = ?, detail = ?, score_key = NULL, ai_hash = NULL, ai_reject = NULL WHERE id = ?")
                    .bind(&now).bind(&j.title).bind(&j.location).bind(j.remote || f.place.remote).bind(&j.url)
                    .bind(j.needs_detail).bind(&j.description).bind(j.salary_min).bind(j.salary_max).bind(&j.currency).bind(&hash)
                    .bind(f.place.as_codes()).bind(f.level.map(|l| l.name())).bind(j.needs_detail).bind(f.years).bind(j.needs_detail).bind(f.sponsor.map(|b| b as i64))
                    .bind(&key).bind(!j.needs_detail).bind(&id)
                    .execute(&mut *tx).await?;
                if !j.needs_detail {
                    sqlx::query("DELETE FROM jobs_fts WHERE job_id = ?").bind(&id).execute(&mut *tx).await?;
                    sqlx::query("INSERT INTO jobs_fts (job_id, title, company, description) VALUES (?, ?, ?, ?)").bind(&id).bind(&j.title).bind(company).bind(&j.description).execute(&mut *tx).await?;
                }
            }
            None => {
                new += 1;
                sqlx::query("INSERT INTO jobs (id, company_id, company, title, location, remote, url, source, description, salary_min, salary_max, currency, posted_at, first_seen, last_seen, content_hash, countries, level, years_min, sponsor, dedup_key, detail) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")
                    .bind(&id).bind(company_id).bind(company).bind(&j.title).bind(&j.location).bind(j.remote || f.place.remote).bind(&j.url).bind(source).bind(&j.description)
                    .bind(j.salary_min).bind(j.salary_max).bind(&j.currency).bind(&j.posted_at).bind(&now).bind(&now).bind(&hash)
                    .bind(f.place.as_codes()).bind(f.level.map(|l| l.name())).bind(f.years).bind(f.sponsor.map(|b| b as i64)).bind(&key).bind(!j.needs_detail)
                    .execute(&mut *tx).await?;
                sqlx::query("INSERT INTO jobs_fts (job_id, title, company, description) VALUES (?, ?, ?, ?)").bind(&id).bind(&j.title).bind(company).bind(&j.description).execute(&mut *tx).await?;
            }
        }
    }
    if !unchanged.is_empty() {
        sqlx::query("UPDATE jobs SET last_seen = ?, closed = 0 WHERE id IN (SELECT value FROM json_each(?))").bind(&now).bind(serde_json::to_string(&unchanged)?).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok((jobs.len() as i64, new))
}

/// Downloads full descriptions, but only for jobs the cheap filters say could be a match.
pub async fn fetch_details(db: &Db, http: &reqwest::Client, on: &(dyn Fn(String) + Send + Sync)) -> Result<i64> {
    let st = settings(db).await?;
    let profile = load_profile(db).await?.unwrap_or_default();
    let rows: Vec<(String, String, String, bool, String, String, String)> = sqlx::query_as(
        // Jobs found on the new-grad list or from a link have no company record: they are read from their own URL.
        "SELECT j.id, j.title, j.location, j.remote, COALESCE(c.ats, 'newgrad'), COALESCE(c.slug, ''), j.url FROM jobs j LEFT JOIN companies c ON c.id = j.company_id WHERE j.closed = 0 AND j.state != 'hidden' AND (j.detail = 0 OR (j.excluded = 0 AND j.dup_of IS NULL AND length(j.description) < 200)) ORDER BY j.excluded, j.local_score DESC",
    ).fetch_all(db).await?;
    let wanted: Vec<_> = {
        let m = matching::Matcher::new(&profile, &st.prefs);
        rows.into_iter().filter(|r| m.worth_details(&r.1, &r.2, r.3)).take(DETAILS_PER_SCAN).collect()
    };
    if wanted.is_empty() {
        return Ok(0);
    }
    let total = wanted.len();
    let sem = Arc::new(Semaphore::new(6));
    let mut set = tokio::task::JoinSet::new();
    for (id, _, _, _, ats, slug, url) in wanted {
        let (http, sem) = (http.clone(), sem.clone());
        set.spawn(async move {
            let _p = sem.acquire().await;
            let ext = id.splitn(3, ':').nth(2).unwrap_or("").to_string();
            let r = sources::fetch_detail(&http, &ats, &slug, &ext, &url).await;
            (id, r)
        });
    }
    let mut done = 0i64;
    while let Some(Ok((id, r))) = set.join_next().await {
        match r {
            Ok(desc) => {
                let v = matching::visa(&desc);
                let sponsor = if v.no_sponsor || v.citizens_only { Some(0) } else if v.sponsors { Some(1) } else { None };
                let (title, company): (String, String) = sqlx::query_as("SELECT title, company FROM jobs WHERE id = ?").bind(&id).fetch_one(db).await?;
                let (min, max, cur) = sources::salary_from_text(&desc);
                sqlx::query("UPDATE jobs SET description = ?, detail = 1, years_min = ?, sponsor = ?, salary_min = COALESCE(salary_min, ?), salary_max = COALESCE(salary_max, ?), currency = COALESCE(currency, ?), score_key = NULL WHERE id = ?")
                    .bind(&desc).bind(normalize::years_required(&desc)).bind(sponsor).bind(min).bind(max).bind(cur).bind(&id).execute(db).await?;
                sqlx::query("DELETE FROM jobs_fts WHERE job_id = ?").bind(&id).execute(db).await?;
                sqlx::query("INSERT INTO jobs_fts (job_id, title, company, description) VALUES (?, ?, ?, ?)").bind(&id).bind(&title).bind(&company).bind(&desc).execute(db).await?;
            }
            // The posting is gone.
            Err(FetchError::NotFound) => {
                sqlx::query("UPDATE jobs SET closed = 1 WHERE id = ? AND state NOT IN ('saved', 'applied')").bind(&id).execute(db).await?;
            }
            Err(FetchError::Other(e)) => tracing::warn!("details for {id}: {e}"),
        }
        done += 1;
        if done % 10 == 0 {
            on(format!("Reading full postings for likely matches: {done} of {total}"));
        }
    }
    Ok(done)
}

/// Scores jobs locally. Only jobs that are new or changed are scored, unless the profile or preferences changed,
/// then all of them. Then removes duplicates and rebuilds the shortlist. Pure local work, no AI.
pub async fn rescore(db: &Db) -> Result<i64> {
    let st = settings(db).await?;
    let profile = load_profile(db).await?.unwrap_or_default();
    let key = matching::score_key(&profile, &st.prefs);
    type Row = (String, String, String, bool, String, Option<f64>, Option<f64>, String, String);
    let rows: Vec<Row> = sqlx::query_as::<_, (String, String, String, bool, String, Option<f64>, Option<f64>, String, String, String)>("SELECT id, title, location, remote, description, salary_min, salary_max, COALESCE(posted_at, first_seen), company, url FROM jobs WHERE closed = 0 AND (score_key IS NULL OR score_key != ?)")
        .bind(&key).fetch_all(db).await?.into_iter().map(|(id, t, loc, r, d, a, b, p, c, url)| {
            // A listing with no real place ("2 Locations"): the place its link names.
            let loc = if loc.trim().is_empty() || normalize::vague_location(&loc) { normalize::location_from_url(&url).unwrap_or(loc) } else { loc };
            (id, t, loc, r, d, a, b, p, c)
        }).collect();
    // Companies that say in any posting that they sponsor visas.
    let sponsors: std::collections::HashSet<String> = sqlx::query_scalar::<_, String>("SELECT DISTINCT lower(company) FROM jobs WHERE sponsor = 1").fetch_all(db).await?.into_iter().collect();
    let prefs = st.prefs.clone();
    let scored = tokio::task::spawn_blocking(move || {
        let m = matching::Matcher::new(&profile, &prefs);
        rows.iter().map(|(id, title, location, remote, description, salary_min, salary_max, posted, company)| {
            let f = matching::facts(title, location, description);
            let s = m.score(&JobLite { title, location, remote: *remote, description, salary_min: *salary_min, salary_max: *salary_max, posted: Some(posted), company_sponsors: sponsors.contains(&company.to_lowercase()).then_some(true) }, &f);
            (id.clone(), s, f, normalize::dedup_key(company, title))
        }).collect::<Vec<_>>()
    }).await.map_err(|_| crate::error::msg("Scoring failed"))?;
    // Short transactions (500 rows), so a scan saving boards at the same time is never locked out for long.
    for chunk in scored.chunks(500) {
        let mut tx = db.begin().await?;
        for (id, s, f, dk) in chunk {
            sqlx::query("UPDATE jobs SET local_score = ?, excluded = ?, reject = ?, score_key = ?, countries = ?, level = ?, years_min = ?, sponsor = ?, dedup_key = ? WHERE id = ?")
                .bind(s.score).bind(s.excluded).bind(&s.reject).bind(&key).bind(f.place.as_codes()).bind(f.level.map(|l| l.name())).bind(f.years).bind(f.sponsor.map(|b| b as i64)).bind(dk).bind(id)
                .execute(&mut *tx).await?;
        }
        tx.commit().await?;
    }
    let dups = rank::dedup(db).await?;
    let short = rank::shortlist(db, st.prefs.min_match.max(1) as f64, rank::result_count(&st.prefs)).await?;
    tracing::info!(scored = scored.len(), dups, shortlisted = short, "rescored");
    Ok(short)
}

/// Asks the AI to judge only what could change the shortlist. Returns (jobs judged, requests made).
pub async fn ai_rerank(db: &Db, http: &reqwest::Client, limit: i64, on: &(dyn Fn(String) + Send + Sync)) -> Result<(i64, i64)> {
    let key = match ai::key_async().await {
        Ok(k) => k,
        Err(crate::error::AppError::NoKey) => return Ok((0, 0)),
        Err(e) => {
            // Usually macOS asking whether this new build may read the key: the prompt waits on screen.
            db::log(db, "ai", format!("Couldn't read your AI key, so the AI didn't check matches: {e}. If macOS shows a keychain prompt for Career Agent, choose Always Allow.")).await;
            return Err(crate::error::msg("Couldn't read your AI key from the keychain. If macOS asks, choose Always Allow, then press Find jobs now."));
        }
    };
    let st = settings(db).await?;
    let Some(profile) = load_profile(db).await? else { return Ok((0, 0)) };
    let ai = Ai { db, http, cfg: st.ai.clone(), key };
    let out = rank::run(db, &ai, &profile, &st.prefs, limit, on).await?;
    rank::shortlist(db, st.prefs.min_match.max(1) as f64, rank::result_count(&st.prefs)).await?;
    Ok((out.ranked, out.calls))
}

/// Finds job boards linked from Hacker News posts that the user doesn't watch yet, checks that each one exists and
/// has open jobs, and keeps them as suggestions. Returns how many suggestions are waiting.
pub async fn discover(db: &Db, http: &reqwest::Client, since: &str) -> Result<i64> {
    // Newest postings first, so the boards that are hiring right now are checked first.
    let rows: Vec<(String, String, String, String)> = sqlx::query_as("SELECT company, url, description, source FROM jobs WHERE source IN ('hn', 'newgrad') AND closed = 0 AND last_seen >= ? ORDER BY COALESCE(posted_at, first_seen) DESC").bind(since).fetch_all(db).await?;
    static URL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"https?://[^\s<>\x22')]+").unwrap());
    let mut candidates: Vec<(String, String, String, &'static str)> = vec![];
    for (company, url, desc, source) in &rows {
        let label = if source == "newgrad" { "New-grad list" } else { "Hacker News" };
        for u in std::iter::once(url.as_str()).chain(URL.find_iter(desc).map(|m| m.as_str())) {
            if let Some((ats, slug)) = sources::detect_opt(u) {
                if !candidates.iter().any(|c| c.0 == ats && c.1.eq_ignore_ascii_case(&slug)) {
                    candidates.push((ats, slug, company.clone(), label));
                }
            }
        }
    }
    let mut checked = 0;
    for (ats, slug, name, label) in candidates {
        let known: i64 = sqlx::query_scalar("SELECT (SELECT COUNT(*) FROM companies WHERE ats = ?1 AND lower(slug) = lower(?2)) + (SELECT COUNT(*) FROM discovered WHERE ats = ?1 AND lower(slug) = lower(?2))")
            .bind(&ats).bind(&slug).fetch_one(db).await?;
        if known > 0 || checked >= 40 {
            continue;
        }
        checked += 1;
        let (jobs, status) = match sources::fetch(http, &ats, &slug, &Cond::default(), &[]).await {
            Ok(Fetched::Jobs { jobs, .. }) if !jobs.is_empty() => (jobs.len() as i64, "new"),
            _ => (0, "invalid"),
        };
        let name = if name.trim().is_empty() { slug.clone() } else { name };
        sqlx::query("INSERT OR IGNORE INTO discovered (ats, slug, name, source, jobs, status, first_seen) VALUES (?, ?, ?, ?, ?, ?, ?)")
            .bind(&ats).bind(&slug).bind(&name).bind(label).bind(jobs).bind(status).bind(db::now()).execute(db).await?;
    }
    Ok(sqlx::query_scalar("SELECT COUNT(*) FROM discovered WHERE status = 'new'").fetch_one(db).await?)
}

#[derive(Debug, PartialEq)]
enum Close {
    /// Close jobs missing from this complete listing.
    Missing,
    /// A sudden drop (to zero, or to less than half): keep everything and look again next scan.
    Hold,
    /// A search, not a full listing: close only jobs not seen for weeks.
    Stale,
}

/// A board that suddenly lists nothing or far fewer jobs is far more often a glitch than a hiring freeze, so
/// jobs are kept for two scans before the drop is believed.
fn close_decision(complete: bool, n: i64, last_count: i64, empty_streak: i64) -> Close {
    if !complete {
        return Close::Stale;
    }
    let suspicious = (n == 0 && last_count > 0) || (last_count >= 20 && n * 2 < last_count);
    if suspicious && empty_streak < 2 { Close::Hold } else { Close::Missing }
}

/// What happened to one board, decided with safety first: a failed or suspicious fetch never closes jobs.
async fn check_company(db: &Db, http: &reqwest::Client, cid: i64, name: &str, ats: &str, slug: &str, roles: &[String], started: &str) -> (i64, i64, &'static str) {
    let now = db::now();
    let (etag, lm, last_count, empty_streak, fails): (Option<String>, Option<String>, i64, i64, i64) =
        sqlx::query_as("SELECT etag, last_modified, last_count, empty_streak, fail_count FROM companies WHERE id = ?").bind(cid).fetch_one(db).await.unwrap_or((None, None, 0, 0, 0));
    let close_missing = |db: Db, started: String| async move {
        let _ = sqlx::query("UPDATE jobs SET closed = 1 WHERE company_id = ? AND last_seen < ? AND closed = 0 AND state NOT IN ('saved', 'applied')").bind(cid).bind(started).execute(&db).await;
    };
    match sources::fetch(http, ats, slug, &Cond { etag, last_modified: lm }, roles).await {
        Ok(Fetched::NotModified) => {
            let _ = sqlx::query("UPDATE jobs SET last_seen = ? WHERE company_id = ? AND closed = 0").bind(&now).bind(cid).execute(db).await;
            let _ = sqlx::query("UPDATE companies SET status = 'ok', last_checked = ?, fail_count = 0 WHERE id = ?").bind(&now).bind(cid).execute(db).await;
            (last_count, 0, "unchanged")
        }
        Ok(Fetched::Jobs { jobs, etag, last_modified, complete }) => {
            let (found, new) = match store_jobs(db, cid, name, ats, &jobs).await {
                Ok(r) => r,
                Err(e) => {
                    // Nothing was saved, so nothing may be closed.
                    tracing::warn!("{name}: saving failed: {e}");
                    let _ = sqlx::query("UPDATE companies SET status = 'error', last_checked = ? WHERE id = ?").bind(&now).bind(cid).execute(db).await;
                    db::log(db, "scan", format!("Couldn't save {name}'s jobs: {e}. Its jobs were kept as they were.")).await;
                    return (0, 0, "error");
                }
            };
            let n = jobs.len() as i64;
            let d = close_decision(complete, n, last_count, empty_streak);
            let (new_count, streak) = match d {
                Close::Stale => {
                    let stale = (chrono::Utc::now() - chrono::Duration::days(SEARCH_STALE_DAYS)).to_rfc3339();
                    let _ = sqlx::query("UPDATE jobs SET closed = 1 WHERE company_id = ? AND last_seen < ? AND closed = 0 AND state NOT IN ('saved', 'applied')").bind(cid).bind(stale).execute(db).await;
                    (n, 0)
                }
                Close::Hold => {
                    db::log(db, "scan", format!("{name}'s board listed {n} jobs (usually {last_count}). Kept its jobs and will check again next scan.")).await;
                    (last_count, empty_streak + 1)
                }
                Close::Missing => {
                    close_missing(db.clone(), started.to_string()).await;
                    (n, 0)
                }
            };
            let suspicious = d == Close::Hold;
            let _ = sqlx::query("UPDATE companies SET status = 'ok', last_checked = ?, fail_count = 0, etag = ?, last_modified = ?, last_count = ?, empty_streak = ? WHERE id = ?")
                .bind(&now).bind(etag).bind(last_modified).bind(new_count).bind(streak).bind(cid).execute(db).await;
            (found, new, if suspicious && streak > 0 { "suspect" } else { "ok" })
        }
        Err(FetchError::NotFound) => {
            // Turned off only after three scans in a row can't find it.
            let fails = fails + 1;
            if fails >= 3 {
                let _ = sqlx::query("UPDATE companies SET status = 'not_found', enabled = 0, fail_count = ?, last_checked = ? WHERE id = ?").bind(fails).bind(&now).bind(cid).execute(db).await;
                db::log(db, "scan", format!("{name}'s job board wasn't found three scans in a row, so it was turned off.")).await;
                (0, 0, "not_found")
            } else {
                let _ = sqlx::query("UPDATE companies SET status = 'error', fail_count = ?, last_checked = ? WHERE id = ?").bind(fails).bind(&now).bind(cid).execute(db).await;
                (0, 0, "error")
            }
        }
        Err(FetchError::Other(e)) => {
            tracing::warn!("{name}: {e}");
            let _ = sqlx::query("UPDATE companies SET status = 'error', fail_count = fail_count + 1, last_checked = ? WHERE id = ?").bind(&now).bind(cid).execute(db).await;
            (0, 0, "error")
        }
    }
}

pub async fn run(db: &Db, http: &reqwest::Client, on: Arc<dyn Fn(ScanProgress) + Send + Sync>) -> Result<ScanProgress> {
    let started = db::now();
    let id = sqlx::query("INSERT INTO scans (started_at) VALUES (?)").bind(&started).execute(db).await?.last_insert_rowid();
    let st0 = settings(db).await?;
    // Only the kinds of sources this search covers.
    let kinds = if st0.prefs.sources.is_empty() { vec!["boards".to_string(), "workday".into(), "hn".into()] } else { st0.prefs.sources.clone() };
    let companies: Vec<(i64, String, String, String)> = sqlx::query_as("SELECT id, name, ats, slug FROM companies WHERE enabled = 1").fetch_all(db).await?
        .into_iter().filter(|c: &(i64, String, String, String)| {
            let kind = match c.2.as_str() { "workday" => "workday", "hn" => "hn", _ => "boards" }; // "newgrad" lists career-page postings
            kinds.iter().any(|k| k == kind)
        }).collect();
    let roles = Arc::new(st0.prefs.roles.clone());
    let state = Arc::new(Mutex::new(ScanProgress { scan_id: id, running: true, companies_total: companies.len() as i64, started_at: started.clone(), message: "Checking company career pages".into(), phase: "checking".into(), ..Default::default() }));
    on(state.lock().await.clone());

    // At most 6 requests overall and 3 to any one job system at a time.
    let sem = Arc::new(Semaphore::new(6));
    let mut per_ats: HashMap<String, Arc<Semaphore>> = HashMap::new();
    let mut set = tokio::task::JoinSet::new();
    for (cid, name, ats, slug) in companies {
        let host = per_ats.entry(ats.clone()).or_insert_with(|| Arc::new(Semaphore::new(3))).clone();
        let (db, http, sem, state, on, started, roles) = (db.clone(), http.clone(), sem.clone(), state.clone(), on.clone(), started.clone(), roles.clone());
        set.spawn(async move {
            let _h = host.acquire().await;
            let _p = sem.acquire().await;
            let (found, new, status) = check_company(&db, &http, cid, &name, &ats, &slug, &roles, &started).await;
            let mut s = state.lock().await;
            s.companies_checked += 1;
            s.current = name.clone();
            s.recent.insert(0, ScanItem { company: name.clone(), source: ats.clone(), found, new, status: status.into() });
            s.recent.truncate(40);
            s.jobs_found += found;
            s.new_jobs += new;
            on(s.clone());
        });
    }
    while set.join_next().await.is_some() {}

    let set_phase = |phase: &str, msg: &str| {
        let (state, on, phase, msg) = (state.clone(), on.clone(), phase.to_string(), msg.to_string());
        async move {
            let mut s = state.lock().await;
            s.phase = phase;
            s.message = msg;
            on(s.clone());
        }
    };
    let on_msg = {
        let (state, on) = (state.clone(), on.clone());
        move |m: String| {
            if let Ok(mut s) = state.try_lock() {
                s.message = m;
                on(s.clone());
            }
        }
    };

    set_phase("discovering", "Looking for new companies in hiring posts").await;
    match discover(db, http, &started).await {
        Ok(n) => state.lock().await.discovered = n,
        Err(e) => tracing::warn!("discovery failed: {e}"),
    }

    set_phase("details", "Reading full postings for likely matches").await;
    match fetch_details(db, http, &on_msg).await {
        Ok(n) => state.lock().await.read = n,
        Err(e) => tracing::warn!("details failed: {e}"),
    }

    set_phase("matching", "Matching jobs to your profile").await;
    let matched = rescore(db).await?;
    {
        let considered: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE closed = 0 AND state != 'applied'").fetch_one(db).await?;
        let fit: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE closed = 0 AND excluded = 0 AND dup_of IS NULL AND state = 'new'").fetch_one(db).await?;
        let mut s = state.lock().await;
        s.matched = matched;
        s.considered = considered;
        s.fit = fit;
        on(s.clone());
    }

    let ranked = if st0.prefs.use_ai {
        set_phase("ranking", "AI is checking the best matches").await;
        ai_rerank(db, http, AI_PER_SCAN, &on_msg).await
    } else {
        Ok((0, 0))
    };
    let (ai_jobs, ai_calls) = *ranked.as_ref().unwrap_or(&(0, 0));
    if let Err(e) = crate::roles::rebuild(db).await {
        tracing::warn!("role names: {e}");
    }
    let shortlisted: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE shortlist IS NOT NULL").fetch_one(db).await?;
    let strong: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE shortlist IS NOT NULL AND final_score >= ?").bind(STRONG).fetch_one(db).await?;
    let dups: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE closed = 0 AND dup_of IS NOT NULL").fetch_one(db).await?;
    let mut s = state.lock().await.clone();
    s.matched = shortlisted;
    s.ai_checked = ai_jobs;
    s.strong = strong;
    s.running = false;
    s.finished_at = Some(db::now());
    s.message = "Scan finished".into();
    s.phase = "done".into();
    if let Err(e) = &ranked {
        s.error = Some(e.to_string());
    }
    sqlx::query("UPDATE scans SET finished_at = ?, companies_total = ?, companies_checked = ?, jobs_found = ?, new_jobs = ?, matched = ?, strong = ?, error = ?, ai_calls = ?, ai_jobs = ?, duplicates = ?, shortlisted = ? WHERE id = ?")
        .bind(&s.finished_at).bind(s.companies_total).bind(s.companies_checked).bind(s.jobs_found).bind(s.new_jobs).bind(s.matched).bind(s.strong).bind(&s.error)
        .bind(ai_calls).bind(ai_jobs).bind(dups).bind(shortlisted).bind(id)
        .execute(db).await?;
    let ai_note = match &ranked {
        Err(e) => format!(" The AI step didn't run: {e}"),
        Ok((0, 0)) if !st0.prefs.use_ai => " AI check was off for this search.".to_string(),
        Ok((0, 0)) => " The AI had nothing new to check.".to_string(),
        Ok((j, c)) => format!(" AI checked {j} jobs in {c} requests."),
    };
    db::log(db, "scan", format!("Checked {} companies, {} new jobs. Top {} picked ({} strong); {} duplicates merged.{ai_note}", s.companies_checked, s.new_jobs, shortlisted, s.strong, dups)).await;
    on(s.clone());
    Ok(s)
}

/// How long to wait between scans for a frequency setting, in seconds. None means manual only.
pub fn interval_secs(freq: &str) -> Option<i64> {
    Some(match freq {
        "1h" => 3600,
        "3h" => 3 * 3600,
        "6h" => 6 * 3600,
        "2d" => 12 * 3600,
        "1d" => 24 * 3600,
        _ => return None,
    })
}

pub fn in_quiet_hours(hour: u8, start: u8, end: u8) -> bool {
    if start == end {
        false
    } else if start < end {
        hour >= start && hour < end
    } else {
        hour >= start || hour < end
    }
}

/// Decides if a scan is due. Spreads scans by up to ±10 minutes so they don't fire on the hour.
pub fn scan_due(now: chrono::DateTime<chrono::Local>, last_finished: Option<chrono::DateTime<chrono::Utc>>, last_id: i64, st: &Settings) -> bool {
    use chrono::Timelike;
    if st.agent.paused || !st.setup_complete {
        return false;
    }
    let Some(every) = interval_secs(&st.agent.frequency) else { return false };
    if in_quiet_hours(now.hour() as u8, st.agent.quiet_start, st.agent.quiet_end) {
        return false;
    }
    let Some(last) = last_finished else { return true };
    let jitter = (last_id * 7919).rem_euclid(1200) - 600;
    (now.with_timezone(&chrono::Utc) - last).num_seconds() >= every + jitter
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn boards_that_list_a_job_twice_still_save() {
        let db = crate::db::open_memory().await.unwrap();
        sqlx::query("INSERT INTO companies (id, name, ats, slug) VALUES (101, 'Acme', 'ashby', 'acme')").execute(&db).await.unwrap();
        let j = RawJob { ext_id: "1".into(), title: "Software Engineer".into(), location: "Remote - US".into(), url: "https://x/1".into(), description: "Python".into(), ..Default::default() };
        let (_, new) = store_jobs(&db, 101, "Acme", "ashby", &[j.clone(), j]).await.unwrap();
        assert_eq!(new, 1);
    }

    #[test]
    fn closing_is_safe() {
        assert_eq!(close_decision(true, 120, 118, 0), Close::Missing);
        assert_eq!(close_decision(true, 0, 300, 0), Close::Hold);
        assert_eq!(close_decision(true, 0, 300, 1), Close::Hold);
        assert_eq!(close_decision(true, 0, 300, 2), Close::Missing);
        assert_eq!(close_decision(true, 100, 300, 0), Close::Hold);
        assert_eq!(close_decision(true, 3, 4, 0), Close::Missing);
        assert_eq!(close_decision(true, 0, 0, 0), Close::Missing);
        assert_eq!(close_decision(false, 5, 40, 0), Close::Stale);
    }

    #[tokio::test]
    async fn saved_and_applied_jobs_never_close() {
        let db = crate::db::open_memory().await.unwrap();
        sqlx::query("INSERT INTO companies (id, name, ats, slug) VALUES (101, 'Acme', 'lever', 'acme')").execute(&db).await.unwrap();
        let mk = |i: &str| RawJob { ext_id: i.into(), title: "Software Engineer".into(), location: "Remote - US".into(), url: format!("https://x/{i}"), description: "Python".into(), ..Default::default() };
        store_jobs(&db, 101, "Acme", "lever", &[mk("1"), mk("2"), mk("3")]).await.unwrap();
        sqlx::query("UPDATE jobs SET state = 'saved' WHERE id = 'lever:101:1'").execute(&db).await.unwrap();
        sqlx::query("UPDATE jobs SET state = 'applied' WHERE id = 'lever:101:2'").execute(&db).await.unwrap();
        let later = (chrono::Utc::now() + chrono::Duration::seconds(5)).to_rfc3339();
        sqlx::query("UPDATE jobs SET closed = 1 WHERE company_id = ? AND last_seen < ? AND closed = 0 AND state NOT IN ('saved', 'applied')").bind(101).bind(&later).execute(&db).await.unwrap();
        let open: Vec<(String,)> = sqlx::query_as("SELECT id FROM jobs WHERE closed = 0 ORDER BY id").fetch_all(&db).await.unwrap();
        assert_eq!(open, vec![("lever:101:1".to_string(),), ("lever:101:2".to_string(),)]);
    }

    #[test]
    fn quiet_hours_wrap_midnight() {
        assert!(in_quiet_hours(23, 22, 8));
        assert!(in_quiet_hours(3, 22, 8));
        assert!(!in_quiet_hours(12, 22, 8));
        assert!(in_quiet_hours(13, 12, 14));
    }

    #[test]
    fn due_logic() {
        use chrono::TimeZone;
        let mut st = Settings { setup_complete: true, ..Default::default() };
        st.agent.quiet_start = 0;
        st.agent.quiet_end = 0;
        let now = chrono::Local.with_ymd_and_hms(2026, 1, 5, 12, 0, 0).unwrap();
        assert!(scan_due(now, None, 0, &st));
        let recent = now.with_timezone(&chrono::Utc) - chrono::Duration::minutes(30);
        assert!(!scan_due(now, Some(recent), 1, &st));
        let old = now.with_timezone(&chrono::Utc) - chrono::Duration::hours(4);
        assert!(scan_due(now, Some(old), 1, &st));
        st.agent.frequency = "manual".into();
        assert!(!scan_due(now, Some(old), 1, &st));
    }

    #[tokio::test]
    async fn store_and_close_jobs() {
        let db = crate::db::open_memory().await.unwrap();
        sqlx::query("INSERT INTO companies (id, name, ats, slug) VALUES (101, 'Acme', 'lever', 'acme')").execute(&db).await.unwrap();
        let job = RawJob { ext_id: "1".into(), title: "Frontend Engineer".into(), location: "Remote".into(), remote: true, url: "https://x".into(), description: "React".into(), ..Default::default() };
        assert_eq!(store_jobs(&db, 101, "Acme", "lever", &[job.clone()]).await.unwrap(), (1, 1));
        assert_eq!(store_jobs(&db, 101, "Acme", "lever", &[job]).await.unwrap(), (1, 0));
        let hits: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs_fts WHERE jobs_fts MATCH 'react'").fetch_one(&db).await.unwrap();
        assert_eq!(hits, 1);
        let matched = rescore(&db).await.unwrap();
        assert!(matched >= 0);
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;
    #[tokio::test]
    async fn search_finds_matched_jobs() {
        let db = crate::db::open_memory().await.unwrap();
        sqlx::query("INSERT INTO companies (id, name, ats, slug) VALUES (101, 'Twilio', 'greenhouse', 'twilio')").execute(&db).await.unwrap();
        let job = RawJob { ext_id: "9".into(), title: "Software Engineer (L2)".into(), location: "Remote - US".into(), remote: true, url: "https://x".into(), description: "We use Python and Spring Boot".into(), ..Default::default() };
        store_jobs(&db, 101, "Twilio", "greenhouse", &[job]).await.unwrap();
        sqlx::query("UPDATE jobs SET local_score = 90").execute(&db).await.unwrap();
        let sql = "SELECT id FROM jobs WHERE closed = 0 AND state = 'new' AND excluded = 0 AND COALESCE(ai_score, local_score) >= 50 AND id IN (SELECT job_id FROM jobs_fts WHERE jobs_fts MATCH ?) LIMIT ?";
        let rows: Vec<(String,)> = sqlx::query_as(sql).bind("\"python\"*").bind(400i64).fetch_all(&db).await.unwrap();
        assert_eq!(rows.len(), 1, "search returned nothing");
    }
}
