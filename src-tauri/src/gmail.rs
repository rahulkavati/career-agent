//! Gmail, read-only, straight from this computer to Google. No server in between.
//!
//! Sign-in uses Google's flow for desktop apps: the browser opens Google's consent page, Google sends the user back
//! to a one-time address on this computer (127.0.0.1), and a PKCE check makes sure only this app can use the code.
//! The refresh token is kept in the system keychain. The only permission asked for is gmail.readonly.
use crate::db::{self, Db};
use crate::error::{msg, Result};
use crate::mailclass::{self, Kind};
use crate::secrets;
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

pub const SECRET: &str = "gmail_client_secret";
pub const REFRESH: &str = "gmail_refresh_token";
const SCOPE: &str = "https://www.googleapis.com/auth/gmail.readonly";
const API: &str = "https://gmail.googleapis.com/gmail/v1/users/me";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct GmailSettings {
    /// The user's own Google OAuth client ("Desktop app" type). Its secret is in the keychain.
    pub client_id: String,
    pub email: String,
    pub last_sync: Option<String>,
    /// "ask": unclear emails wait for the user to send them to the AI. "never": they are never sent.
    pub unclear: String,
}

/// URL-encoded form body (the reqwest build here has no form feature).
fn form(pairs: &[(&str, &str)]) -> String {
    reqwest::Url::parse_with_params("http://x/", pairs).map(|u| u.query().unwrap_or("").to_string()).unwrap_or_default()
}

async fn post_form(http: &reqwest::Client, url: &str, pairs: &[(&str, &str)]) -> Result<reqwest::Response> {
    Ok(http.post(url).header("Content-Type", "application/x-www-form-urlencoded").body(form(pairs)).send().await?)
}

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Runs Google's sign-in in the user's browser and waits (up to 5 minutes) for them to finish.
/// `open` opens a URL in the default browser. Returns the signed-in Gmail address.
pub async fn connect(http: &reqwest::Client, client_id: &str, open: impl Fn(&str)) -> Result<(String, String)> {
    let secret = secrets::get(SECRET)?.ok_or_else(|| msg("Add your Google client secret first."))?;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| msg(format!("Couldn't start sign-in: {e}")))?;
    let port = listener.local_addr().map_err(|e| msg(e.to_string()))?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let verifier = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    let state = uuid::Uuid::new_v4().simple().to_string();
    let url = reqwest::Url::parse_with_params("https://accounts.google.com/o/oauth2/v2/auth", &[
        ("client_id", client_id), ("redirect_uri", &redirect), ("response_type", "code"), ("scope", SCOPE),
        ("code_challenge", &challenge), ("code_challenge_method", "S256"), ("access_type", "offline"), ("prompt", "select_account consent"), ("state", &state),
    ]).map_err(|e| msg(e.to_string()))?;
    open(url.as_str());

    // Wait for Google to send the browser back with the code.
    let expected_state = state.clone();
    let code = tokio::task::spawn_blocking(move || -> Result<String> {
        listener.set_nonblocking(false).ok();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
        loop {
            if std::time::Instant::now() > deadline {
                return Err(msg("Sign-in timed out. Try Connect Gmail again."));
            }
            let (mut stream, _) = listener.accept().map_err(|e| msg(e.to_string()))?;
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req.split_whitespace().nth(1).unwrap_or("/");
            let Ok(u) = reqwest::Url::parse(&format!("http://127.0.0.1{path}")) else { continue };
            let q: std::collections::HashMap<_, _> = u.query_pairs().into_owned().collect();
            if q.is_empty() {
                let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\n\r\n");
                continue;
            }
            let (ok, body) = match (q.get("code"), q.get("state"), q.get("error")) {
                (Some(c), Some(s), _) if *s == expected_state => (Some(c.clone()), "Gmail is connected. You can close this tab and return to Career Agent."),
                (_, _, Some(_)) => (None, "Gmail wasn't connected. You can close this tab and try again in Career Agent."),
                _ => (None, "Something didn't match. Close this tab and try again in Career Agent."),
            };
            let html = format!("<!doctype html><meta charset=utf-8><title>Career Agent</title><body style=\"font:16px -apple-system,sans-serif;display:grid;place-items:center;height:90vh;color:#222\"><p>{body}</p>");
            let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len()).as_bytes());
            return ok.ok_or_else(|| msg("Gmail access wasn't granted."));
        }
    }).await.map_err(|_| msg("Sign-in failed."))??;

    #[derive(Deserialize)]
    struct Tok {
        access_token: String,
        refresh_token: Option<String>,
    }
    let res = post_form(http, "https://oauth2.googleapis.com/token", &[
        ("client_id", client_id), ("client_secret", &secret), ("code", &code), ("code_verifier", &verifier), ("grant_type", "authorization_code"), ("redirect_uri", &redirect),
    ]).await?;
    if !res.status().is_success() {
        return Err(msg(format!("Google refused the sign-in: {}", res.text().await.unwrap_or_default())));
    }
    let tok: Tok = res.json().await?;
    let refresh = tok.refresh_token.ok_or_else(|| msg("Google didn't return a refresh token. Remove Career Agent's access in your Google account settings and connect again."))?;
    let email = profile_email(http, &tok.access_token).await?;
    Ok((refresh, email))
}

async fn profile_email(http: &reqwest::Client, token: &str) -> Result<String> {
    let v: serde_json::Value = http.get(format!("{API}/profile")).bearer_auth(token).send().await?.error_for_status()?.json().await?;
    Ok(v["emailAddress"].as_str().unwrap_or_default().to_string())
}

/// A fresh access token from the stored refresh token.
pub async fn access_token(http: &reqwest::Client, client_id: &str) -> Result<String> {
    let secret = secrets::get(SECRET)?.ok_or_else(|| msg("Gmail isn't set up."))?;
    let refresh = secrets::get(REFRESH)?.ok_or_else(|| msg("Gmail isn't connected."))?;
    let res = post_form(http, "https://oauth2.googleapis.com/token", &[("client_id", client_id), ("client_secret", secret.as_str()), ("refresh_token", refresh.as_str()), ("grant_type", "refresh_token")]).await?;
    if res.status().as_u16() == 400 || res.status().as_u16() == 401 {
        return Err(msg("Gmail access expired or was removed. Connect Gmail again."));
    }
    let v: serde_json::Value = res.error_for_status()?.json().await?;
    v["access_token"].as_str().map(String::from).ok_or_else(|| msg("Google didn't return an access token."))
}

/// Only emails that could be about job applications are read. Everything else in the mailbox is never opened.
pub fn search_query(after_epoch: i64) -> String {
    let senders = ["greenhouse.io", "greenhouse-mail.io", "lever.co", "ashbyhq.com", "myworkday.com", "smartrecruiters.com", "workablemail.com", "icims.com", "jobvite.com", "hackerrank.com", "codesignal.com", "breezy.hr", "recruitee.com", "rippling.com", "goodtime.io", "calendly.com"];
    let from = senders.iter().map(|s| format!("from:{s}")).collect::<Vec<_>>().join(" OR ");
    let subjects = ["application", "applying", "interview", "assessment", "offer", "candidacy", "next steps", "your candidacy", "recruiter", "phone screen", "coding challenge"];
    let subj = subjects.iter().map(|s| format!("subject:\"{s}\"")).collect::<Vec<_>>().join(" OR ");
    format!("after:{after_epoch} -category:promotions -category:social ({from} OR {subj})")
}

#[derive(Debug, Clone, Default)]
pub struct Mail {
    pub id: String,
    pub thread_id: String,
    pub from: String,
    pub subject: String,
    pub snippet: String,
    pub body: String,
    pub received_at: String,
}

pub async fn list_ids(http: &reqwest::Client, token: &str, q: &str, max: usize) -> Result<Vec<String>> {
    let mut ids = vec![];
    let mut page: Option<String> = None;
    loop {
        let mut url = reqwest::Url::parse(&format!("{API}/messages")).map_err(|e| msg(e.to_string()))?;
        url.query_pairs_mut().append_pair("q", q).append_pair("maxResults", "100");
        if let Some(p) = &page {
            url.query_pairs_mut().append_pair("pageToken", p);
        }
        let v: serde_json::Value = http.get(url).bearer_auth(token).send().await?.error_for_status()?.json().await?;
        ids.extend(v["messages"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from)));
        page = v["nextPageToken"].as_str().map(String::from);
        if page.is_none() || ids.len() >= max {
            break;
        }
    }
    ids.truncate(max);
    Ok(ids)
}

pub async fn get(http: &reqwest::Client, token: &str, id: &str) -> Result<Mail> {
    let v: serde_json::Value = http.get(format!("{API}/messages/{id}?format=full")).bearer_auth(token).send().await?.error_for_status()?.json().await?;
    Ok(parse_message(&v))
}

pub fn parse_message(v: &serde_json::Value) -> Mail {
    let headers = v["payload"]["headers"].as_array().cloned().unwrap_or_default();
    let h = |name: &str| headers.iter().find(|x| x["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))).and_then(|x| x["value"].as_str()).unwrap_or("").to_string();
    let ms: i64 = v["internalDate"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0);
    let received = chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default().to_rfc3339();
    let (mut plain, mut html) = (String::new(), String::new());
    collect_parts(&v["payload"], &mut plain, &mut html);
    let body = if !plain.trim().is_empty() { plain } else { crate::sources::html_to_text(&html) };
    Mail {
        id: v["id"].as_str().unwrap_or_default().into(),
        thread_id: v["threadId"].as_str().unwrap_or_default().into(),
        from: h("From"),
        subject: h("Subject"),
        snippet: v["snippet"].as_str().unwrap_or_default().into(),
        body: body.chars().take(8000).collect(),
        received_at: received,
    }
}

fn collect_parts(p: &serde_json::Value, plain: &mut String, html: &mut String) {
    let mime = p["mimeType"].as_str().unwrap_or("");
    if let Some(data) = p["body"]["data"].as_str() {
        if let Ok(bytes) = base64::engine::general_purpose::URL_SAFE.decode(data.trim_end_matches('=').to_string() + &"=".repeat((4 - data.trim_end_matches('=').len() % 4) % 4)) {
            let t = String::from_utf8_lossy(&bytes).to_string();
            if mime == "text/plain" && plain.is_empty() {
                *plain = t;
            } else if mime == "text/html" && html.is_empty() {
                *html = t;
            }
        }
    }
    for part in p["parts"].as_array().into_iter().flatten() {
        collect_parts(part, plain, html);
    }
}

/// Removes the user's own contact details before any text could be shown to the AI.
pub fn redact(text: &str, own: &[&str]) -> String {
    static EMAIL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"[\w.+-]+@[\w-]+\.[\w.]+").unwrap());
    static PHONE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\+?\d[\d\s().-]{8,}\d").unwrap());
    let mut t = EMAIL.replace_all(text, "[email]").to_string();
    t = PHONE.replace_all(&t, "[phone]").to_string();
    for w in own.iter().filter(|w| w.len() > 2) {
        t = t.replace(w, "[me]");
    }
    t
}

// ---------- applying an email to the tracker ----------

#[allow(dead_code)]
pub struct Applied {
    pub application_id: Option<String>,
    pub changed: bool,
}

/// Records what an email means for an application: finds (or creates) the application, adds a timeline event,
/// and moves the status forward. A status never moves backwards because of an email, except to Rejected.
pub async fn apply(db: &Db, email_id: &str, kind: Kind, company: Option<&str>, role: Option<&str>, received_at: &str, subject: &str, source: &str) -> Result<Applied> {
    if kind == Kind::NotJob {
        sqlx::query("UPDATE emails SET kind = 'not_job', state = ? WHERE id = ?").bind(if source == "user" { "user" } else { "auto" }).bind(email_id).execute(db).await?;
        return Ok(Applied { application_id: None, changed: false });
    }
    let app = match company {
        Some(c) => find_application(db, c, role).await?,
        None => None,
    };
    let app_id = match app {
        Some(id) => id,
        None => {
            // An application made outside Career Agent: create it from the email, if we know the company.
            let Some(c) = company else {
                sqlx::query("UPDATE emails SET kind = ?, state = 'held' WHERE id = ?").bind(kind.as_str()).bind(email_id).execute(db).await?;
                return Ok(Applied { application_id: None, changed: false });
            };
            let job_id = format!("email:{email_id}");
            let title = role.unwrap_or("Role from email");
            sqlx::query("INSERT OR IGNORE INTO jobs (id, company_id, company, title, location, remote, url, source, description, first_seen, last_seen, content_hash, state, closed, detail) VALUES (?, NULL, ?, ?, '', 0, '', 'email', '', ?, ?, '', 'applied', 1, 1)")
                .bind(&job_id).bind(c).bind(title).bind(received_at).bind(received_at).execute(db).await?;
            let id = uuid::Uuid::new_v4().to_string();
            sqlx::query("INSERT INTO applications (id, job_id, status, notes, created_at, updated_at, stage_at, source) VALUES (?, ?, 'applied', '', ?, ?, ?, 'email') ON CONFLICT(job_id) DO NOTHING")
                .bind(&id).bind(&job_id).bind(received_at).bind(received_at).bind(received_at).execute(db).await?;
            sqlx::query("INSERT INTO app_events (application_id, at, kind, title, detail, email_id, source) VALUES (?, ?, 'applied', 'Applied', 'Found from a confirmation email', ?, 'email')")
                .bind(&id).bind(received_at).bind(email_id).execute(db).await?;
            id
        }
    };
    let (status,): (String,) = sqlx::query_as("SELECT status FROM applications WHERE id = ?").bind(&app_id).fetch_one(db).await?;
    let new = kind.as_str();
    let forward = kind == Kind::Rejected && status != "rejected" && status != "withdrawn" || Kind::rank(new) > Kind::rank(&status) && status != "rejected" && status != "withdrawn";
    let title = match kind {
        Kind::Applied => "Application confirmed",
        Kind::Assessment => "Assessment invite",
        Kind::Interview => "Interview invite",
        Kind::Offer => "Offer",
        Kind::Rejected => "Not moving forward",
        Kind::NotJob => "",
    };
    // One event per email.
    let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_events WHERE email_id = ?").bind(email_id).fetch_one(db).await?;
    if exists == 0 {
        sqlx::query("INSERT INTO app_events (application_id, at, kind, title, detail, email_id, source) VALUES (?, ?, ?, ?, ?, ?, ?)")
            .bind(&app_id).bind(received_at).bind(new).bind(title).bind(subject).bind(email_id).bind(source).execute(db).await?;
    }
    if forward {
        sqlx::query("UPDATE applications SET status = ?, stage_at = ?, updated_at = ? WHERE id = ?").bind(new).bind(received_at).bind(db::now()).bind(&app_id).execute(db).await?;
    } else {
        sqlx::query("UPDATE applications SET updated_at = ? WHERE id = ?").bind(db::now()).bind(&app_id).execute(db).await?;
    }
    sqlx::query("UPDATE emails SET kind = ?, application_id = ?, state = CASE WHEN state = 'held' AND ? = 'auto' THEN 'auto' ELSE ? END WHERE id = ?")
        .bind(new).bind(&app_id).bind(source).bind(if source == "email" { "auto" } else { source }).bind(email_id).execute(db).await?;
    Ok(Applied { application_id: Some(app_id), changed: forward })
}

/// The application this company (and role, when there are several) refers to.
async fn find_application(db: &Db, company: &str, role: Option<&str>) -> Result<Option<String>> {
    let key = mailclass::company_key(company);
    if key.is_empty() {
        return Ok(None);
    }
    let rows: Vec<(String, String, String, String)> = sqlx::query_as("SELECT a.id, j.company, j.title, a.updated_at FROM applications a JOIN jobs j ON j.id = a.job_id ORDER BY a.updated_at DESC").fetch_all(db).await?;
    let mut hits: Vec<&(String, String, String, String)> = rows.iter().filter(|r| {
        let k = mailclass::company_key(&r.1);
        !k.is_empty() && (k == key || k.starts_with(&key) || key.starts_with(&k))
    }).collect();
    if hits.len() > 1 {
        if let Some(role) = role {
            let rc = crate::normalize::title_core(role);
            if let Some(best) = hits.iter().find(|r| crate::normalize::title_core(&r.2) == rc) {
                return Ok(Some(best.0.clone()));
            }
        }
        // Most recently active application at that company.
        hits.truncate(1);
    }
    Ok(hits.first().map(|r| r.0.clone()))
}

/// What one sync did.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub checked: i64,
    pub updated: i64,
    pub added: i64,
    pub held: i64,
    pub ignored: i64,
}

/// Reads new job emails since the last sync (or the last 60 days the first time) and updates the tracker.
pub async fn sync(db: &Db, http: &reqwest::Client, cfg: &GmailSettings) -> Result<SyncReport> {
    let token = access_token(http, &cfg.client_id).await?;
    let since = cfg.last_sync.as_deref().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|d| d.timestamp() - 3600)
        .unwrap_or_else(|| (chrono::Utc::now() - chrono::Duration::days(60)).timestamp());
    let ids = list_ids(http, &token, &search_query(since), 400).await?;
    let mut rep = SyncReport::default();
    for id in ids {
        let known: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM emails WHERE id = ?").bind(&id).fetch_one(db).await?;
        if known > 0 {
            continue;
        }
        let m = get(http, &token, &id).await?;
        rep.checked += 1;
        let v = mailclass::classify(&m.from, &m.subject, &m.body);
        let (name, addr) = split_from(&m.from);
        sqlx::query("INSERT OR IGNORE INTO emails (id, thread_id, from_name, from_addr, subject, snippet, body, received_at, kind, confidence, company, role, state) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,'held')")
            .bind(&m.id).bind(&m.thread_id).bind(&name).bind(&addr).bind(&m.subject).bind(&m.snippet).bind(&m.body).bind(&m.received_at)
            .bind(v.kind.map(|k| k.as_str())).bind(v.confidence).bind(&v.company).bind(&v.role).execute(db).await?;
        match v.kind {
            Some(Kind::NotJob) => {
                apply(db, &m.id, Kind::NotJob, None, None, &m.received_at, &m.subject, "email").await?;
                rep.ignored += 1;
            }
            Some(k) if v.company.is_some() => {
                let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM applications").fetch_one(db).await?;
                let r = apply(db, &m.id, k, v.company.as_deref(), v.role.as_deref(), &m.received_at, &m.subject, "email").await?;
                let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM applications").fetch_one(db).await?;
                rep.added += after - before;
                if r.changed {
                    rep.updated += 1;
                }
            }
            // Unsure what it means, or which company: held for the user.
            _ => rep.held += 1,
        }
    }
    Ok(rep)
}

pub fn split_from(from: &str) -> (String, String) {
    match (from.find('<'), from.rfind('>')) {
        (Some(a), Some(b)) if b > a => (from[..a].trim().trim_matches('"').to_string(), from[a + 1..b].trim().to_string()),
        _ => (String::new(), from.trim().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn setup() -> Db {
        let db = crate::db::open_memory().await.unwrap();
        sqlx::query("INSERT INTO jobs (id, company, title, location, remote, url, source, description, first_seen, last_seen, content_hash) VALUES ('j1', 'Stripe', 'Software Engineer, New Grad', '', 0, 'u', 'greenhouse', '', '2026-12-01', '2026-12-01', '')").execute(&db).await.unwrap();
        crate::commands::upsert_application(&db, "j1", "applied", None).await.unwrap();
        db
    }
    async fn email(db: &Db, id: &str) {
        sqlx::query("INSERT INTO emails (id, thread_id, from_name, from_addr, subject, snippet, body, received_at, state) VALUES (?, 't', '', '', 's', '', '', '2026-12-10T00:00:00Z', 'held')").bind(id).execute(db).await.unwrap();
    }
    async fn status(db: &Db) -> String {
        sqlx::query_scalar("SELECT status FROM applications LIMIT 1").fetch_one(db).await.unwrap()
    }

    #[tokio::test]
    async fn statuses_only_move_forward_except_rejection() {
        let db = setup().await;
        for (id, k) in [("e1", Kind::Interview), ("e2", Kind::Applied), ("e3", Kind::Assessment)] {
            email(&db, id).await;
            apply(&db, id, k, Some("Stripe, Inc."), None, "2026-12-10T00:00:00Z", "s", "email").await.unwrap();
        }
        assert_eq!(status(&db).await, "interviewing");
        email(&db, "e4").await;
        apply(&db, "e4", Kind::Rejected, Some("Stripe"), None, "2026-12-11T00:00:00Z", "s", "email").await.unwrap();
        assert_eq!(status(&db).await, "rejected");
        let events: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_events").fetch_one(&db).await.unwrap();
        assert_eq!(events, 5); // applied + 4 emails
    }

    #[tokio::test]
    async fn outside_applications_are_created_from_emails() {
        let db = setup().await;
        email(&db, "e9").await;
        apply(&db, "e9", Kind::Applied, Some("Figma"), Some("Software Engineer"), "2026-12-12T00:00:00Z", "Thanks for applying", "email").await.unwrap();
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM applications WHERE source = 'email'").fetch_one(&db).await.unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn parses_gmail_messages() {
        let body = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("Thanks for applying to Stripe.");
        let v = serde_json::json!({"id": "m1", "threadId": "t1", "internalDate": "1765400000000", "snippet": "Thanks",
            "payload": {"mimeType": "multipart/alternative", "headers": [{"name": "From", "value": "Stripe <no-reply@greenhouse.io>"}, {"name": "Subject", "value": "Thank you for applying"}],
            "parts": [{"mimeType": "text/plain", "body": {"data": body}}]}});
        let m = parse_message(&v);
        assert_eq!(m.body, "Thanks for applying to Stripe.");
        assert_eq!(m.subject, "Thank you for applying");
        assert_eq!(split_from(&m.from), ("Stripe".into(), "no-reply@greenhouse.io".into()));
    }

    #[test]
    fn redaction_removes_own_details() {
        let t = redact("Hi Rahul, reach me at rahul@example.com or +1 (562) 555-0100.", &["Rahul"]);
        assert_eq!(t, "Hi [me], reach me at [email] or [phone].");
    }
}
