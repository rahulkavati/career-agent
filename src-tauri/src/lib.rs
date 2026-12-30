mod mail_corpus;
mod search_eval;
mod ai;
mod apply;
mod assist;
mod dashboard;
mod providers;
mod browser;
mod commands;
mod db;
mod error;
mod hn;
mod learn;
mod quick;
mod snapshot;
mod devbridge;
mod matching;
mod gmail;
mod mailclass;
mod model;
mod normalize;
mod rank;
mod roles;
mod eval;
mod notify;
mod resume;
mod scan;
mod secrets;
mod sources;
mod tailor;

use commands::AppState;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tokio::sync::Mutex;

/// Logs go to the terminal in development and to a file the user can share when something goes wrong.
/// The file starts fresh once it passes 5 MB. Keys and resume text are never logged.
fn init_logging(path: &std::path::Path) {
    if std::fs::metadata(path).map(|m| m.len() > 5_000_000).unwrap_or(false) {
        let _ = std::fs::remove_file(path);
    }
    let file = std::fs::OpenOptions::new().create(true).append(true).open(path);
    match file {
        Ok(f) => {
            let _ = tracing_subscriber::fmt().with_ansi(false).with_target(false).with_writer(std::sync::Mutex::new(f)).try_init();
        }
        Err(_) => {
            let _ = tracing_subscriber::fmt().with_target(false).try_init();
        }
    }
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Career Agent", true, None::<&str>)?;
    let quick = MenuItem::with_id(app, "quick", "Apply to a job link…", true, Some("CmdOrCtrl+Shift+J"))?;
    let bubble = MenuItem::with_id(app, "bubble", "Show or hide floating button", true, None::<&str>)?;
    let scan = MenuItem::with_id(app, "scan", "Find jobs now", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "Pause or resume agent", true, None::<&str>)?;
    let snap = MenuItem::with_id(app, "snapshot", "Save page structure (for debugging)", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Career Agent", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &quick, &bubble, &sep2, &scan, &pause, &snap, &sep, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main").tooltip("Career Agent").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, e| match e.id.as_ref() {
        "open" => show_main(app),
        "quick" => quick_apply_shortcut(app),
        "bubble" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let st = app.state::<AppState>();
                if let Ok(s) = scan::settings(&st.db).await {
                    let show = s.ui.hide_bubble;
                    quick::set_bubble(&app, show);
                    let _ = commands::update_settings(&app, &st.db, |s| s.ui.hide_bubble = !show).await;
                }
            });
        }
        "scan" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = commands::start_scan(&app).await;
            });
        }
        "pause" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let st = app.state::<AppState>();
                if let Ok(mut s) = scan::settings(&st.db).await {
                    s.agent.paused = !s.agent.paused;
                    let _ = db::set(&st.db, "settings", &s).await;
                    let _ = tauri::Emitter::emit(&app, "settings-changed", &s);
                }
            });
        }
        "snapshot" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let text = match snapshot::save_page_structure(app.clone()).await {
                    Ok(path) => format!("Saved the page structure to {path}"),
                    Err(e) => e.to_string(),
                };
                use tauri_plugin_notification::NotificationExt;
                let _ = app.notification().builder().title("Career Agent").body(text).show();
            });
        }
        "quit" => app.exit(0),
        _ => {}
    })
    .on_tray_icon_event(|tray, e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            show_main(tray.app_handle());
        }
    })
    .build(app)?;
    Ok(())
}

/// ⌘⇧J (or the menu item): in a browser, apply to the page that's open there; anywhere else, open the floating
/// button's panel to paste or drop a link.
fn quick_apply_shortcut(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let tabs = quick::browser_tabs().await.unwrap_or_default();
        if let Some(t) = tabs.iter().find(|t| t.front) {
            let st = app.state::<AppState>();
            match quick::add_from_link(&st.db, &st.http, &t.url).await {
                Ok(j) => {
                    let _ = tauri::Emitter::emit(&app, "jobs-changed", ());
                    let _ = quick::quick_open(app.clone(), j.job_id, true).await;
                    return;
                }
                Err(e) => tracing::warn!("quick apply from the browser failed: {e}"),
            }
        }
        quick::set_bubble(&app, true);
        let _ = quick::bubble_expand(app.clone(), true);
        let _ = tauri::Emitter::emit_to(&app, "bubble", "bubble-open", ());
    });
}

/// Checks once a minute whether a scheduled scan is due. Missed scans while asleep become one catch-up scan.
#[allow(dead_code)]
fn start_scheduler(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        loop {
            let st = app.state::<AppState>();
            if !st.scanning.load(Ordering::SeqCst) {
                if let Ok(settings) = scan::settings(&st.db).await {
                    let last: Option<(i64, String)> = sqlx::query_as("SELECT id, finished_at FROM scans WHERE finished_at IS NOT NULL ORDER BY id DESC LIMIT 1")
                        .fetch_optional(&st.db).await.ok().flatten();
                    let last_time = last.as_ref().and_then(|l| chrono::DateTime::parse_from_rfc3339(&l.1).ok()).map(|d| d.with_timezone(&chrono::Utc));
                    if scan::scan_due(chrono::Local::now(), last_time, last.map(|l| l.0).unwrap_or(0), &settings) {
                        let _ = commands::start_scan(&app).await;
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(commands::Previews::default())
        .manage(browser::BrowserState::default())
        .manage(apply::ApplyState::default())
        // resume://localhost/<key> serves rendered resume pages (preview frames and the print window);
        // resume://localhost/original serves the user's own resume file.
        .register_asynchronous_uri_scheme_protocol("resume", |ctx, req, responder| {
            let app = ctx.app_handle().clone();
            let key = req.uri().path().trim_start_matches('/').to_string();
            tauri::async_runtime::spawn(async move {
                let resp = |status: u16, mime: &str, body: Vec<u8>| {
                    tauri::http::Response::builder()
                        .status(status)
                        .header("Content-Type", mime)
                        .header("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; font-src data:; img-src data:; script-src 'unsafe-inline'")
                        .header("Access-Control-Allow-Origin", "*")
                        .body(body)
                        .unwrap()
                };
                if key == "original" {
                    let st = app.state::<AppState>();
                    if let Ok(Some(f)) = db::get::<commands::OriginalFile>(&st.db, "original_resume").await {
                        if let Ok(bytes) = tokio::fs::read(&f.path).await {
                            responder.respond(resp(200, &f.mime, bytes));
                            return;
                        }
                    }
                    responder.respond(resp(404, "text/plain", b"Not found".to_vec()));
                    return;
                }
                let html = app.state::<commands::Previews>().0.lock().ok().and_then(|m| m.get(&key).cloned());
                match html {
                    Some(h) => responder.respond(resp(200, "text/html; charset=utf-8", h.into_bytes())),
                    None => responder.respond(resp(404, "text/plain", b"Not found".to_vec())),
                }
            });
        })
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(dir.join("logs"))?;
            init_logging(&dir.join("logs").join("career-agent.log"));
            tracing::info!(version = env!("CARGO_PKG_VERSION"), os = std::env::consts::OS, "Career Agent starting");
            let pool = tauri::async_runtime::block_on(db::open(&dir.join("career-agent.db")))?;
            tauri::async_runtime::block_on(scan::seed_companies(&pool))?;
            app.manage(AppState {
                db: pool,
                http: ai::http_client(),
                scanning: Arc::new(AtomicBool::new(false)),
                last_progress: Arc::new(Mutex::new(None)),
                import_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            });
            build_tray(app)?;
            devbridge::start(app.handle().clone());
            commands::start_gmail_autosync(app.handle().clone());
            // The floating button, unless hidden; and ⌘⇧J from anywhere.
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let st = handle.state::<AppState>();
                    let hidden = scan::settings(&st.db).await.map(|s| s.ui.hide_bubble).unwrap_or(false);
                    if !hidden {
                        let h = handle.clone();
                        let _ = handle.run_on_main_thread(move || quick::set_bubble(&h, true));
                    }
                });
                use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
                if let Err(e) = app.global_shortcut().on_shortcut("CmdOrCtrl+Shift+J", |app, _sc, ev| {
                    if ev.state() == ShortcutState::Pressed {
                        quick_apply_shortcut(app);
                    }
                }) {
                    tracing::warn!("couldn't register ⌘⇧J: {e}");
                }
            }
            // Jobs whose scores are out of date (after an update, or a day later) are rescored locally at startup,
            // so the top 100 is ready without waiting for the next scan. No network, no AI.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let st = handle.state::<AppState>();
                crate::apply::pause_orphans(&st.db).await;
                let key = match (scan::load_profile(&st.db).await, scan::settings(&st.db).await) {
                    (Ok(Some(p)), Ok(s)) => matching::score_key(&p, &s.prefs),
                    _ => return,
                };
                let roles: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM role_catalog").fetch_one(&st.db).await.unwrap_or(0);
                if roles == 0 {
                    let _ = crate::roles::rebuild(&st.db).await;
                }
                let stale: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE closed = 0 AND (score_key IS NULL OR score_key != ?)").bind(&key).fetch_one(&st.db).await.unwrap_or(0);
                if stale > 0 {
                    let t = std::time::Instant::now();
                    match scan::rescore(&st.db).await {
                        Ok(n) => {
                            tracing::info!(stale, shortlisted = n, ms = t.elapsed().as_millis() as u64, "startup rescore");
                            let _ = handle.emit("jobs-changed", ());
                        }
                        Err(e) => tracing::warn!("startup rescore failed: {e}"),
                    }
                }
            });
            // Searches run only when the user starts one; there is no background schedule.
            // The UI shows the window after its first paint. If that never happens, show it anyway.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                if let Some(w) = handle.get_webview_window("main") {
                    if !w.is_visible().unwrap_or(true) {
                        tracing::warn!("UI did not show the window; showing it now");
                        let _ = w.show();
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|w, e| {
            // Closing the window keeps the agent running in the tray / menu bar.
            if let WindowEvent::CloseRequested { api, .. } = e {
                if w.label() == "main" {
                    api.prevent_close();
                    let _ = w.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_bootstrap,
            commands::save_settings,
            commands::set_ai_key,
            commands::clear_ai_key,
            commands::erase_all_data,
            commands::role_suggest,
            commands::search_start,
            commands::application_events,
            commands::application_add,
            commands::application_note,
            commands::gmail_status,
            commands::gmail_set_client,
            commands::gmail_connect,
            commands::gmail_cancel,
            quick::quick_add,
            snapshot::save_page_structure,
            quick::quick_open,
            quick::browser_tabs,
            quick::bubble_show,
            quick::bubble_expand,
            commands::gmail_clear_client,
            commands::gmail_disconnect,
            commands::gmail_sync,
            commands::emails_held,
            commands::email_get,
            commands::email_decide,
            commands::email_ask_ai,
            commands::test_ai,
            commands::list_chat_models,
            commands::check_model,
            commands::ai_usage,
            commands::import_resume,
            commands::cancel_import,
            commands::get_profile,
            commands::save_profile,
            commands::ats_master,
            commands::list_answers,
            commands::save_answers,
            commands::companies_list,
            commands::company_add,
            commands::company_toggle,
            commands::scan_now,
            commands::scan_status,
            commands::jobs_list,
            commands::job_get,
            commands::job_set_state,
            commands::job_rank,
            commands::today,
            commands::resumes_list,
            commands::resume_tailor,
            commands::resume_set_status,
            commands::resume_export,
            commands::applications_list,
            commands::application_set,
            commands::activity_list,
            commands::data_stats,
            commands::export_data,
            commands::resume_create,
            commands::resume_update,
            commands::resume_delete,
            commands::resume_for_job_cmd,
            commands::resume_preview_set,
            commands::resume_print,
            commands::original_resume,
            commands::discovered_list,
            commands::discovered_decide,
            browser::browser_open,
            browser::browser_bounds,
            browser::browser_visible,
            browser::browser_close,
            browser::browser_go,
            browser::browser_url,
            browser::autofill_run,
            browser::autofill_poll,
            browser::autofill_set,
            browser::autofill_focus,
            browser::autofill_stop,
            apply::apply_start,
            apply::apply_stop,
            apply::apply_rebind,
            apply::apply_ai_answer,
            apply::apply_check_page,
            apply::apply_run_for_job,
            apply::apply_drafts,
            apply::apply_confirm_submitted,
            apply::apply_discard,
            apply::dev_tools,
            dashboard::dashboard,
            dashboard::applied_counts,
            commands::applied_undo,
            browser::google_session,
            commands::ai_detect,
            commands::ai_providers,
            browser::google_accounts,
            browser::google_note_page,
            apply::dev_seed_portal,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Career Agent");

    app.run(|app, event| {
        #[cfg(target_os = "macos")]
        if let RunEvent::Reopen { .. } = event {
            show_main(app);
        }
        let _ = (app, &event);
        if let RunEvent::ExitRequested { .. } = event {}
    });
}
