//! Quick apply: a job from any link — pasted, dropped on the floating button, or the tab open in your browser —
//! becomes a job in Career Agent, opens in its browser and starts Auto-apply. Tracking then works as for any job.

use crate::commands::AppState;
use crate::db::{self, Db};
use crate::error::{msg, Result};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuickJob {
    pub job_id: String,
    pub company: String,
    pub title: String,
    pub url: String,
    /// The job was already in Career Agent (from a search or an earlier link).
    pub existing: bool,
    /// Its application status, if there is one ("applied", "interviewing", …).
    pub status: Option<String>,
}

/// What a posting page says about itself.
#[derive(Debug, Default, PartialEq)]
pub struct Posting {
    pub title: String,
    pub company: String,
    pub location: String,
    pub description: String,
    pub posted: Option<String>,
    pub remote: bool,
}

/// Tracking and referral parameters that make one posting look like several.
pub fn clean_url(raw: &str) -> Result<String> {
    let raw = raw.trim().trim_matches(|c| c == '<' || c == '>' || c == '"' || c == '\'');
    // "mailto:…", "file:…", "javascript:…": not a web page.
    if let Some((scheme, rest)) = raw.split_once(':') {
        let s = scheme.to_ascii_lowercase();
        if s.chars().all(|c| c.is_ascii_alphabetic()) && s != "http" && s != "https" && !rest.starts_with(|c: char| c.is_ascii_digit()) {
            return Err(msg("That doesn't look like a link to a job."));
        }
    }
    let with_scheme = if raw.starts_with("http://") || raw.starts_with("https://") { raw.to_string() } else { format!("https://{raw}") };
    let mut u = reqwest::Url::parse(&with_scheme).map_err(|_| msg("That doesn't look like a link to a job."))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().map(|h| !h.contains('.')).unwrap_or(true) {
        return Err(msg("That doesn't look like a link to a job."));
    }
    let keep: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| {
            let k = k.to_lowercase();
            !(k.starts_with("utm_") || ["gh_src", "source", "src", "ref", "referrer", "lever-source", "lever-origin", "trk", "trackingid", "refid", "fbclid", "gclid", "mc_cid", "mc_eid", "_hsenc", "_hsmi", "iis", "iisn"].contains(&k.as_str()))
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    u.set_fragment(None);
    if keep.is_empty() {
        u.set_query(None);
    } else {
        u.query_pairs_mut().clear().extend_pairs(keep.iter());
    }
    Ok(u.to_string())
}

static LD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?is)<script[^>]+type\s*=\s*["']application/ld\+json["'][^>]*>(.*?)</script>"#).unwrap());
static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap());

fn meta(html: &str, name: &str) -> Option<String> {
    let re = Regex::new(&format!(r#"(?is)<meta[^>]+(?:property|name)\s*=\s*["']{}["'][^>]*>"#, regex::escape(name))).ok()?;
    let tag = re.find(html)?.as_str();
    let c = Regex::new(r#"(?is)content\s*=\s*["']([^"']*)["']"#).ok()?.captures(tag)?;
    Some(unescape(c.get(1)?.as_str()).trim().to_string()).filter(|s| !s.is_empty())
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&#x27;", "'").replace("&#39;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&#x2F;", "/").replace("&nbsp;", " ")
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Object(o) => o.get("name").map(text).unwrap_or_default(),
        Value::Array(a) => a.iter().map(text).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; "),
        _ => String::new(),
    }
}

/// Finds a JobPosting in the page's structured data, if it has one (most job sites do).
fn job_posting(v: &Value) -> Option<&Value> {
    match v {
        Value::Array(a) => a.iter().find_map(job_posting),
        Value::Object(o) => {
            let is_job = match o.get("@type") {
                Some(Value::String(t)) => t == "JobPosting",
                Some(Value::Array(ts)) => ts.iter().any(|t| t == "JobPosting"),
                _ => false,
            };
            if is_job {
                Some(v)
            } else {
                o.get("@graph").and_then(job_posting)
            }
        }
        _ => None,
    }
}

fn location_of(v: &Value) -> String {
    let one = |l: &Value| {
        let a = &l["address"];
        let parts: Vec<String> = [&a["addressLocality"], &a["addressRegion"], &a["addressCountry"]].iter().map(|p| text(p)).filter(|s| !s.is_empty()).collect();
        if parts.is_empty() { text(l) } else { parts.join(", ") }
    };
    match &v["jobLocation"] {
        Value::Array(a) => a.iter().map(one).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; "),
        Value::Null => String::new(),
        l => one(l),
    }
}

/// Reads title, company, location and description from a posting page: structured data first, then the page's
/// share tags and title ("Senior Engineer - Acme" / "Acme | Senior Engineer"), then the address itself.
pub fn parse_posting(html: &str, url: &str) -> Posting {
    let mut p = Posting::default();
    for c in LD.captures_iter(html) {
        let Ok(v) = serde_json::from_str::<Value>(c[1].trim()) else { continue };
        if let Some(j) = job_posting(&v) {
            p.title = unescape(&text(&j["title"]));
            p.company = unescape(&text(&j["hiringOrganization"]));
            p.location = location_of(j);
            p.description = crate::sources::html_to_text(&text(&j["description"]));
            p.posted = j["datePosted"].as_str().map(String::from);
            p.remote = j["jobLocationType"].as_str().map(|t| t.eq_ignore_ascii_case("TELECOMMUTE")).unwrap_or(false);
            break;
        }
    }
    let page_title = meta(html, "og:title").or_else(|| TITLE.captures(html).map(|c| unescape(c[1].trim())));
    if p.company.is_empty() {
        p.company = meta(html, "og:site_name").filter(|s| !is_job_site(s)).unwrap_or_default();
    }
    if p.title.is_empty() {
        if let Some(t) = page_title.as_deref() {
            // "Job Application for Backend Engineer at GitLab", "Backend Engineer - GitLab", "GitLab | Backend Engineer"
            let t = Regex::new(r"(?i)^(job application for|apply for|apply to|careers at|jobs at)\s+").unwrap().replace(t, "").to_string();
            let (title, company) = if let Some((a, b)) = t.rsplit_once(" at ") {
                (a.to_string(), b.to_string())
            } else if let Some((a, b)) = t.split_once(" | ").or_else(|| t.split_once(" - ")).or_else(|| t.split_once(" – ")).or_else(|| t.split_once(" @ ")) {
                if !p.company.is_empty() && a.trim().eq_ignore_ascii_case(&p.company) { (b.to_string(), a.to_string()) } else { (a.to_string(), b.to_string()) }
            } else {
                (t.clone(), String::new())
            };
            p.title = title.trim().to_string();
            if p.company.is_empty() && !is_job_site(company.trim()) {
                p.company = company.trim().to_string();
            }
        }
    }
    if p.company.is_empty() {
        p.company = company_from_url(url);
    }
    if p.description.is_empty() {
        p.description = meta(html, "og:description").or_else(|| meta(html, "description")).unwrap_or_default();
    }
    p.title = p.title.chars().take(160).collect();
    p.description = p.description.chars().take(20_000).collect();
    p
}

fn is_job_site(s: &str) -> bool {
    let t = s.trim().to_lowercase();
    t.is_empty() || ["greenhouse", "lever", "ashby", "workday", "linkedin", "indeed", "glassdoor", "smartrecruiters", "workable", "jobvite", "icims", "jazzhr", "rippling", "careers", "jobs", "wellfound", "built in", "dice"].iter().any(|j| t == *j || t.starts_with(&format!("{j} ")) || t.ends_with(&format!(" {j}")))
}

/// "jobs.ashbyhq.com/inferact/…" → "Inferact"; "careers.acme.com" → "Acme".
pub fn company_from_url(url: &str) -> String {
    if let Some((ats, slug)) = crate::sources::detect_opt(url) {
        let slug = if ats == "workday" { slug.split('|').nth(1).unwrap_or(&slug).to_string() } else { slug };
        return title_case(&slug.replace(['-', '_'], " "));
    }
    let host = reqwest::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    let site = crate::apply::site_of(&format!("https://{host}"));
    let name = site.split('.').next().unwrap_or("");
    // A job system's own host names the company in its first label (acme.applytojob.com, acme.wd5.myworkdayjobs.com).
    let first = host.split('.').next().unwrap_or("");
    let pick = if ["applytojob", "myworkdayjobs", "bamboohr", "breezy", "recruitee", "teamtailor", "pinpointhq", "jobvite", "icims"].iter().any(|j| host.contains(j)) && first != "www" { first } else { name };
    title_case(&pick.replace(['-', '_'], " "))
}

fn title_case(s: &str) -> String {
    s.split_whitespace().map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }).collect::<Vec<_>>().join(" ")
}

async fn find_existing(db: &Db, url: &str) -> Result<Option<(String, String, String, Option<String>)>> {
    // The same posting found by a search keeps its match score and history.
    let base = url.split('?').next().unwrap_or(url).trim_end_matches('/');
    Ok(sqlx::query_as(
        "SELECT j.id, j.company, j.title, a.status FROM jobs j LEFT JOIN applications a ON a.job_id = j.id
         WHERE j.url = ? OR rtrim(j.url, '/') = ? OR rtrim(substr(j.url, 1, CASE WHEN instr(j.url, '?') > 0 THEN instr(j.url, '?') - 1 ELSE length(j.url) END), '/') = ?
         ORDER BY CASE WHEN a.status IS NULL THEN 1 ELSE 0 END, j.first_seen DESC LIMIT 1",
    )
    .bind(url).bind(base).bind(base)
    .fetch_optional(db)
    .await?)
}

/// Adds the job behind a link (or finds it, if it's already here).
pub async fn add_from_link(db: &Db, http: &reqwest::Client, raw: &str) -> Result<QuickJob> {
    let url = clean_url(raw)?;
    if let Some((id, company, title, status)) = find_existing(db, &url).await? {
        return Ok(QuickJob { job_id: id, company, title, url, existing: true, status });
    }
    let html = match http.get(&url).header("Accept", "text/html,application/xhtml+xml").timeout(std::time::Duration::from_secs(12)).send().await {
        Ok(r) if r.status().is_success() => r.text().await.unwrap_or_default(),
        _ => String::new(),
    };
    let mut p = parse_posting(&html, &url);
    if p.title.is_empty() {
        // Pages drawn by scripts (some job systems) have no title in their HTML; the application page names it later.
        p.title = "Job from link".into();
    }
    let id = format!("link:{}", uuid::Uuid::new_v4().simple());
    let now = db::now();
    sqlx::query(
        "INSERT INTO jobs (id, company_id, company, title, location, remote, url, source, description, posted_at, first_seen, last_seen, content_hash, state, closed, detail)
         VALUES (?, NULL, ?, ?, ?, ?, ?, 'link', ?, ?, ?, ?, '', 'saved', 0, 1)",
    )
    .bind(&id).bind(&p.company).bind(&p.title).bind(&p.location).bind(p.remote).bind(&url).bind(&p.description).bind(&p.posted)
    .bind(&now).bind(&now)
    .execute(db)
    .await?;
    db::log(db, "jobs", format!("Added {} at {} from a link.", p.title, p.company)).await;
    Ok(QuickJob { job_id: id, company: p.company, title: p.title, url, existing: false, status: None })
}

#[tauri::command]
pub async fn quick_add(app: AppHandle, st: State<'_, AppState>, url: String) -> Result<QuickJob> {
    let job = add_from_link(&st.db, &st.http, &url).await?;
    let _ = app.emit("jobs-changed", ());
    Ok(job)
}

/// Brings Career Agent forward on the job and, when asked, starts Auto-apply there.
#[tauri::command]
pub async fn quick_open(app: AppHandle, job_id: String, apply: bool) -> Result<()> {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    app.emit_to("main", "quick-open", serde_json::json!({ "jobId": job_id, "apply": apply })).map_err(|e| msg(e.to_string()))?;
    Ok(())
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserTab {
    pub browser: String,
    pub url: String,
    pub title: String,
    /// It was the app in front when asked (the keyboard shortcut is pressed in the browser).
    pub front: bool,
}

/// The page open in each running browser (macOS). Asking a browser needs a one-time "control" permission that
/// macOS shows the first time; a browser that isn't allowed is simply left out.
#[tauri::command]
pub async fn browser_tabs() -> Result<Vec<BrowserTab>> {
    tokio::task::spawn_blocking(read_tabs).await.map_err(|_| msg("Couldn't read the browser."))
}

#[cfg(target_os = "macos")]
fn read_tabs() -> Vec<BrowserTab> {
    const CHROMIUM: &[&str] = &["Brave Browser", "Google Chrome", "Arc", "Microsoft Edge", "Chromium", "Vivaldi", "Opera"];
    let front = osascript(r#"tell application "System Events" to get name of first application process whose frontmost is true"#).unwrap_or_default();
    let running = osascript(r#"tell application "System Events" to get name of every application process whose background only is false"#).unwrap_or_default();
    let mut out = vec![];
    for name in CHROMIUM.iter().copied().chain(std::iter::once("Safari")) {
        if !running.split(", ").any(|r| r.trim() == name) {
            continue;
        }
        let script = if name == "Safari" {
            format!(r#"tell application "Safari" to if (count of windows) > 0 then return (URL of current tab of front window) & (ASCII character 10) & (name of current tab of front window)"#)
        } else {
            format!(r#"tell application "{name}" to if (count of windows) > 0 then return (URL of active tab of front window) & (ASCII character 10) & (title of active tab of front window)"#)
        };
        if let Some(r) = osascript(&script) {
            let mut lines = r.splitn(2, '\n');
            let url = lines.next().unwrap_or("").trim().to_string();
            let title = lines.next().unwrap_or("").trim().to_string();
            if url.starts_with("http") {
                out.push(BrowserTab { browser: name.replace(" Browser", ""), url, title, front: front.trim() == name || (name == "Brave Browser" && front.trim() == "Brave Browser") });
            }
        }
    }
    out.sort_by_key(|t| !t.front);
    out
}

#[cfg(target_os = "macos")]
fn osascript(script: &str) -> Option<String> {
    let o = std::process::Command::new("osascript").arg("-e").arg(script).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

#[cfg(not(target_os = "macos"))]
fn read_tabs() -> Vec<BrowserTab> {
    vec![]
}

/// The floating button: shown or hidden (remembered), and its size when opened or closed.
#[tauri::command]
pub async fn bubble_show(app: AppHandle, st: State<'_, AppState>, show: bool) -> Result<()> {
    set_bubble(&app, show);
    crate::commands::update_settings(&app, &st.db, |s| s.ui.hide_bubble = !show).await?;
    Ok(())
}

pub const BUBBLE: f64 = 56.0;
pub const PANEL_W: f64 = 340.0;
pub const PANEL_H: f64 = 360.0;

/// Opens or closes the panel, keeping the button where it was on screen.
#[tauri::command]
pub fn bubble_expand(app: AppHandle, open: bool) -> Result<()> {
    let w = app.get_webview_window("bubble").ok_or_else(|| msg("no bubble"))?;
    let scale = w.scale_factor().unwrap_or(1.0);
    let pos = w.outer_position().map_err(|e| msg(e.to_string()))?.to_logical::<f64>(scale);
    let size = w.outer_size().map_err(|e| msg(e.to_string()))?.to_logical::<f64>(scale);
    let (nw, nh) = if open { (PANEL_W, PANEL_H) } else { (BUBBLE, BUBBLE) };
    // Grow toward the middle of the screen: keep the right edge and the top where they are.
    let mut x = pos.x + size.width - nw;
    let mut y = pos.y;
    if let Ok(Some(m)) = w.current_monitor() {
        let ms = m.size().to_logical::<f64>(m.scale_factor());
        let mp = m.position().to_logical::<f64>(m.scale_factor());
        x = x.clamp(mp.x + 4.0, mp.x + ms.width - nw - 4.0);
        y = y.clamp(mp.y + 28.0, mp.y + ms.height - nh - 4.0);
    }
    let _ = w.set_size(tauri::LogicalSize::new(nw, nh));
    let _ = w.set_position(tauri::LogicalPosition::new(x, y));
    if open {
        let _ = w.set_focus();
    }
    Ok(())
}

pub fn set_bubble(app: &AppHandle, show: bool) {
    if let Some(w) = app.get_webview_window("bubble") {
        let _ = if show { w.show() } else { w.hide() };
        return;
    }
    if show {
        if let Err(e) = build_bubble(app) {
            tracing::warn!("couldn't open the floating button: {e}");
        }
    }
}

fn build_bubble(app: &AppHandle) -> tauri::Result<()> {
    let mut b = tauri::WebviewWindowBuilder::new(app, "bubble", tauri::WebviewUrl::App("index.html?bubble=1".into()))
        .title("Career Agent")
        .inner_size(BUBBLE, BUBBLE)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .shadow(false)
        .focused(false)
        // Links dropped on the button reach the page (a drop handled by the window only knows files).
        .disable_drag_drop_handler();
    #[cfg(target_os = "macos")]
    {
        b = b.transparent(true);
    }
    if let Ok(Some(m)) = app.primary_monitor() {
        let s = m.size().to_logical::<f64>(m.scale_factor());
        let p = m.position().to_logical::<f64>(m.scale_factor());
        b = b.position(p.x + s.width - BUBBLE - 24.0, p.y + s.height * 0.62);
    }
    b.build()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_cleaned() {
        assert_eq!(clean_url("jobs.ashbyhq.com/inferact/abc?utm_source=x&embed=true#top").unwrap(), "https://jobs.ashbyhq.com/inferact/abc?embed=true");
        assert_eq!(clean_url(" https://boards.greenhouse.io/acme/jobs/123?gh_src=abc ").unwrap(), "https://boards.greenhouse.io/acme/jobs/123");
        assert!(clean_url("not a link").is_err());
        assert!(clean_url("mailto:x@example.com").is_err());
    }

    #[test]
    fn reads_structured_job_data() {
        let html = r#"<html><head><title>ignored</title><script type="application/ld+json">
        {"@context":"https://schema.org","@type":"JobPosting","title":"Backend Engineer","datePosted":"2026-12-01",
         "hiringOrganization":{"@type":"Organization","name":"Acme &amp; Co"},
         "jobLocation":{"@type":"Place","address":{"addressLocality":"San Francisco","addressRegion":"CA","addressCountry":"US"}},
         "description":"<p>Build <b>APIs</b> in Rust.</p>"}</script></head></html>"#;
        let p = parse_posting(html, "https://example.com/jobs/1");
        assert_eq!(p.title, "Backend Engineer");
        assert_eq!(p.company, "Acme & Co");
        assert_eq!(p.location, "San Francisco, CA, US");
        assert!(p.description.contains("Build APIs in Rust"));
        assert_eq!(p.posted.as_deref(), Some("2026-12-01"));
    }

    #[test]
    fn falls_back_to_the_page_title_and_address() {
        let gh = r#"<html><head><title>Job Application for Intermediate Backend Engineer at GitLab</title></head></html>"#;
        let p = parse_posting(gh, "https://job-boards.greenhouse.io/gitlab/jobs/1");
        assert_eq!((p.title.as_str(), p.company.as_str()), ("Intermediate Backend Engineer", "GitLab"));
        let og = r#"<meta property="og:title" content="Senior Engineer - Quilr"><meta property="og:site_name" content="Rippling">"#;
        let p = parse_posting(og, "https://ats.rippling.com/quilr-inc/jobs/1");
        assert_eq!((p.title.as_str(), p.company.as_str()), ("Senior Engineer", "Quilr"));
        assert_eq!(company_from_url("https://jobs.ashbyhq.com/inferact/cd75"), "Inferact");
        assert_eq!(company_from_url("https://redhawktechnologies.applytojob.com/apply/x"), "Redhawktechnologies");
        assert_eq!(company_from_url("https://careers.acme-robotics.com/job/1"), "Acme Robotics");
    }
}
