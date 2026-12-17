use crate::db::{self, Db};
use crate::model::ScanProgress;
use crate::scan;
use chrono::Timelike;
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

/// "every": a notification after each scan that found new strong matches.
/// "digest": at most one a day, after 9 AM, when there are strong matches waiting.
pub async fn after_scan(app: &AppHandle, db: &Db, p: &ScanProgress) {
    let Ok(mut st) = scan::settings(db).await else { return };
    if p.strong == 0 {
        return;
    }
    let now = chrono::Local::now();
    let today = now.format("%Y-%m-%d").to_string();
    let send = match st.agent.notify.as_str() {
        "every" => p.new_jobs > 0,
        _ => now.hour() >= 9 && st.last_digest.as_deref() != Some(&today),
    };
    if !send {
        return;
    }
    let body = if p.strong == 1 { "1 strong match is waiting for you.".to_string() } else { format!("{} strong matches are waiting for you.", p.strong) };
    let _ = app.notification().builder().title("Career Agent").body(body).show();
    if st.agent.notify != "every" {
        st.last_digest = Some(today);
        let _ = db::set(db, "settings", &st).await;
    }
}
