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

/// Career Agent's own Google client, built into the app ("Desktop app" type). Google treats a desktop client's
/// secret as not confidential: the protection is the PKCE check and the one-time 127.0.0.1 address. Builds set these
/// from google-client.env (never committed). A user's own client, if they add one, takes precedence.
const BUILT_IN_ID: Option<&str> = option_env!("CA_GOOGLE_CLIENT_ID");
const BUILT_IN_SECRET: Option<&str> = option_env!("CA_GOOGLE_CLIENT_SECRET");
/// Set once Google has verified the built-in client; until then Google shows an "unverified app" screen first.
pub const BUILT_IN_VERIFIED: bool = option_env!("CA_GOOGLE_VERIFIED").is_some();

#[derive(Clone)]
pub struct Client {
    pub id: String,
    secret: String,
    /// "own" for the user's client, "built-in" for Career Agent's.
    pub source: &'static str,
}

/// The Google client to use: the user's own if they added one, else the one built into the app.
pub fn client(cfg: &GmailSettings) -> Option<Client> {
    if !cfg.client_id.is_empty() {
        if let Ok(Some(secret)) = secrets::get(SECRET) {
            return Some(Client { id: cfg.client_id.clone(), secret, source: "own" });
        }
    }
    match (BUILT_IN_ID.filter(|x| !x.is_empty()), BUILT_IN_SECRET.filter(|x| !x.is_empty())) {
        (Some(id), Some(secret)) => Some(Client { id: id.into(), secret: secret.into(), source: "built-in" }),
        _ => None,
    }
}

/// Reads the JSON file Google gives for a Desktop client ({"installed": {"client_id", "client_secret"}}).
pub fn parse_client_file(json: &str) -> Result<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| msg("That isn't the JSON file Google gives for an OAuth client."))?;
    let c = if v["installed"].is_object() { &v["installed"] } else if v["web"].is_object() { return Err(msg("That's a Web application client. Create one of type Desktop app.")) } else { &v };
    let id = c["client_id"].as_str().unwrap_or_default().trim().to_string();
    let secret = c["client_secret"].as_str().unwrap_or_default().trim().to_string();
    if !id.ends_with(".apps.googleusercontent.com") || secret.len() < 10 {
        return Err(msg("The file has no client ID and secret. Download it again from Google Cloud → Credentials."));
    }
    Ok((id, secret))
}

/// One sign-in at a time; Cancel ends the wait at once and frees the port.
static CONNECTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn is_connecting() -> bool {
    CONNECTING.load(std::sync::atomic::Ordering::SeqCst)
}
pub fn cancel_connect() {
    CANCEL.store(true, std::sync::atomic::Ordering::SeqCst);
}
struct Busy;
impl Drop for Busy {
    fn drop(&mut self) {
        CONNECTING.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}
pub const REFRESH: &str = "gmail_refresh_token";
const SCOPE: &str = "https://www.googleapis.com/auth/gmail.readonly";
const API: &str = "https://gmail.googleapis.com/gmail/v1/users/me";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct GmailSettings {
    /// The user's own Google OAuth client ("Desktop app" type), if they added one. Its secret is in the keychain.
    pub client_id: String,
    pub email: String,
    /// Google stopped honouring the stored permission (removed in Google settings, password change, expiry).
    pub needs_reconnect: bool,
    pub last_sync: Option<String>,
    /// When a sync last ran (automatic or by hand), and why it failed if it did; shown in the Gmail sheet.
    #[serde(default)]
    pub last_attempt: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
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

/// Runs Google's sign-in in the user's own browser (Google doesn't allow it inside an app's embedded browser) and
/// waits up to 5 minutes, or until Cancel. Returns the refresh token and the Gmail address.
pub async fn connect(http: &reqwest::Client, client: &Client, login_hint: Option<&str>, open: impl Fn(&str)) -> Result<(String, String)> {
    use std::sync::atomic::Ordering;
    if CONNECTING.swap(true, Ordering::SeqCst) {
        return Err(msg("Google sign-in is already open in your browser. Finish it there, or press Cancel."));
    }
    let _busy = Busy;
    CANCEL.store(false, Ordering::SeqCst);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| msg(format!("Couldn't start sign-in: {e}")))?;
    listener.set_nonblocking(true).map_err(|e| msg(e.to_string()))?;
    let port = listener.local_addr().map_err(|e| msg(e.to_string()))?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let verifier = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    let state = uuid::Uuid::new_v4().simple().to_string();
    let mut params = vec![
        ("client_id", client.id.as_str()), ("redirect_uri", redirect.as_str()), ("response_type", "code"), ("scope", SCOPE),
        ("code_challenge", challenge.as_str()), ("code_challenge_method", "S256"), ("access_type", "offline"),
        ("prompt", "consent select_account"), ("state", state.as_str()),
    ];
    if let Some(h) = login_hint.filter(|h| h.contains('@')) {
        params.push(("login_hint", h));
    }
    let url = reqwest::Url::parse_with_params("https://accounts.google.com/o/oauth2/v2/auth", &params).map_err(|e| msg(e.to_string()))?;
    open(url.as_str());

    // Wait for Google to send the browser back with the code (or for Cancel, or the deadline).
    let expected_state = state.clone();
    let code = tokio::task::spawn_blocking(move || -> Result<String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
        loop {
            if CANCEL.load(Ordering::SeqCst) {
                return Err(msg("Cancelled."));
            }
            if std::time::Instant::now() > deadline {
                return Err(msg("Google sign-in timed out. Press Connect Gmail to try again."));
            }
            let mut stream = match listener.accept() {
                Ok((s, _)) => s,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                    continue;
                }
                Err(e) => return Err(msg(e.to_string())),
            };
            stream.set_nonblocking(false).ok();
            stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).ok();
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
            let (ok, title, body) = match (q.get("code"), q.get("state"), q.get("error")) {
                (Some(c), Some(s), _) if *s == expected_state => (Some(c.clone()), "You're all set", "Career Agent can now read your job emails. You can close this tab."),
                (_, _, Some(e)) if e == "access_denied" => (None, "Not connected", "You didn't allow access, so nothing was shared. You can close this tab."),
                (_, _, Some(_)) => (None, "Not connected", "Google couldn't finish. Close this tab and try again in Career Agent."),
                _ => (None, "Not connected", "This sign-in didn't match the one Career Agent started. Close this tab and try again."),
            };
            let html = format!("<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width\"><title>Career Agent</title><body style=\"margin:0;font:16px -apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;display:grid;place-items:center;height:100vh;background:#faf9f7;color:#1d1d1f\"><div style=\"text-align:center;max-width:420px;padding:24px\"><div style=\"width:44px;height:44px;border-radius:12px;background:#f2622a;margin:0 auto 18px\"></div><h1 style=\"font-size:22px;margin:0 0 8px\">{title}</h1><p style=\"color:#6e6e73;line-height:1.5;margin:0\">{body}</p></div>");
            let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len()).as_bytes());
            return match (ok, q.get("error").map(String::as_str)) {
                (Some(c), _) => Ok(c),
                (None, Some("access_denied")) => Err(msg("You didn't allow access in Google, so nothing was connected.")),
                _ => Err(msg("Google didn't finish the sign-in. Try again.")),
            };
        }
    }).await.map_err(|_| msg("Sign-in failed."))??;

    #[derive(Deserialize)]
    struct Tok {
        access_token: String,
        refresh_token: Option<String>,
        #[serde(default)]
        scope: String,
    }
    let res = post_form(http, "https://oauth2.googleapis.com/token", &[
        ("client_id", client.id.as_str()), ("client_secret", client.secret.as_str()), ("code", &code), ("code_verifier", &verifier), ("grant_type", "authorization_code"), ("redirect_uri", &redirect),
    ]).await?;
    if !res.status().is_success() {
        return Err(msg(format!("Google refused the sign-in: {}", res.text().await.unwrap_or_default())));
    }
    let tok: Tok = res.json().await?;
    // Google lets people untick permissions on its consent screen. Without email reading there's nothing to do.
    if !granted(&tok.scope) {
        let _ = post_form(http, "https://oauth2.googleapis.com/revoke", &[("token", tok.access_token.as_str())]).await;
        return Err(msg("Google connected without permission to read email. Press Connect Gmail again and leave “View your email messages” ticked."));
    }
    let refresh = tok.refresh_token.ok_or_else(|| msg("Google didn't return a long-lived permission. Press Connect Gmail again."))?;
    let email = profile_email(http, &tok.access_token).await?;
    Ok((refresh, email))
}

/// The permissions Google actually granted include reading email.
pub fn granted(scope: &str) -> bool {
    scope.split_whitespace().any(|s| s == SCOPE || s == "https://mail.google.com/")
}

/// Revokes a token at Google (best effort).
pub async fn revoke(http: &reqwest::Client, token: &str) {
    match post_form(http, "https://oauth2.googleapis.com/revoke", &[("token", token)]).await {
        Ok(r) if r.status().is_success() || r.status().as_u16() == 400 => {}
        Ok(r) => tracing::warn!("revoke answered {}", r.status()),
        Err(e) => tracing::warn!("couldn't reach Google to revoke: {e}"),
    }
}

async fn profile_email(http: &reqwest::Client, token: &str) -> Result<String> {
    let v: serde_json::Value = http.get(format!("{API}/profile")).bearer_auth(token).send().await?.error_for_status()?.json().await?;
    Ok(v["emailAddress"].as_str().unwrap_or_default().to_string())
}

/// Why a stored permission stopped working.
#[derive(Debug, PartialEq)]
pub enum TokenError {
    /// Google no longer honours it: removed in Google settings, password change, or expiry. Needs Connect again.
    Revoked,
    Other(String),
}

/// A fresh access token from the stored refresh token. Google may rotate the refresh token; the new one is kept.
pub async fn access_token(http: &reqwest::Client, cfg: &GmailSettings) -> std::result::Result<String, TokenError> {
    let client = client(cfg).ok_or_else(|| TokenError::Other("Gmail isn't set up.".into()))?;
    let refresh = secrets::get(REFRESH).ok().flatten().ok_or(TokenError::Revoked)?;
    let res = post_form(http, "https://oauth2.googleapis.com/token", &[("client_id", client.id.as_str()), ("client_secret", client.secret.as_str()), ("refresh_token", refresh.as_str()), ("grant_type", "refresh_token")])
        .await
        .map_err(|e| TokenError::Other(format!("Couldn't reach Google: {e}")))?;
    let status = res.status().as_u16();
    let v: serde_json::Value = res.json().await.unwrap_or_default();
    if status == 400 || status == 401 {
        return Err(if v["error"] == "invalid_grant" || v["error"] == "unauthorized_client" || status == 401 { TokenError::Revoked } else { TokenError::Other(format!("Google said: {}", v["error"])) });
    }
    if !(200..300).contains(&status) {
        return Err(TokenError::Other(format!("Google answered {status}. Try again later.")));
    }
    if let Some(r) = v["refresh_token"].as_str().filter(|r| !r.is_empty() && *r != refresh) {
        let _ = secrets::set(REFRESH, r);
    }
    v["access_token"].as_str().map(String::from).ok_or_else(|| TokenError::Other("Google didn't return an access token.".into()))
}

/// Only emails that could be about job applications are read. Everything else in the mailbox is never opened.
pub fn search_query(after_epoch: i64) -> String {
    let senders = [
        "greenhouse.io", "greenhouse-mail.io", "lever.co", "ashbyhq.com", "myworkday.com", "myworkdayjobs.com", "smartrecruiters.com", "workablemail.com",
        "workable.com", "icims.com", "jobvite.com", "hackerrank.com", "codesignal.com", "breezy.hr", "recruitee.com", "rippling.com", "goodtime.io",
        "calendly.com", "taleo.net", "successfactors.com", "oraclecloud.com", "eightfold.ai", "avature.net", "applytojob.com", "jazzhr.com",
        "bamboohr.com", "teamtailor.com", "dover.com", "gem.com", "wellfound.com", "amazon.jobs", "hirevue.com", "codility.com", "karat.io",
        "jobs-noreply@linkedin.com", "paradox.ai", "phenom.com",
    ];
    let from = senders.iter().map(|s| format!("from:{s}")).collect::<Vec<_>>().join(" OR ");
    let subjects = [
        "application", "applying", "applied", "interview", "assessment", "offer", "candidacy", "next steps", "recruiter", "phone screen",
        "coding challenge", "your interest", "thank you for applying", "thanks for applying", "update on your", "regarding your", "hiring team",
    ];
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

/// `get`, tried up to three times when Google is busy (429/5xx) or the network blips.
pub async fn get_retry(http: &reqwest::Client, token: &str, id: &str) -> Result<Mail> {
    let mut last = None;
    for attempt in 0..3u64 {
        match get(http, token, id).await {
            Ok(m) => return Ok(m),
            Err(e) => {
                last = Some(e);
                tokio::time::sleep(std::time::Duration::from_millis(600 * (attempt + 1))).await;
            }
        }
    }
    Err(last.unwrap_or_else(|| msg("Couldn't read the email.")))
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
    apply_to(db, email_id, kind, company, role, received_at, subject, source, None).await
}

/// Like `apply`, with the application chosen by the user when the email could be about several.
#[allow(clippy::too_many_arguments)]
pub async fn apply_to(db: &Db, email_id: &str, kind: Kind, company: Option<&str>, role: Option<&str>, received_at: &str, subject: &str, source: &str, chosen: Option<&str>) -> Result<Applied> {
    if kind == Kind::NotJob {
        sqlx::query("UPDATE emails SET kind = 'not_job', state = ?, candidates = NULL, hold_reason = NULL WHERE id = ?").bind(if source == "user" { "user" } else { "auto" }).bind(email_id).execute(db).await?;
        return Ok(Applied { application_id: None, changed: false });
    }
    let app = match chosen {
        Some(id) => Some(id.to_string()),
        None => match resolve(db, email_id, company, role).await? {
            Pick::One(id) => Some(id),
            Pick::None => None,
            Pick::Many(ids) => {
                // Several applications at this company and nothing in the email says which: the user picks.
                // Guessing could mark the wrong application rejected.
                let n = ids.len();
                sqlx::query("UPDATE emails SET kind = ?, state = 'held', candidates = ?, hold_reason = ? WHERE id = ?")
                    .bind(kind.as_str()).bind(serde_json::to_string(&ids).unwrap_or_default())
                    .bind(format!("You applied to {n} roles at {}. Choose which one this email is about.", company.unwrap_or("this company")))
                    .bind(email_id).execute(db).await?;
                return Ok(Applied { application_id: None, changed: false });
            }
        },
    };
    let app_id = match app {
        Some(id) => id,
        None => {
            // An application made outside Career Agent: create it from the email, if we know the company.
            let Some(c) = company else {
                sqlx::query("UPDATE emails SET kind = ?, state = 'held', hold_reason = 'Which company is this from? Add the company name.' WHERE id = ?").bind(kind.as_str()).bind(email_id).execute(db).await?;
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
    sqlx::query("UPDATE emails SET kind = ?, application_id = ?, candidates = NULL, hold_reason = NULL, state = CASE WHEN state = 'held' AND ? = 'auto' THEN 'auto' ELSE ? END WHERE id = ?")
        .bind(new).bind(&app_id).bind(source).bind(if source == "email" { "auto" } else { source }).bind(email_id).execute(db).await?;
    Ok(Applied { application_id: Some(app_id), changed: forward })
}

/// Which application an email is about.
#[derive(Debug, PartialEq)]
pub enum Pick {
    One(String),
    /// Several applications at the company and nothing tells them apart.
    Many(Vec<String>),
    None,
}

/// Finds the application an email is about. An earlier email in the same thread decides first (replies stay
/// with their application); then the company, and the role when there are several at that company.
async fn resolve(db: &Db, email_id: &str, company: Option<&str>, role: Option<&str>) -> Result<Pick> {
    let row: Option<(String, String, String)> = sqlx::query_as("SELECT thread_id, subject, body FROM emails WHERE id = ?").bind(email_id).fetch_optional(db).await?;
    let (thread, subject, body) = row.unwrap_or_default();
    if !thread.is_empty() {
        let prior: Option<String> = sqlx::query_scalar("SELECT application_id FROM emails WHERE thread_id = ? AND id != ? AND application_id IS NOT NULL ORDER BY received_at DESC LIMIT 1")
            .bind(&thread).bind(email_id).fetch_optional(db).await?.flatten();
        if let Some(id) = prior {
            let still: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM applications WHERE id = ?").bind(&id).fetch_one(db).await?;
            if still > 0 {
                return Ok(Pick::One(id));
            }
        }
    }
    let Some(company) = company else { return Ok(Pick::None) };
    let rows: Vec<(String, String, String)> = sqlx::query_as("SELECT a.id, j.company, j.title FROM applications a JOIN jobs j ON j.id = a.job_id WHERE a.status != 'draft' ORDER BY a.updated_at DESC").fetch_all(db).await?;
    Ok(pick(&rows, company, role, &format!("{subject}\n{body}")))
}

/// Words that say nothing about which role it is.
/// Only words that never tell two roles apart. Everything else counts when it's in one title and not the other.
const ROLE_FILLER: &[&str] = &["the", "and", "for", "of", "a", "an", "at", "to", "in", "role", "position", "job", "opening"];

fn role_words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1 && !ROLE_FILLER.contains(w)).map(String::from).collect()
}

/// Chooses among the user's applications (id, company, title) for an email from `company`. When there are
/// several at that company, the role named in the email, or else words only one of the roles has appearing in
/// the email, decide; if nothing does, it's Many and the user chooses.
pub fn pick(rows: &[(String, String, String)], company: &str, role: Option<&str>, text: &str) -> Pick {
    let key = mailclass::company_key(company);
    if key.is_empty() {
        return Pick::None;
    }
    let hits: Vec<&(String, String, String)> = rows.iter().filter(|r| mailclass::same_company(&r.1, company)).collect();
    match hits.len() {
        0 => return Pick::None,
        1 => return Pick::One(hits[0].0.clone()),
        _ => {}
    }
    // Words in each title that the other titles at this company don't share.
    let words: Vec<Vec<String>> = hits.iter().map(|r| role_words(&r.2)).collect();
    let distinct: Vec<Vec<String>> = words.iter().enumerate().map(|(i, w)| {
        w.iter().filter(|x| words.iter().enumerate().all(|(j, o)| j == i || !o.contains(x))).cloned().collect()
    }).collect();
    let score = |source: &str| -> Vec<usize> {
        let src = role_words(source);
        distinct.iter().map(|d| d.iter().filter(|x| src.contains(x)).count()).collect()
    };
    let best = |s: Vec<usize>| -> Option<usize> {
        let max = *s.iter().max()?;
        (max > 0 && s.iter().filter(|&&x| x == max).count() == 1).then(|| s.iter().position(|&x| x == max).unwrap())
    };
    if let Some(r) = role {
        // Same title exactly (after normalizing) first.
        let exact: Vec<usize> = hits.iter().enumerate().filter(|(_, h)| h.2.trim().eq_ignore_ascii_case(r.trim())).map(|(i, _)| i).collect();
        if exact.len() == 1 {
            return Pick::One(hits[exact[0]].0.clone());
        }
        if let Some(i) = best(score(r)) {
            return Pick::One(hits[i].0.clone());
        }
    }
    let head: String = text.chars().take(3000).collect();
    if let Some(i) = best(score(&head)) {
        return Pick::One(hits[i].0.clone());
    }
    Pick::Many(hits.iter().map(|r| r.0.clone()).collect())
}

/// What one sync did.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    /// Emails that couldn't be read this time; they're tried again on the next sync.
    pub failed: i64,
    pub checked: i64,
    pub updated: i64,
    pub added: i64,
    pub held: i64,
    pub ignored: i64,
}

/// Reads new job emails since the last sync (or the last 60 days the first time) and updates the tracker.
/// Reads new job emails with an access token from `access_token`.
pub async fn sync(db: &Db, http: &reqwest::Client, cfg: &GmailSettings, token: &str) -> Result<SyncReport> {
    let token = token.to_string();
    let since = cfg.last_sync.as_deref().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|d| d.timestamp() - 3600)
        .unwrap_or_else(|| (chrono::Utc::now() - chrono::Duration::days(120)).timestamp());
    let ids = list_ids(http, &token, &search_query(since), 600).await?;
    let mut rep = SyncReport::default();
    // Oldest first, so a confirmation is filed before the reply that follows it.
    for id in ids.into_iter().rev() {
        let known: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM emails WHERE id = ?").bind(&id).fetch_one(db).await?;
        if known > 0 {
            continue;
        }
        // One email that can't be read never stops the rest; it's tried again next time.
        let m = match get_retry(http, &token, &id).await {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!("gmail: couldn't read {id}: {e}");
                rep.failed += 1;
                continue;
            }
        };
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
    #[test]
    fn reads_googles_client_file() {
        let (id, secret) = parse_client_file(r#"{"installed":{"client_id":"123-abc.apps.googleusercontent.com","client_secret":"GOCSPX-test-not-real","redirect_uris":["http://localhost"]}}"#).unwrap();
        assert_eq!(id, "123-abc.apps.googleusercontent.com");
        assert_eq!(secret, "GOCSPX-test-not-real");
        assert!(parse_client_file(r#"{"web":{"client_id":"1.apps.googleusercontent.com","client_secret":"x"}}"#).unwrap_err().to_string().contains("Desktop app"));
        assert!(parse_client_file("not json").is_err());
    }

    #[test]
    fn notices_when_email_reading_was_unticked() {
        assert!(granted("openid https://www.googleapis.com/auth/gmail.readonly"));
        assert!(!granted("openid https://www.googleapis.com/auth/userinfo.email"));
        assert!(!granted(""));
    }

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
        let t = redact("Hi Alex, reach me at alex@example.com or +1 (562) 555-0100.", &["Alex"]);
        assert_eq!(t, "Hi [me], reach me at [email] or [phone].");
    }

    async fn twin_setup() -> Db {
        let db = crate::db::open_memory().await.unwrap();
        for (id, title) in [("tw1", "Software Dev Engineer I - Security Platform (Irvine)"), ("tw2", "Software Engineer I, Payments (SF)")] {
            sqlx::query("INSERT INTO jobs (id, company, title, location, remote, url, source, description, first_seen, last_seen, content_hash) VALUES (?, 'Twitch', ?, '', 0, 'u', 'greenhouse', '', '2026-12-01', '2026-12-01', '')").bind(id).bind(title).execute(&db).await.unwrap();
            crate::commands::upsert_application(&db, id, "applied", None).await.unwrap();
        }
        db
    }
    async fn mail(db: &Db, id: &str, thread: &str, subject: &str, body: &str) {
        sqlx::query("INSERT INTO emails (id, thread_id, from_name, from_addr, subject, snippet, body, received_at, state) VALUES (?, ?, 'Twitch', 'no-reply@greenhouse.io', ?, '', ?, '2026-12-20T00:00:00Z', 'held')")
            .bind(id).bind(thread).bind(subject).bind(body).execute(db).await.unwrap();
    }
    async fn status_of(db: &Db, job: &str) -> String {
        sqlx::query_scalar("SELECT status FROM applications WHERE job_id = ?").bind(job).fetch_one(db).await.unwrap()
    }

    /// A rejection for one Twitch role must not touch the other Twitch application.
    #[tokio::test]
    async fn twin_roles_get_their_own_updates() {
        let db = twin_setup().await;
        mail(&db, "r1", "t-pay", "Your application to Twitch", "Unfortunately, we will not be moving forward with your application for the Software Engineer I, Payments role.").await;
        apply(&db, "r1", Kind::Rejected, Some("Twitch"), None, "2026-12-20T00:00:00Z", "s", "email").await.unwrap();
        assert_eq!(status_of(&db, "tw2").await, "rejected");
        assert_eq!(status_of(&db, "tw1").await, "applied");
    }

    /// Nothing says which role: held with both as choices; the user's choice is what's applied.
    #[tokio::test]
    async fn unclear_twin_is_held_then_user_chooses() {
        let db = twin_setup().await;
        mail(&db, "u1", "t-x", "Twitch: an update", "Hi Alex, unfortunately we will not be moving forward at this time.").await;
        let r = apply(&db, "u1", Kind::Rejected, Some("Twitch"), None, "2026-12-20T00:00:00Z", "s", "email").await.unwrap();
        assert!(r.application_id.is_none());
        let (state, cands): (String, Option<String>) = sqlx::query_as("SELECT state, candidates FROM emails WHERE id = 'u1'").fetch_one(&db).await.unwrap();
        assert_eq!(state, "held");
        assert_eq!(serde_json::from_str::<Vec<String>>(&cands.unwrap()).unwrap().len(), 2);
        assert_eq!(status_of(&db, "tw1").await, "applied");
        assert_eq!(status_of(&db, "tw2").await, "applied");
        let pay: String = sqlx::query_scalar("SELECT id FROM applications WHERE job_id = 'tw2'").fetch_one(&db).await.unwrap();
        apply_to(&db, "u1", Kind::Rejected, Some("Twitch"), None, "2026-12-20T00:00:00Z", "s", "user", Some(&pay)).await.unwrap();
        assert_eq!(status_of(&db, "tw2").await, "rejected");
        assert_eq!(status_of(&db, "tw1").await, "applied");
        let (state, cands): (String, Option<String>) = sqlx::query_as("SELECT state, candidates FROM emails WHERE id = 'u1'").fetch_one(&db).await.unwrap();
        assert_eq!(state, "user");
        assert!(cands.is_none());
    }

    /// A reply in the same thread stays with the application the thread started with, even when it names no role.
    #[tokio::test]
    async fn replies_follow_their_thread() {
        let db = twin_setup().await;
        mail(&db, "a1", "t-irv", "Thanks for applying to Twitch", "Thanks for applying to the Software Dev Engineer I - Security Platform role at Twitch.").await;
        apply(&db, "a1", Kind::Applied, Some("Twitch"), None, "2026-12-20T00:00:00Z", "s", "email").await.unwrap();
        mail(&db, "a2", "t-irv", "Re: Thanks for applying to Twitch", "Hi Alex, we'd love to schedule a phone screen. Share your availability.").await;
        apply(&db, "a2", Kind::Interview, Some("Twitch"), None, "2026-12-21T00:00:00Z", "s", "email").await.unwrap();
        assert_eq!(status_of(&db, "tw1").await, "interviewing");
        assert_eq!(status_of(&db, "tw2").await, "applied");
    }
}
