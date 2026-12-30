//! Stage 2: the AI judges fit for the few jobs that could make the top 100, never more.
//!
//! Cost rules:
//! - Only canonical (non-duplicate), non-hidden jobs whose local score could put them in the shortlist are sent.
//! - A judgement is cached per job and per `rank_key` (the fit-relevant parts of the profile). Editing contact
//!   details or a typo doesn't invalidate it; a changed posting does.
//! - Jobs go in batches of 5 per request, 3 requests at a time, with a per-scan cap.
use crate::ai::Ai;
use crate::db::Db;
use crate::error::{AppError, Result};
use crate::matching;
use crate::model::{Preferences, Profile};
use crate::normalize;
use serde::Deserialize;

/// How many results a search returns.
pub fn result_count(prefs: &Preferences) -> i64 {
    if prefs.results == 0 { 50 } else { prefs.results.clamp(10, 100) as i64 }
}
const BATCH: usize = 5;
const PARALLEL: usize = 3;

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct Judged {
    id: String,
    score: i64,
    reasons: Vec<String>,
    gaps: Vec<String>,
    /// A hard blocker the local filters missed (e.g. "Requires an active security clearance").
    dealbreaker: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct Batch {
    results: Vec<Judged>,
}

pub struct Outcome {
    pub ranked: i64,
    pub calls: i64,
}

type Row = (String, String, String, String, String, Option<String>, Option<f64>, Option<i64>);

/// Ranks what's needed and returns how many jobs were judged and how many AI requests that took.
pub async fn run(db: &Db, ai: &Ai<'_>, profile: &Profile, prefs: &Preferences, max_jobs: i64, on: &(dyn Fn(String) + Send + Sync)) -> Result<Outcome> {
    let key = matching::rank_key(profile, prefs);
    // The pool: best local candidates that are canonical, visible and not yet judged for this profile.
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, title, company, location, description, level, years_min, sponsor FROM jobs
         WHERE closed = 0 AND excluded = 0 AND dup_of IS NULL AND state = 'new' AND id IN (
           SELECT id FROM jobs WHERE closed = 0 AND excluded = 0 AND dup_of IS NULL AND state = 'new' ORDER BY local_score DESC LIMIT ?)
         AND (ai_hash IS NULL OR ai_hash != ?)
         ORDER BY local_score DESC LIMIT ?",
    ).bind(result_count(prefs) * 7 / 5).bind(&key).bind(max_jobs).fetch_all(db).await?;
    tracing::info!(candidates = rows.len(), "ai ranking pool");
    if rows.is_empty() {
        return Ok(Outcome { ranked: 0, calls: 0 });
    }
    let brief = matching::candidate_brief(profile, prefs);
    let chunks: Vec<Vec<Row>> = rows.chunks(BATCH).map(|c| c.to_vec()).collect();
    let total = rows.len();
    let mut ranked = 0i64;
    let mut calls = 0i64;
    for group in chunks.chunks(PARALLEL) {
        on(format!("AI is checking the best matches: {} of {}", ranked.min(total as i64), total));
        let futs = group.iter().map(|batch| judge(ai, &brief, batch));
        let results = futures_util::future::join_all(futs).await;
        for (batch, res) in group.iter().zip(results) {
            calls += 1;
            match res {
                Ok(list) => {
                    for (id, ..) in batch {
                        let Some(j) = list.iter().find(|j| &j.id == id) else { continue };
                        let score = j.score.clamp(0, 100);
                        let reject = j.dealbreaker.as_ref().filter(|d| !d.trim().is_empty() && score < 50).cloned();
                        sqlx::query("UPDATE jobs SET ai_score = ?, ai_reasons = ?, ai_gaps = ?, ai_hash = ?, ai_reject = ? WHERE id = ?")
                            .bind(score)
                            .bind(serde_json::to_string(&j.reasons.iter().take(3).collect::<Vec<_>>())?)
                            .bind(serde_json::to_string(&j.gaps.iter().take(2).collect::<Vec<_>>())?)
                            .bind(&key)
                            .bind(&reject)
                            .bind(id)
                            .execute(db).await?;
                        ranked += 1;
                    }
                }
                Err(AppError::Limit) | Err(AppError::NoKey) => return Ok(Outcome { ranked, calls }),
                Err(e) => {
                    tracing::warn!("ai batch failed: {e}");
                    crate::db::log(db, "ai", format!("Couldn't rank {} jobs: {e}", batch.len())).await;
                }
            }
        }
    }
    Ok(Outcome { ranked, calls })
}

async fn judge(ai: &Ai<'_>, brief: &str, batch: &[Row]) -> Result<Vec<Judged>> {
    let jobs = batch.iter().map(|(id, title, company, location, desc, level, years, sponsor)| {
        let facts = [
            level.as_ref().map(|l| format!("level: {l}")),
            years.map(|y| format!("asks for {y}+ years")),
            sponsor.map(|s| if s == 1 { "says it sponsors visas".to_string() } else { "says it can't sponsor visas".to_string() }),
        ].into_iter().flatten().collect::<Vec<_>>().join("; ");
        format!("<job id=\"{id}\">\n{title} at {company} ({location}){}\n{}\n</job>", if facts.is_empty() { String::new() } else { format!("\nKnown: {facts}") }, normalize::requirements(desc, 1400))
    }).collect::<Vec<_>>().join("\n");
    let user = format!(
        "Candidate:\n{brief}\n\nJobs:\n{jobs}\n\nFor every job return {{\"results\": [{{\"id\": job id, \"score\": 0-100, \"reasons\": up to 3 short reasons it fits citing the candidate's real skills or background, \"gaps\": up to 2 short gaps, \"dealbreaker\": null or a short phrase if the candidate clearly can't be hired for it (e.g. needs clearance or citizenship they lack, far more experience, a different profession)}}]}}.\nScore honestly: 85+ only when the candidate would be a strong applicant today; consider level, years, skills, domain and work authorization."
    );
    let out: Batch = ai.chat_json("match", "You are a careful technical recruiter. Judge fit only from the facts given. Never invent experience.", &user, 380 * batch.len() as u32 + 200).await?;
    Ok(out.results)
}

/// The score a job is ranked by: the AI's judgement when there is one, else the local score held slightly below.
/// A job whose full posting couldn't be read was judged on its title alone, so it ranks below jobs that were
/// checked for years, visa and clearance rules, but still shows.
pub const UNREAD: usize = 200;
pub fn final_score(local: f64, ai: Option<f64>, desc_len: usize) -> f64 {
    let s = match ai {
        Some(a) => 0.7 * a + 0.3 * local,
        None => 0.9 * local,
    };
    if desc_len < UNREAD { s * 0.88 } else { s }
}

/// Final score and the top-100 shortlist. Pure database work, runs after every rescore and ranking.
/// The AI judgement dominates when present; an unjudged job is held slightly below its local score.
pub async fn shortlist(db: &Db, min_match: f64, size: i64) -> Result<i64> {
    let mut tx = db.begin().await?;
    // Same formula as `final_score`.
    sqlx::query("UPDATE jobs SET final_score = (CASE WHEN ai_score IS NOT NULL THEN 0.7 * ai_score + 0.3 * local_score ELSE 0.9 * local_score END) * (CASE WHEN length(description) < 200 THEN 0.88 ELSE 1.0 END) WHERE closed = 0").execute(&mut *tx).await?;
    sqlx::query("UPDATE jobs SET shortlist = NULL WHERE shortlist IS NOT NULL").execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE jobs SET shortlist = r.rn FROM (
           SELECT id, ROW_NUMBER() OVER (ORDER BY final_score DESC, first_seen DESC) AS rn FROM jobs
           WHERE closed = 0 AND excluded = 0 AND ai_reject IS NULL AND dup_of IS NULL AND state = 'new' AND final_score >= ?
         ) AS r WHERE jobs.id = r.id AND r.rn <= ?",
    ).bind(min_match).bind(size).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE shortlist IS NOT NULL").fetch_one(db).await?)
}

/// Which copies are the same job: the grouping key for one row. Same posting (by its own id in the URL) or else
/// same company and role.
pub fn group_key(_url: &str, dedup_key: &str) -> String {
    // Company + role. The same job is often posted several times on one board (a requisition per office, or the
    // same requisition on a company's three career sites), each with its own id; the user wants it once.
    dedup_key.to_string()
}

/// One posting per (company, role): the best-scoring copy stays, the others point at it.
pub async fn dedup(db: &Db) -> Result<i64> {
    let raw: Vec<(String, String, f64, String, String, String, String)> = sqlx::query_as(
        "SELECT id, dedup_key, local_score, source, first_seen, url, state FROM jobs WHERE closed = 0 AND dedup_key != ''",
    ).fetch_all(db).await?;
    // Same posting by its own id first (two titles for one posting), else same company and role. A copy you
    // applied to or saved is the one kept, so its status shows on the job you see.
    let mut rows: Vec<(String, String, f64, String, String)> = raw.into_iter().map(|(id, key, score, source, seen, url, state)| {
        let key = group_key(&url, &key);
        let rank = match state.as_str() { "applied" => 2.0e6, "saved" => 1.0e6, _ => 0.0 };
        (id, key, score + rank, source, seen)
    }).collect();
    rows.sort_by(|a, b| a.1.cmp(&b.1));
    let mut updates: Vec<(String, Option<String>, i64)> = vec![];
    let mut i = 0;
    let mut dups = 0;
    while i < rows.len() {
        let mut j = i;
        while j < rows.len() && rows[j].1 == rows[i].1 {
            j += 1;
        }
        let group = &rows[i..j];
        // Prefer the company's own board over Hacker News, then the higher score, then the newest.
        let best = group.iter().max_by(|a, b| {
            ((a.3 != "hn") as u8, a.2, &a.4).partial_cmp(&((b.3 != "hn") as u8, b.2, &b.4)).unwrap_or(std::cmp::Ordering::Equal)
        }).unwrap();
        for r in group {
            if r.0 == best.0 {
                updates.push((r.0.clone(), None, (group.len() - 1) as i64));
            } else {
                updates.push((r.0.clone(), Some(best.0.clone()), 0));
                dups += 1;
            }
        }
        i = j;
    }
    let mut tx = db.begin().await?;
    sqlx::query("UPDATE jobs SET dup_of = NULL, dup_count = 0 WHERE closed = 1").execute(&mut *tx).await?;
    for (id, dup_of, n) in &updates {
        sqlx::query("UPDATE jobs SET dup_of = ?, dup_count = ? WHERE id = ? AND (dup_of IS NOT ? OR dup_count != ?)").bind(dup_of).bind(n).bind(id).bind(dup_of).bind(n).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(dups)
}

/// Judges one job on demand (when the user opens a job the AI hasn't seen).
pub async fn one(db: &Db, ai: &Ai<'_>, profile: &Profile, prefs: &Preferences, id: &str) -> Result<()> {
    let row: Row = sqlx::query_as("SELECT id, title, company, location, description, level, years_min, sponsor FROM jobs WHERE id = ?").bind(id).fetch_one(db).await?;
    let list = judge(ai, &matching::candidate_brief(profile, prefs), std::slice::from_ref(&row)).await?;
    let j = list.into_iter().find(|j| j.id == id).or_else(|| None).ok_or_else(|| crate::error::msg("The AI didn't return a ranking. Try again."))?;
    let score = j.score.clamp(0, 100);
    let reject = j.dealbreaker.filter(|d| !d.trim().is_empty() && score < 50);
    sqlx::query("UPDATE jobs SET ai_score = ?, ai_reasons = ?, ai_gaps = ?, ai_hash = ?, ai_reject = ? WHERE id = ?")
        .bind(score).bind(serde_json::to_string(&j.reasons)?).bind(serde_json::to_string(&j.gaps)?).bind(matching::rank_key(profile, prefs)).bind(reject).bind(id)
        .execute(db).await?;
    shortlist(db, prefs.min_match.max(1) as f64, result_count(prefs)).await?;
    Ok(())
}
