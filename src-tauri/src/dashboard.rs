//! The Today dashboard: how the job search is going, from the applications and their timelines on this computer.
//! Days are the user's local days.
use crate::commands::AppState;
use crate::db::Db;
use crate::error::Result;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use tauri::State;

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Bucket {
    pub label: String,
    pub start: String,
    pub count: i64,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Named {
    pub name: String,
    pub count: i64,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Recent {
    pub at: String,
    pub kind: String,
    pub title: String,
    pub company: String,
    pub job_title: String,
    pub job_id: String,
    pub source: String,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub range: String,
    pub source: String,
    /// Always today and the last 7 days, whatever the filters.
    pub today: i64,
    pub week: i64,
    /// Days in a row, ending today (or yesterday), with at least one application.
    pub streak: i64,
    pub applied: i64,
    /// The same length of time just before the range (None for "all").
    pub previous: Option<i64>,
    pub replied: i64,
    pub interviews: i64,
    pub offers: i64,
    pub rejected: i64,
    pub series: Vec<Bucket>,
    pub statuses: Vec<Named>,
    pub sources: Vec<Named>,
    pub companies: Vec<Named>,
    pub recent: Vec<Recent>,
    pub drafts: i64,
    pub drafts_need_you: i64,
    pub drafts_review: i64,
}

#[derive(sqlx::FromRow)]
struct AppRow {
    status: String,
    source: String,
    company: String,
    applied_at: String,
    reached_interview: bool,
    reached_offer: bool,
}

fn local(ts: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(ts).ok().map(|d| d.with_timezone(&Local))
}

fn midnight(d: NaiveDate) -> DateTime<Local> {
    Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).earliest().unwrap_or_else(|| Local.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap()))
}

/// Range start (inclusive) for a filter, as a local date. None means everything.
pub fn range_start(range: &str, today: NaiveDate) -> Option<NaiveDate> {
    match range {
        "today" => Some(today),
        "7d" => Some(today - Duration::days(6)),
        "30d" => Some(today - Duration::days(29)),
        "90d" => Some(today - Duration::days(89)),
        _ => None,
    }
}

/// Buckets for the chart: one per day up to a month, then one per week.
pub fn buckets(range: &str, today: NaiveDate, first: Option<NaiveDate>, dates: &[NaiveDate]) -> Vec<Bucket> {
    let start = match range_start(range, today) {
        Some(_) if range == "today" => today - Duration::days(6),
        Some(s) => s,
        None => first.unwrap_or(today).min(today),
    };
    let days = (today - start).num_days() + 1;
    let mut out = vec![];
    if days <= 31 {
        let mut counts: BTreeMap<NaiveDate, i64> = BTreeMap::new();
        for d in dates {
            *counts.entry(*d).or_default() += 1;
        }
        for i in 0..days {
            let d = start + Duration::days(i);
            let label = if days <= 7 { d.format("%a").to_string() } else { d.format("%-d").to_string() };
            out.push(Bucket { label, start: d.to_string(), count: counts.get(&d).copied().unwrap_or(0) });
        }
    } else {
        // Weeks starting Monday, at most 26 of them (the most recent).
        let monday = |d: NaiveDate| d - Duration::days(d.weekday().num_days_from_monday() as i64);
        let mut w = monday(start).max(monday(today) - Duration::weeks(25));
        let mut counts: BTreeMap<NaiveDate, i64> = BTreeMap::new();
        for d in dates {
            *counts.entry(monday(*d)).or_default() += 1;
        }
        while w <= today {
            out.push(Bucket { label: w.format("%b %-d").to_string(), start: w.to_string(), count: counts.get(&w).copied().unwrap_or(0) });
            w += Duration::weeks(1);
        }
    }
    out
}

pub fn streak(today: NaiveDate, dates: &[NaiveDate]) -> i64 {
    let set: std::collections::HashSet<NaiveDate> = dates.iter().copied().collect();
    let mut d = if set.contains(&today) { today } else { today - Duration::days(1) };
    let mut n = 0;
    while set.contains(&d) {
        n += 1;
        d -= Duration::days(1);
    }
    n
}

pub async fn build(db: &Db, range: &str, source: &str) -> Result<Dashboard> {
    let rows: Vec<AppRow> = sqlx::query_as(
        "SELECT a.status, a.source, j.company,
           COALESCE((SELECT MIN(e.at) FROM app_events e WHERE e.application_id = a.id AND e.kind = 'applied'), a.created_at) AS applied_at,
           (a.status IN ('interviewing', 'offer') OR EXISTS (SELECT 1 FROM app_events e WHERE e.application_id = a.id AND e.kind IN ('interviewing', 'offer'))) AS reached_interview,
           (a.status = 'offer' OR EXISTS (SELECT 1 FROM app_events e WHERE e.application_id = a.id AND e.kind = 'offer')) AS reached_offer
         FROM applications a JOIN jobs j ON j.id = a.job_id",
    ).fetch_all(db).await?;
    let today = Local::now().date_naive();
    let start = range_start(range, today);
    let src_ok = |s: &str| source == "all" || s == source;

    let all_dates: Vec<NaiveDate> = rows.iter().filter_map(|r| local(&r.applied_at)).map(|d| d.date_naive()).collect();
    let mut d = Dashboard { range: range.into(), source: source.into(), ..Default::default() };
    d.today = all_dates.iter().filter(|x| **x == today).count() as i64;
    d.week = all_dates.iter().filter(|x| **x > today - Duration::days(7)).count() as i64;
    d.streak = streak(today, &all_dates);

    let mut in_range_dates = vec![];
    let mut statuses: HashMap<String, i64> = HashMap::new();
    let mut sources: HashMap<String, i64> = HashMap::new();
    let mut companies: HashMap<String, i64> = HashMap::new();
    let mut prev = 0;
    let span = start.map(|s| (today - s).num_days() + 1);
    for r in &rows {
        let Some(at) = local(&r.applied_at).map(|x| x.date_naive()) else { continue };
        if !src_ok(&r.source) {
            continue;
        }
        if let (Some(s), Some(n)) = (start, span) {
            if at < s {
                if at >= s - Duration::days(n) {
                    prev += 1;
                }
                continue;
            }
        }
        in_range_dates.push(at);
        d.applied += 1;
        if !matches!(r.status.as_str(), "applied" | "withdrawn") {
            d.replied += 1;
        }
        if r.reached_interview {
            d.interviews += 1;
        }
        if r.reached_offer {
            d.offers += 1;
        }
        if r.status == "rejected" {
            d.rejected += 1;
        }
        *statuses.entry(r.status.clone()).or_default() += 1;
        *sources.entry(r.source.clone()).or_default() += 1;
        *companies.entry(r.company.clone()).or_default() += 1;
    }
    d.previous = start.map(|_| prev);
    let first = in_range_dates.iter().min().copied();
    d.series = buckets(range, today, first, &in_range_dates);
    let sorted = |m: HashMap<String, i64>, n: usize| {
        let mut v: Vec<Named> = m.into_iter().map(|(name, count)| Named { name, count }).collect();
        v.sort_by(|a, b| b.count.cmp(&a.count).then(a.name.cmp(&b.name)));
        v.truncate(n);
        v
    };
    d.statuses = sorted(statuses, 10);
    d.sources = sorted(sources, 5);
    d.companies = sorted(companies, 6);

    let since = start.map(|s| midnight(s).with_timezone(&chrono::Utc).to_rfc3339()).unwrap_or_default();
    d.recent = sqlx::query_as::<_, (String, String, String, String, String, String, String)>(
        "SELECT e.at, e.kind, e.title, j.company, j.title, j.id, e.source FROM app_events e JOIN applications a ON a.id = e.application_id JOIN jobs j ON j.id = a.job_id
         WHERE e.at >= ? AND (? = 'all' OR a.source = ?) ORDER BY e.at DESC, e.id DESC LIMIT 40",
    ).bind(&since).bind(source).bind(source).fetch_all(db).await?
        .into_iter().map(|(at, kind, title, company, job_title, job_id, source)| Recent { at, kind, title, company, job_title, job_id, source }).collect();

    let (drafts, need, review): (i64, i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(status IN ('needs_input', 'needs_login', 'attention', 'blocked', 'stopped', 'waiting_form')), 0), COALESCE(SUM(status IN ('review', 'submitted_on_page')), 0) FROM apply_runs WHERE status != 'confirmed'",
    ).fetch_one(db).await?;
    d.drafts = drafts;
    d.drafts_need_you = need;
    d.drafts_review = review;
    Ok(d)
}

#[tauri::command]
pub async fn dashboard(st: State<'_, AppState>, range: Option<String>, source: Option<String>) -> Result<Dashboard> {
    let range = range.filter(|r| ["today", "7d", "30d", "90d", "all"].contains(&r.as_str())).unwrap_or_else(|| "7d".into());
    let source = source.filter(|s| ["all", "app", "email", "manual"].contains(&s.as_str())).unwrap_or_else(|| "all".into());
    build(&st.db, &range, &source).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedCounts {
    pub today: i64,
    pub week: i64,
}

/// The top bar's counts: applications sent today and in the last 7 days (local days).
#[tauri::command]
pub async fn applied_counts(st: State<'_, AppState>) -> Result<AppliedCounts> {
    let d = build(&st.db, "today", "all").await?;
    Ok(AppliedCounts { today: d.today, week: d.week })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_then_weekly_buckets_and_streaks() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let dates = vec![today, today, today - Duration::days(1), today - Duration::days(3)];
        let b = buckets("7d", today, None, &dates);
        assert_eq!(b.len(), 7);
        assert_eq!(b.last().unwrap().count, 2);
        assert_eq!(b.iter().map(|x| x.count).sum::<i64>(), 4);
        assert_eq!(buckets("today", today, None, &dates).len(), 7, "today still shows the week for context");
        let w = buckets("90d", today, None, &dates);
        assert!(w.len() >= 13 && w.len() <= 14);
        assert_eq!(w.iter().map(|x| x.count).sum::<i64>(), 4);
        assert_eq!(streak(today, &dates), 2);
        assert_eq!(streak(today, &[today - Duration::days(1), today - Duration::days(2)]), 2, "a streak survives until today ends");
        assert_eq!(streak(today, &[today - Duration::days(2)]), 0);
    }

    #[tokio::test]
    async fn applied_today_counts_and_undo() {
        let db = crate::db::open_memory().await.unwrap();
        let now = crate::db::now();
        sqlx::query("INSERT INTO jobs (id, company, title, url, source, first_seen, last_seen, content_hash, state) VALUES ('j1', 'Acme', 'Engineer', 'https://x', 'greenhouse', ?, ?, 'h', 'saved')").bind(&now).bind(&now).execute(&db).await.unwrap();
        crate::commands::mark_applied(&db, "j1", None).await.unwrap();
        let d = build(&db, "7d", "all").await.unwrap();
        assert_eq!((d.today, d.week, d.applied), (1, 1, 1));
        let j = &crate::commands::query_jobs(&db, "applied", None, 10).await.unwrap()[0];
        assert_eq!((j.app_status.as_deref(), j.can_undo), (Some("applied"), true), "the job's button shows Applied and offers Undo");
        crate::commands::undo_applied(&db, "j1").await.unwrap();
        let d = build(&db, "7d", "all").await.unwrap();
        assert_eq!((d.today, d.applied), (0, 0), "undo removes the application and its Applied event");
        let state: String = sqlx::query_scalar("SELECT state FROM jobs WHERE id = 'j1'").fetch_one(&db).await.unwrap();
        assert_eq!(state, "saved", "the job goes back to where it was");
        let j = &crate::commands::query_jobs(&db, "saved", None, 10).await.unwrap()[0];
        assert_eq!((j.app_status.as_deref(), j.can_undo), (None, false));
        assert!(crate::commands::undo_applied(&db, "j1").await.is_err(), "nothing left to undo");
    }
}
