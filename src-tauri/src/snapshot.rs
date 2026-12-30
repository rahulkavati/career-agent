//! A developer tool: saves the structure of the form open in the in-app browser, so a site's fields can be studied
//! and turned into a test page. Nothing personal is kept: every value is reduced to its shape ("+9 (999) 999-9999",
//! "Xxxx Xxxxx"), and your profile's details are blanked wherever they appear as text.

use crate::error::{msg, Result};
use crate::model::Profile;
use crate::commands::AppState;
use tauri::{AppHandle, Manager};

const SNAPSHOT_JS: &str = include_str!("snapshot.js");

/// Folder the snapshots go to: `form-snapshots` beside the source in development builds, Downloads otherwise.
fn folder() -> std::path::PathBuf {
    if cfg!(debug_assertions) {
        return std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("form-snapshots");
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from);
    home.map(|h| h.join("Downloads")).unwrap_or_else(std::env::temp_dir).join("Career Agent form snapshots")
}

/// Strings to blank out of page text: your name, email, phone, address and links.
fn private_words(p: &Profile) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |s: &str| {
        let s = s.trim();
        if s.chars().count() >= 3 {
            out.push(s.to_string());
        }
    };
    for part in p.name.split_whitespace() {
        add(part);
    }
    add(&p.name);
    add(&p.email);
    add(&p.phone);
    add(&p.address);
    add(&p.postal);
    for part in p.location.split(',') {
        add(part);
    }
    for l in &p.links {
        add(l);
    }
    let digits: String = p.phone.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 7 {
        out.push(digits.clone());
        out.push(digits[digits.len() - 10.min(digits.len())..].to_string());
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.len()));
    out.dedup();
    out
}

#[tauri::command]
pub async fn save_page_structure(app: AppHandle) -> Result<String> {
    let st = app.state::<AppState>();
    let profile: Profile = sqlx::query_scalar::<_, String>("SELECT data FROM profile WHERE id = 1")
        .fetch_optional(&st.db)
        .await?
        .and_then(|d| serde_json::from_str(&d).ok())
        .unwrap_or_default();
    let w = app.get_webview(crate::browser::LABEL).ok_or_else(|| msg("Open a job's application in Career Agent first."))?;
    let js = format!("({SNAPSHOT_JS})({})", serde_json::to_string(&private_words(&profile))?);
    let v = crate::browser::eval_value(&w, js, 15).await?;
    let html = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
    if html.len() < 50 {
        return Err(msg("The page didn't answer. Wait for it to finish loading and try again."));
    }
    let dir = folder();
    std::fs::create_dir_all(&dir)?;
    let url = w.url().map(|u| u.host_str().unwrap_or("page").to_string()).unwrap_or_else(|_| "page".into());
    let name = format!("{}-{}.html", url.replace(['.', ':'], "-"), chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let path = dir.join(name);
    std::fs::write(&path, html)?;
    tracing::info!("saved page structure to {}", path.display());
    Ok(path.display().to_string())
}
