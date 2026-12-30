//! Offline search check: runs the app's own scoring, de-duplication and shortlist over jobs exported from the
//! user's database (CA_EVAL_DIR with eval-all.json, eval-profile.json, eval-prefs.json) and writes the top 100 to
//! eval-top.json for an independent judge. `cargo test --lib search_eval -- --ignored --nocapture`
#![cfg(test)]
use crate::matching::{self, JobLite};
use crate::model::{Preferences, Profile};
use crate::normalize;
use serde_json::Value;

#[test]
#[ignore]
fn top_100_from_exported_jobs() {
    let dir = std::env::var("CA_EVAL_DIR").expect("CA_EVAL_DIR");
    let read = |f: &str| std::fs::read_to_string(format!("{dir}/{f}")).unwrap();
    let profile: Profile = serde_json::from_str(&read("eval-profile.json")).unwrap();
    let prefs: Preferences = serde_json::from_str(&read("eval-prefs.json")).unwrap();
    let rows: Vec<Value> = serde_json::from_str(&read("eval-all.json")).unwrap();
    let m = matching::Matcher::new(&profile, &prefs);
    let st = |v: &Value| v.as_str().unwrap_or("").to_string();
    struct R { v: Value, score: f64, key: String, fin: f64 }
    let mut kept: Vec<R> = vec![];
    let (mut excluded, mut gone) = (0, 0);
    let mut ex_log: Vec<String> = vec![];
    for v in rows {
        let (title, mut location, desc, url) = (st(&v["title"]), st(&v["location"]), st(&v["description"]), st(&v["url"]));
        if location.trim().is_empty() || normalize::vague_location(&location) {
            if let Some(l) = normalize::location_from_url(&url) { location = l; }
        }
        let f = matching::facts(&title, &location, &desc);
        let posted = st(&v["posted"]);
        let s = m.score(&JobLite { title: &title, location: &location, remote: v["remote"].as_i64() == Some(1), description: &desc,
            salary_min: v["salary_min"].as_f64(), salary_max: v["salary_max"].as_f64(), posted: Some(&posted), company_sponsors: None }, &f);
        if s.excluded {
            excluded += 1;
            ex_log.push(format!("{}\t{}\t{}\t{}\t{}", st(&v["id"]), st(&v["company"]), title, location, s.reject.clone().unwrap_or_default()));
            continue;
        }
        if !v["ai_reject"].is_null() || st(&v["state"]) != "new" { gone += 1; continue; }
        let ai = v["ai_score"].as_f64();
        let fin = crate::rank::final_score(s.score, ai, desc.len());
        let key = crate::rank::group_key(&url, &normalize::dedup_key(&st(&v["company"]), &title));
        let mut v = v;
        v["location"] = Value::String(location);
        kept.push(R { v, score: s.score, key, fin });
    }
    // De-duplicate like the app: best copy per group.
    kept.sort_by(|a, b| b.fin.partial_cmp(&a.fin).unwrap());
    let mut seen = std::collections::HashSet::new();
    let mut top = vec![];
    for r in kept.iter() {
        if !seen.insert(r.key.clone()) { continue; }
        if r.fin < prefs.min_match.max(1) as f64 { break; }
        let mut v = r.v.clone();
        v["final_score"] = r.fin.into();
        v["local_score"] = r.score.into();
        top.push(v);
        if top.len() == 100 { break; }
    }
    std::fs::write(format!("{dir}/eval-excluded.tsv"), ex_log.join("\n")).unwrap();
    std::fs::write(format!("{dir}/eval-top.json"), serde_json::to_string(&top).unwrap()).unwrap();
    println!("scored {} kept, {excluded} excluded, {gone} applied/AI-rejected; top {}", kept.len(), top.len());
}
