//! Development builds only: a command folder that lets a test driver run Career Agent the way a person does,
//! without the screen. Each `dev-bridge/in/<id>.json` ({"cmd": ..., ...}) is answered in `dev-bridge/out/<id>.json`
//! and then removed. The folder sits beside the source, so release builds never have it.
//!
//! Commands: ping · sql (read-only SELECT) · open {jobId, apply} · run {jobId} · eval {js} · snapshot ·
//! tailor {jobId} · resume_status {id, status} · answer {key, question, value} · confirm_submitted {jobId} ·
//! browser_url · go {action}

use crate::commands::AppState;
use serde_json::{json, Value};
use sqlx::{Column, Row, TypeInfo};
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

fn root() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("dev-bridge")
}

pub fn start(app: AppHandle) {
    if !cfg!(debug_assertions) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let (inbox, outbox) = (root().join("in"), root().join("out"));
        let _ = std::fs::create_dir_all(&inbox);
        let _ = std::fs::create_dir_all(&outbox);
        tracing::info!("dev bridge listening in {}", inbox.display());
        loop {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let Ok(dir) = std::fs::read_dir(&inbox) else { continue };
            let mut files: Vec<PathBuf> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
            files.sort();
            for path in files {
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                let _ = std::fs::remove_file(&path);
                let id = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let req: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                let app2 = app.clone();
                let out = outbox.join(format!("{id}.json"));
                // Each command runs on its own, so a slow one (tailoring) doesn't hold the rest.
                tauri::async_runtime::spawn(async move {
                    let started = std::time::Instant::now();
                    let res = handle(&app2, &req).await;
                    let body = match res {
                        Ok(v) => json!({ "ok": true, "result": v, "ms": started.elapsed().as_millis() as u64 }),
                        Err(e) => json!({ "ok": false, "error": e, "ms": started.elapsed().as_millis() as u64 }),
                    };
                    let tmp = out.with_extension("tmp");
                    if std::fs::write(&tmp, serde_json::to_vec_pretty(&body).unwrap_or_default()).is_ok() {
                        let _ = std::fs::rename(&tmp, &out);
                    }
                });
            }
        }
    });
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string()
}

async fn handle(app: &AppHandle, req: &Value) -> std::result::Result<Value, String> {
    let st = app.state::<AppState>();
    let e = |x: crate::error::AppError| x.to_string();
    match req.get("cmd").and_then(|c| c.as_str()).unwrap_or("") {
        "ping" => Ok(json!("pong")),
        "sql" => {
            let q = s(req, "q");
            let head = q.trim_start().to_lowercase();
            if !(head.starts_with("select") || head.starts_with("with")) || q.contains(';') {
                return Err("read-only: one SELECT only".into());
            }
            let rows = sqlx::query(sqlx::AssertSqlSafe(q.clone())).fetch_all(&st.db).await.map_err(|x| x.to_string())?;
            let mut out = Vec::new();
            for r in rows {
                let mut o = serde_json::Map::new();
                for (i, c) in r.columns().iter().enumerate() {
                    let v = match c.type_info().name() {
                        "INTEGER" | "BOOLEAN" => r.try_get::<Option<i64>, _>(i).ok().flatten().map(Value::from),
                        "REAL" => r.try_get::<Option<f64>, _>(i).ok().flatten().map(Value::from),
                        _ => r.try_get::<Option<String>, _>(i).ok().flatten().map(Value::from)
                            .or_else(|| r.try_get::<Option<i64>, _>(i).ok().flatten().map(Value::from))
                            .or_else(|| r.try_get::<Option<f64>, _>(i).ok().flatten().map(Value::from)),
                    };
                    o.insert(c.name().to_string(), v.unwrap_or(Value::Null));
                }
                out.push(Value::Object(o));
            }
            Ok(Value::Array(out))
        }
        // Opens a job in the in-app browser as the floating button does; with apply, Auto-apply starts.
        "open" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
            }
            app.emit_to("main", "quick-open", json!({ "jobId": s(req, "jobId"), "apply": req.get("apply").and_then(|x| x.as_bool()).unwrap_or(true), "browse": true }))
                .map_err(|x| x.to_string())?;
            Ok(json!("opening"))
        }
        "run" => {
            let run = crate::apply::apply_run_for_job(st.clone(), s(req, "jobId")).await.map_err(e)?;
            Ok(serde_json::to_value(run).unwrap_or(Value::Null))
        }
        "eval" => {
            let w = app.get_webview(crate::browser::LABEL).ok_or("the browser isn't open")?;
            let secs = req.get("secs").and_then(|x| x.as_u64()).unwrap_or(10);
            crate::browser::eval_value(&w, s(req, "js"), secs).await.map_err(e)
        }
        "browser_url" => {
            let w = app.get_webview(crate::browser::LABEL).ok_or("the browser isn't open")?;
            Ok(json!(w.url().map(|u| u.to_string()).unwrap_or_default()))
        }
        "go" => crate::browser::browser_go(app.clone(), s(req, "action")).map(|_| json!("ok")).map_err(e),
        "snapshot" => crate::snapshot::save_page_structure(app.clone()).await.map(Value::from).map_err(e),
        "tailor" => {
            let row = crate::commands::resume_tailor(st.clone(), s(req, "jobId")).await.map_err(e)?;
            Ok(serde_json::to_value(row).unwrap_or(Value::Null))
        }
        "resume_status" => crate::commands::resume_set_status(st.clone(), s(req, "id"), s(req, "status")).await.map(|_| json!("ok")).map_err(e),
        "answer" => {
            sqlx::query("INSERT INTO answers (key, question, value) VALUES (?, ?, ?) ON CONFLICT(key) DO UPDATE SET question = excluded.question, value = excluded.value")
                .bind(s(req, "key")).bind(s(req, "question")).bind(s(req, "value"))
                .execute(&st.db).await.map_err(|x| x.to_string())?;
            Ok(json!("saved"))
        }
        "confirm_submitted" => {
            let aps = app.state::<crate::apply::ApplyState>();
            crate::apply::apply_confirm_submitted(app.clone(), st.clone(), aps, s(req, "jobId")).await.map(|_| json!("ok")).map_err(e)
        }
        // Reads full postings for likely matches and scores everything again (what a job search does after fetching).
        "details" => {
            let n = crate::scan::fetch_details(&st.db, &st.http, &|m: String| tracing::info!("{m}")).await.map_err(e)?;
            let r = crate::scan::rescore(&st.db).await.map_err(e)?;
            Ok(json!({ "detailsRead": n, "rescored": r }))
        }
        // Copies your uploaded resume file into the bridge folder (to compare formats).
        "copy_original" => {
            let f = crate::commands::original_resume(st.clone()).await.map_err(e)?.ok_or("no original resume")?;
            let to = root().join(format!("original-{}", f.file_name));
            std::fs::copy(&f.path, &to).map_err(|x| x.to_string())?;
            Ok(json!(to.display().to_string()))
        }
        // Writes a resume version as the Word file an application would attach, in a given style.
        "export_resume" => {
            let content: String = sqlx::query_scalar("SELECT content FROM resumes WHERE id = ?").bind(s(req, "id")).fetch_one(&st.db).await.map_err(|x| x.to_string())?;
            let p: crate::model::Profile = serde_json::from_str(&content).map_err(|x| x.to_string())?;
            let to = root().join(format!("{}.docx", s(req, "name")));
            crate::resume::export_docx(&p, &s(req, "template"), &to).map_err(e)?;
            Ok(json!(to.display().to_string()))
        }
        // Sets the given top-level parts of the profile (others unchanged), as a profile edit would.
        "profile_merge" => {
            let cur: String = sqlx::query_scalar("SELECT data FROM profile WHERE id = 1").fetch_one(&st.db).await.map_err(|x| x.to_string())?;
            let mut v: Value = serde_json::from_str(&cur).map_err(|x| x.to_string())?;
            let parts = req.get("profile").and_then(|x| x.as_object()).ok_or("profile: object")?;
            for (k, val) in parts {
                v[k] = val.clone();
            }
            let p: crate::model::Profile = serde_json::from_value(v).map_err(|x| x.to_string())?;
            sqlx::query("UPDATE profile SET data = ?, updated_at = ? WHERE id = 1").bind(serde_json::to_string(&p).map_err(|x| x.to_string())?).bind(crate::db::now()).execute(&st.db).await.map_err(|x| x.to_string())?;
            Ok(json!("saved"))
        }
        // Adds a job from its posting link, as "Add a job from a link" does.
        "link_add" => {
            let j = crate::quick::add_from_link(&st.db, &st.http, &s(req, "url")).await.map_err(e)?;
            let _ = app.emit("jobs-changed", ());
            serde_json::to_value(j).map_err(|x| x.to_string())
        }
        // Files a job's application under "Added by you".
        "mark_manual" => {
            sqlx::query("UPDATE applications SET source = 'manual' WHERE job_id = ?").bind(s(req, "jobId")).execute(&st.db).await.map_err(|x| x.to_string())?;
            let _ = app.emit("applications-changed", ());
            Ok(json!("ok"))
        }
        // Fetches one posting's description the way a job search does, without saving it.
        "detail" => {
            let (url, ats, slug): (String, Option<String>, Option<String>) = sqlx::query_as("SELECT j.url, c.ats, c.slug FROM jobs j LEFT JOIN companies c ON c.id = j.company_id WHERE j.id = ?")
                .bind(s(req, "jobId")).fetch_one(&st.db).await.map_err(|x| x.to_string())?;
            let id = s(req, "jobId");
            let ext = id.splitn(3, ':').nth(2).unwrap_or("").to_string();
            match crate::sources::fetch_detail(&st.http, ats.as_deref().unwrap_or("newgrad"), slug.as_deref().unwrap_or(""), &ext, &url).await {
                Ok(d) => Ok(json!({ "chars": d.len(), "head": d.chars().take(300).collect::<String>() })),
                Err(crate::sources::FetchError::NotFound) => Err("not found".into()),
                Err(crate::sources::FetchError::Other(e)) => Err(e),
            }
        }
        // Changes preference values (e.g. {"maxAgeDays": 21}) as the Preferences screen would, then rescores.
        "prefs" => {
            let mut v = serde_json::to_value(crate::scan::settings(&st.db).await.map_err(e)?).map_err(|x| x.to_string())?;
            for (k, val) in req.get("set").and_then(|x| x.as_object()).ok_or("set: object")? {
                v["prefs"][k] = val.clone();
            }
            let new: crate::model::Settings = serde_json::from_value(v).map_err(|x| x.to_string())?;
            crate::db::set(&st.db, "settings", &new).await.map_err(e)?;
            let _ = app.emit("settings-changed", &new);
            let n = crate::scan::rescore(&st.db).await.map_err(e)?;
            Ok(json!({ "rescored": n }))
        }
        // Saves a resume version with the given content (a Profile), as making a version in Resumes does.
        "resume_add" => {
            let row = crate::commands::resume_create(st.clone(), s(req, "name"), None, s(req, "template")).await.map_err(e)?;
            let prof: crate::model::Profile = serde_json::from_value(req.get("profile").cloned().ok_or("profile: object")?).map_err(|x| x.to_string())?;
            let data = serde_json::to_string(&prof).map_err(|x| x.to_string())?;
            sqlx::query("UPDATE resumes SET content = ?, updated_at = ? WHERE id = ?").bind(&data).bind(crate::db::now()).bind(&row.id).execute(&st.db).await.map_err(|x| x.to_string())?;
            let _ = app.emit("resumes-changed", ());
            Ok(json!(row.id))
        }
        // Uses a resume for a target role (Settings → Resumes per role).
        "role_resume" => {
            let mut set = crate::scan::settings(&st.db).await.map_err(e)?;
            let role = s(req, "role");
            set.role_resumes.retain(|r| !r.role.eq_ignore_ascii_case(&role));
            set.role_resumes.push(crate::model::RoleResume { role, resume_id: Some(s(req, "resumeId")), template: s(req, "template") });
            crate::db::set(&st.db, "settings", &set).await.map_err(e)?;
            let _ = app.emit("settings-changed", &set);
            Ok(json!(set.role_resumes.len()))
        }
        // Runs JavaScript in the app's own window (layout checks in the native webview) and returns its value.
        "main_eval" => {
            let w = app.get_webview("main").ok_or("the main window isn't open")?;
            let secs = req.get("secs").and_then(|x| x.as_u64()).unwrap_or(10);
            crate::browser::eval_value(&w, s(req, "js"), secs).await.map_err(e)
        }
        // Resizes the app window (logical pixels), for checking layouts at the supported sizes.
        "main_size" => {
            let w = app.get_webview_window("main").ok_or("the main window isn't open")?;
            let (wd, ht) = (req.get("w").and_then(|x| x.as_f64()).unwrap_or(1280.0), req.get("h").and_then(|x| x.as_f64()).unwrap_or(820.0));
            w.set_size(tauri::LogicalSize::new(wd, ht)).map_err(|x| x.to_string())?;
            Ok(json!([wd, ht]))
        }
        other => Err(format!("unknown command {other}")),
    }
}
