//! The in-app browser: a second webview inside the main window where job postings open and the agent fills
//! application forms while the user watches. Pages in it are ordinary websites: they get no access to the app's
//! commands (no capability covers them). The agent talks to the page only by running its own script in it.
use crate::commands::{AppState, Answer, job_get, upload_file_for_job};
use crate::db;
use crate::error::{Result, msg};
use crate::scan;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State, WebviewBuilder, WebviewUrl};

pub const LABEL: &str = "agent";
/// Passkeys need a permission Apple gives only to full web browsers, so in this embedded browser a passkey request
/// would wait forever (Google's sign-in hangs on it). Tell sites plainly that passkeys aren't available here, the way a
/// browser without them would: they then offer the password or "Try another way" straight away. Nothing else changes.
const NO_PASSKEYS_JS: &str = r#"(function(){try{
  var deny=function(){return Promise.reject(new DOMException("Passkeys aren't available in this browser.","NotAllowedError"));};
  if(window.PublicKeyCredential){
    try{PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable=function(){return Promise.resolve(false);};}catch(e){}
    try{PublicKeyCredential.isConditionalMediationAvailable=function(){return Promise.resolve(false);};}catch(e){}
  }
  if(navigator.credentials){
    var g=navigator.credentials.get.bind(navigator.credentials), c=navigator.credentials.create.bind(navigator.credentials);
    navigator.credentials.get=function(o){return o&&o.publicKey?deny():g(o);};
    navigator.credentials.create=function(o){return o&&o.publicKey?deny():c(o);};
  }
}catch(e){}})();"#;
const FILL_JS: &str = include_str!("autofill.js");
/// Reads the fill's live progress from the page.
pub const POLL_JS: &str = "(function(){var S=window.__ca;if(!S)return null;return JSON.stringify({state:S.state,i:S.i,total:S.total,current:S.current,fields:S.fields,submit:S.submit,formFound:S.formFound,url:location.href,rev:S.rev||0,error:S.error||null});})()";
/// Reads every filled field back from the page and returns the corrected list.
pub const VERIFY_JS: &str = "(function(){return window.__caVerify?window.__caVerify():null})()";

#[derive(Default)]
pub struct BrowserState {
    pub job: Mutex<Option<String>>,
    pub resume_name: Mutex<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PageState {
    url: String,
    title: String,
    loading: bool,
}

#[derive(Deserialize, Clone, Copy)]
pub struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Opens postings where the application form is: Lever and Ashby keep it on a separate page, and Greenhouse
/// postings often live inside a company page that frames the form from another site.
pub async fn apply_url(st: &AppState, job_id: &str, url: &str) -> String {
    let mut parts = job_id.splitn(3, ':');
    let (source, company, ext) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    match source {
        "lever" if !url.ends_with("/apply") => format!("{}/apply", url.trim_end_matches('/')),
        "ashby" if !url.contains("/application") => format!("{}/application", url.trim_end_matches('/')),
        "greenhouse" => {
            let slug: Option<String> = sqlx::query_scalar("SELECT slug FROM companies WHERE id = ?").bind(company.parse::<i64>().unwrap_or(-1)).fetch_optional(&st.db).await.ok().flatten();
            match slug {
                // The embeddable form page: posting and application together, and never redirected to the company's own
                // site (where the form would sit in a cross-site frame that autofill can't reach).
                Some(slug) if !ext.is_empty() => format!("https://job-boards.greenhouse.io/embed/job_app?for={slug}&token={ext}"),
                _ => url.to_string(),
            }
        }
        _ => url.to_string(),
    }
}

fn emit_state(app: &AppHandle, url: String, title: String, loading: bool) {
    let _ = app.emit("browser-state", PageState { url, title, loading });
}

#[tauri::command]
pub async fn browser_open(app: AppHandle, st: State<'_, AppState>, bs: State<'_, BrowserState>, job_id: Option<String>, url: Option<String>, rect: Rect) -> Result<String> {
    let target = match (&job_id, url) {
        // Reopening a draft: the page it was last on, still bound to its job.
        (Some(_), Some(u)) => u,
        (Some(id), None) => {
            let job = job_get(st.clone(), id.clone()).await?;
            apply_url(&st, id, &job.url).await
        }
        (None, Some(u)) => u,
        _ => return Err(msg("Nothing to open.")),
    };
    let parsed: tauri::Url = target.parse().map_err(|_| msg("That link isn't valid."))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(msg("Only web pages can open here."));
    }
    *bs.job.lock().map_err(|_| msg("lock"))? = job_id;
    if let Some(w) = app.get_webview(LABEL) {
        w.navigate(parsed)?;
        w.set_position(LogicalPosition::new(rect.x, rect.y))?;
        w.set_size(LogicalSize::new(rect.w, rect.h))?;
        w.show()?;
        return Ok(target);
    }
    let window = app.get_window("main").ok_or_else(|| msg("Main window not found"))?;
    let a1 = app.clone();
    let a2 = app.clone();
    let builder = WebviewBuilder::new(LABEL, WebviewUrl::External(parsed)).initialization_script(NO_PASSKEYS_JS);
    // The page is drawn by the system's WebKit (Safari's engine) on macOS. Say so the way Safari does: some sign-in
    // pages (Google's among them) refuse browsers that don't name themselves.
    #[cfg(target_os = "macos")]
    let builder = builder.user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15");
    let builder = builder
        .on_page_load(move |w, p| {
            let loading = matches!(p.event(), tauri::webview::PageLoadEvent::Started);
            let title = if loading { String::new() } else { w.url().map(|_| String::new()).unwrap_or_default() };
            emit_state(&a1, p.url().to_string(), title, loading);
        })
        .on_document_title_changed(move |w, title| {
            emit_state(&a2, w.url().map(|u| u.to_string()).unwrap_or_default(), title, false);
        })
        // Only web pages: no file://, no custom schemes, no app pages.
        .on_navigation(|u| matches!(u.scheme(), "https" | "http" | "about" | "blob" | "data"))
        // Links that would open a new window open here instead.
        .on_new_window({
            let app = app.clone();
            move |u, _| {
                if let Some(w) = app.get_webview(LABEL) {
                    if matches!(u.scheme(), "https" | "http") {
                        let _ = w.navigate(u);
                    }
                }
                tauri::webview::NewWindowResponse::Deny
            }
        });
    window.add_child(builder, LogicalPosition::new(rect.x, rect.y), LogicalSize::new(rect.w, rect.h))?;
    Ok(target)
}

#[tauri::command]
pub fn browser_bounds(app: AppHandle, rect: Rect) -> Result<()> {
    if let Some(w) = app.get_webview(LABEL) {
        w.set_position(LogicalPosition::new(rect.x, rect.y))?;
        w.set_size(LogicalSize::new(rect.w.max(1.0), rect.h.max(1.0)))?;
    }
    Ok(())
}

#[tauri::command]
pub fn browser_visible(app: AppHandle, visible: bool) -> Result<()> {
    if let Some(w) = app.get_webview(LABEL) {
        if visible { w.show()?; } else { w.hide()?; }
    }
    Ok(())
}

#[tauri::command]
pub fn browser_close(app: AppHandle, bs: State<'_, BrowserState>) -> Result<()> {
    if let Some(w) = app.get_webview(LABEL) {
        w.close()?;
    }
    *bs.job.lock().map_err(|_| msg("lock"))? = None;
    Ok(())
}

#[tauri::command]
pub fn browser_go(app: AppHandle, action: String) -> Result<()> {
    let w = app.get_webview(LABEL).ok_or_else(|| msg("The browser isn't open."))?;
    match action.as_str() {
        "back" => w.eval("history.back()")?,
        "forward" => w.eval("history.forward()")?,
        "reload" => w.reload()?,
        // Open an address (only web pages), e.g. the job system's own form page.
        a if a.starts_with("https://") || a.starts_with("http://") => w.navigate(a.parse().map_err(|_| msg("Not a web address"))?)?,
        _ => return Err(msg("Unknown action")),
    }
    Ok(())
}

#[tauri::command]
pub fn browser_url(app: AppHandle) -> Result<String> {
    let w = app.get_webview(LABEL).ok_or_else(|| msg("The browser isn't open."))?;
    Ok(w.url()?.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FillData {
    first: String,
    last: String,
    full: String,
    email: String,
    phone: String,
    location: String,
    address: String,
    postal: String,
    skills: Vec<String>,
    linkedin: String,
    github: String,
    website: String,
    company: String,
    title: String,
    school: String,
    degree: String,
    field: String,
    grad: String,
    answers: Vec<Answer>,
    /// Every job and school on the profile, newest first, for forms that ask for each one (Workday's My Experience).
    experience: Vec<FillJob>,
    education: Vec<crate::model::Education>,
    file: Option<FillFile>,
    /// Skip the pauses that let you watch each field fill.
    fast: bool,
    /// Your visa status in words ("F-1 OPT"), from Preferences, for choosing among several kinds of "Yes".
    visa_status: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FillJob {
    title: String,
    company: String,
    location: String,
    start: String,
    end: String,
    description: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FillFile {
    name: String,
    mime: String,
    b64: String,
}

/// Builds the fill script for the job open in the browser: profile, saved answers and the resume chosen for this
/// job. Returns the script and the resume's name. The script never submits.
pub async fn fill_script(app: &AppHandle, st: &State<'_, AppState>, job_id: Option<&str>) -> Result<(String, String)> {
    let profile = scan::load_profile(&st.db).await?.ok_or_else(|| msg("Import your resume first."))?;
    let answers: Vec<Answer> = sqlx::query_as("SELECT key, question, value FROM answers WHERE value != '' ORDER BY rowid").fetch_all(&st.db).await?;
    let (file, resume_name) = match job_id {
        Some(id) => {
            let job = job_get(st.clone(), id.to_string()).await?;
            match upload_file_for_job(app, &job.id, &job.title).await {
                Ok((name, mime, bytes, rname)) => (Some(FillFile { name, mime, b64: base64::engine::general_purpose::STANDARD.encode(bytes) }), rname),
                Err(e) => {
                    tracing::warn!("no resume file to attach: {e}");
                    (None, String::new())
                }
            }
        }
        None => (None, String::new()),
    };
    let link = |k: &str| profile.links.iter().find(|l| l.to_lowercase().contains(k)).cloned().unwrap_or_default();
    let website = profile.links.iter().find(|l| { let l = l.to_lowercase(); !l.contains("linkedin") && !l.contains("github") }).cloned().unwrap_or_default();
    let mut names = profile.name.split_whitespace();
    let first = names.next().unwrap_or("").to_string();
    let last = names.last().unwrap_or("").to_string();
    let edu = profile.education.first().cloned().unwrap_or_default();
    let cur = profile.experience.first().cloned().unwrap_or_default();
    let data = FillData {
        first, last, full: profile.name.clone(), email: profile.email.clone(), phone: profile.phone.clone(), location: profile.location.clone(),
        address: profile.address.clone(), postal: profile.postal.clone(), skills: profile.skills.clone(),
        linkedin: link("linkedin"), github: link("github"), website,
        company: if cur.end.to_lowercase().contains("present") { cur.company.clone() } else { String::new() },
        title: profile.headline.clone(), school: edu.school, degree: edu.degree, field: edu.field, grad: edu.end,
        answers, file,
        experience: profile.experience.iter().take(5).map(|x| FillJob {
            title: x.title.clone(), company: x.company.clone(), location: x.location.clone(), start: x.start.clone(), end: x.end.clone(),
            description: x.bullets.iter().map(|b| format!("• {b}")).collect::<Vec<_>>().join("\n"),
        }).collect(),
        education: recent_first(&profile.education).into_iter().take(3).collect(),
        fast: scan::settings(&st.db).await.map(|s| s.apply.speed == "fast").unwrap_or(false),
        visa_status: scan::settings(&st.db).await.map(|s| match s.prefs.work_auth.as_str() {
            "opt" => "F-1 OPT", "stem_opt" => "F-1 STEM OPT", "h1b" => "H-1B", "cpt" => "F-1 CPT", "tn" => "TN", "green_card" => "Green card", "citizen" => "US citizen", _ => "",
        }.to_string()).unwrap_or_default(),
    };
    Ok((fill_script_from(&serde_json::to_value(&data)?), resume_name))
}

/// The fill script for already-assembled data (also used by tests against the synthetic portal).
pub fn fill_script_from(data: &serde_json::Value) -> String {
    format!("({FILL_JS})({})", data)
}

/// Fills the open application form from the profile and saved answers, attaches the resume chosen for this job,
/// and reports field by field. It never submits. (One page at a time; the apply coordinator drives multi-page forms.)
#[tauri::command]
pub async fn autofill_run(app: AppHandle, st: State<'_, AppState>, bs: State<'_, BrowserState>) -> Result<String> {
    let w = app.get_webview(LABEL).ok_or_else(|| msg("Open a posting first."))?;
    let job_id = bs.job.lock().map_err(|_| msg("lock"))?.clone();
    let (script, resume_name) = fill_script(&app, &st, job_id.as_deref()).await?;
    let started = eval_value(&w, script, 20).await?;
    *bs.resume_name.lock().map_err(|_| msg("lock"))? = resume_name;
    if started.as_str() == Some("none") {
        return Ok("none".into());
    }
    if let Some(src) = started.as_str().and_then(|x| x.strip_prefix("frame:")) {
        return Ok(format!("frame:{src}"));
    }
    if let Some(id) = &job_id {
        db::log(&st.db, "apply", format!("Started filling the application form for {id}.")).await;
    }
    Ok("started".into())
}

/// Runs a script in the page and returns its value, decoded the same way on every platform.
pub async fn eval_value(w: &tauri::Webview, js: String, secs: u64) -> Result<serde_json::Value> {
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let tx = Mutex::new(Some(tx));
    w.eval_with_callback(js, move |res| {
        if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
            let _ = tx.send(res);
        }
    })?;
    let raw = tokio::time::timeout(std::time::Duration::from_secs(secs), rx).await.map_err(|_| msg("The page didn't answer. It may still be loading."))?.map_err(|_| msg("The page closed."))?;
    // WebKit returns the JSON value; WebView2 returns it as a JSON-encoded string.
    let mut v: serde_json::Value = serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
    if let Some(s) = v.as_str() {
        if let Ok(inner) = serde_json::from_str::<serde_json::Value>(s) {
            if inner.is_object() || inner.is_array() {
                v = inner;
            }
        }
    }
    Ok(v)
}

/// Education, most recent first (still studying, then the latest graduation): forms list it that way, and an
/// "Education 1" block means the latest one. Entries without a year keep their order, after the dated ones.
fn recent_first(list: &[crate::model::Education]) -> Vec<crate::model::Education> {
    let year = |e: &crate::model::Education| -> i32 {
        let t = e.end.to_lowercase();
        if t.contains("present") || t.contains("current") || t.contains("now") || t.contains("expected") {
            return 9999;
        }
        regex::Regex::new(r"(19|20)\d{2}").ok().and_then(|re| re.find(&t).and_then(|m| m.as_str().parse().ok())).unwrap_or(0)
    };
    let mut v: Vec<_> = list.iter().cloned().enumerate().collect();
    v.sort_by(|(i, a), (j, b)| year(b).cmp(&year(a)).then(i.cmp(j)));
    v.into_iter().map(|(_, e)| e).collect()
}

#[cfg(test)]
mod recent_tests {
    use super::recent_first;
    use crate::model::Education;
    #[test]
    fn masters_before_bachelors() {
        let e = |d: &str, end: &str| Education { degree: d.into(), end: end.into(), ..Default::default() };
        let got = recent_first(&[e("B.Tech", "May 2022"), e("M.S.", "Dec 2026"), e("Diploma", "")]);
        assert_eq!(got.iter().map(|x| x.degree.as_str()).collect::<Vec<_>>(), ["M.S.", "B.Tech", "Diploma"]);
        let got = recent_first(&[e("B.S.", "2019"), e("M.S.", "Expected May 2027")]);
        assert_eq!(got[0].degree, "M.S.");
    }
}

/// The fill's live progress: which field it is on and every field done so far.
#[tauri::command]
pub async fn autofill_poll(app: AppHandle, bs: State<'_, BrowserState>) -> Result<String> {
    let w = app.get_webview(LABEL).ok_or_else(|| msg("The browser isn't open."))?;
    let v = eval_value(&w, POLL_JS.into(), 5).await?;
    let mut v = if let Some(s) = v.as_str() { serde_json::from_str(s).unwrap_or(serde_json::Value::Null) } else { v };
    if v.is_object() {
        v["resumeName"] = serde_json::Value::String(bs.resume_name.lock().map_err(|_| msg("lock"))?.clone());
    }
    Ok(v.to_string())
}

/// Puts one answer into one field on the page (an answer the user gave in the panel).
#[tauri::command]
pub async fn autofill_set(app: AppHandle, id: String, value: String) -> Result<()> {
    let w = app.get_webview(LABEL).ok_or_else(|| msg("The browser isn't open."))?;
    let js = format!("(function(){{if(window.__caSet){{window.__caSet({},{});return true}}return false}})()", serde_json::to_string(&id)?, serde_json::to_string(&value)?);
    let v = eval_value(&w, js, 5).await?;
    if v.as_bool() == Some(false) {
        return Err(msg("The form changed. Press Fill again."));
    }
    Ok(())
}

/// Scrolls the page to one field so the user can fill it.
#[tauri::command]
pub async fn autofill_focus(app: AppHandle, id: String) -> Result<()> {
    let w = app.get_webview(LABEL).ok_or_else(|| msg("The browser isn't open."))?;
    let _ = eval_value(&w, format!("(function(){{return window.__caFocus?window.__caFocus({}):false}})()", serde_json::to_string(&id)?), 5).await?;
    Ok(())
}

/// Stops a fill that is running. Fields already filled stay filled.
#[tauri::command]
pub async fn autofill_stop(app: AppHandle) -> Result<()> {
    let w = app.get_webview(LABEL).ok_or_else(|| msg("The browser isn't open."))?;
    let _ = eval_value(&w, "(function(){if(window.__ca)window.__ca.stop=true;return true})()".into(), 5).await?;
    Ok(())
}

/// Whether Career Agent's browser is signed in to Google (it only looks for Google's sign-in cookie by name; it never
/// reads a cookie's value). The browser shares one website store with the app, so this works with the browser closed.
#[tauri::command]
pub async fn google_session(app: AppHandle) -> Result<bool> {
    let w = match app.get_webview(LABEL) {
        Some(w) => w,
        None => app.get_webview("main").ok_or_else(|| msg("Main window not found"))?,
    };
    let cookies = tokio::task::spawn_blocking(move || w.cookies()).await.map_err(|_| msg("cookies"))??;
    Ok(cookies.iter().any(|c| c.domain().map(|d| sends_to(d, "accounts.google.com")).unwrap_or(false) && matches!(c.name(), "SID" | "__Secure-1PSID" | "__Secure-3PSID" | "LSID")))
}

#[derive(Serialize, Deserialize, Clone)]
pub struct GoogleAccount {
    pub email: String,
}

const GOOGLE_ACCOUNTS_KEY: &str = "google_browser_accounts";

/// The Google accounts signed in to Career Agent's browser: the addresses Google's own account page showed there,
/// kept on this computer, and only while the browser still holds a Google sign-in.
#[tauri::command]
pub async fn google_accounts(app: AppHandle, st: State<'_, AppState>) -> Result<Vec<GoogleAccount>> {
    if !google_session(app).await? {
        let _ = db::set(&st.db, GOOGLE_ACCOUNTS_KEY, &Vec::<GoogleAccount>::new()).await;
        return Ok(vec![]);
    }
    let saved: Vec<GoogleAccount> = db::get(&st.db, GOOGLE_ACCOUNTS_KEY).await?.unwrap_or_default();
    Ok(if saved.is_empty() { vec![GoogleAccount { email: String::new() }] } else { saved })
}

/// Reads which Google accounts the page shows, when the browser is on Google's account or sign-in pages, and keeps
/// them. Signing out on Google's page clears them.
#[tauri::command]
pub async fn google_note_page(app: AppHandle, st: State<'_, AppState>) -> Result<Vec<GoogleAccount>> {
    let w = app.get_webview(LABEL).ok_or_else(|| msg("The browser isn't open."))?;
    let url = w.url()?;
    let host = url.host_str().unwrap_or("").to_string();
    if !matches!(host.as_str(), "myaccount.google.com" | "accounts.google.com" | "mail.google.com") {
        return google_accounts(app, st).await;
    }
    if url.path().to_lowercase().contains("logout") || !google_session(app.clone()).await? {
        db::set(&st.db, GOOGLE_ACCOUNTS_KEY, &Vec::<GoogleAccount>::new()).await?;
        return Ok(vec![]);
    }
    let v = eval_value(&w, "(function(){var t=(document.body&&document.body.innerText)||'';return JSON.stringify(t.match(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\\.[A-Za-z]{2,}/g)||[])})()".into(), 5).await?;
    let found: Vec<String> = match v {
        serde_json::Value::String(s) => serde_json::from_str(&s).unwrap_or_default(),
        serde_json::Value::Array(a) => a.into_iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        _ => vec![],
    };
    let mut saved: Vec<GoogleAccount> = db::get(&st.db, GOOGLE_ACCOUNTS_KEY).await?.unwrap_or_default();
    // Only Google's own account page names the signed-in account plainly; elsewhere just keep what we know.
    if host == "myaccount.google.com" {
        for e in emails_in(&found.join(" ")) {
            if !saved.iter().any(|a| a.email == e) {
                saved.push(GoogleAccount { email: e });
            }
        }
        db::set(&st.db, GOOGLE_ACCOUNTS_KEY, &saved).await?;
    }
    google_accounts(app, st).await
}

/// Whether a cookie set for `domain` is sent to `host` (".google.com" and "google.com" cover every Google host).
pub fn sends_to(domain: &str, host: &str) -> bool {
    let d = domain.trim_start_matches('.').to_lowercase();
    let h = host.to_lowercase();
    !d.is_empty() && (h == d || h.ends_with(&format!(".{d}")))
}

/// Email addresses in Google's account list, in order, without repeats.
pub fn emails_in(body: &str) -> Vec<String> {
    let re = regex::Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap();
    let mut out: Vec<String> = vec![];
    for m in re.find_iter(body) {
        let e = m.as_str().to_lowercase();
        if !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_signed_in_accounts_from_googles_list() {
        let body = r#")]}'\n["gaia.l.a.r",[["gaia.l.a",1,"Pat","pat.lee@example.com","https://x/photo.jpg",1,1,0,null,1,"1"],["gaia.l.a",1,"Work","Pat@Example.ORG","",1,1,0,null,1,"2"]]]"#;
        assert_eq!(super::emails_in(body), vec!["pat.lee@example.com", "pat@example.org"]);
        assert!(super::emails_in("[]").is_empty());
        assert!(super::sends_to(".google.com", "accounts.google.com"));
        assert!(super::sends_to("accounts.google.com", "accounts.google.com"));
        assert!(!super::sends_to("mail.google.com", "accounts.google.com"));
        assert!(!super::sends_to("evilgoogle.com", "accounts.google.com"));
    }
}
