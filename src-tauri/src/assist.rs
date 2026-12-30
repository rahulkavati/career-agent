//! AI answers for application fields the rules can't fill: open questions ("Why do you want to work here?"), and
//! choices the rules couldn't place. Used only when the user turned it on (Settings → Auto-apply), or pressed
//! "Answer with AI" on a page.
//!
//! Efficient by design: one request per page for every open field together; a field the same question was answered
//! for before (and that doesn't depend on the employer) is reused from this computer instead of asked again; only
//! what a field needs is sent: the questions, their choices, the job's title and description, and a short résumé
//! summary. Sensitive questions are never sent (see `apply::ai_may_answer`).
use crate::ai::{self, Ai};
use crate::apply::{AiAnswer, AskField, Assist};
use crate::db::{self, Db};
use crate::error::{Result, msg};
use crate::model::{AiSettings, Profile};
use serde::Deserialize;
use std::sync::Arc;

pub struct AiAssist {
    pub db: Db,
    pub http: reqwest::Client,
    pub cfg: AiSettings,
    pub key: String,
    pub company: String,
    pub job: String,
    pub profile: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Reply {
    answers: Vec<ReplyAnswer>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ReplyAnswer {
    id: String,
    value: String,
    /// The same answer fits this question at any employer.
    reusable: bool,
}

/// The cache key for a question: its words and its choices, so "Years of experience" with different ranges differ.
pub fn qkey(f: &AskField) -> String {
    let norm = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let mut opts: Vec<String> = f.options.iter().map(|o| norm(o)).collect();
    opts.sort();
    format!("{}|{}|{}", f.kind, norm(&f.label), opts.join(";"))
}

/// The résumé, cut to what helps answer application questions.
pub fn profile_brief(p: &Profile) -> String {
    let mut out = vec![];
    if !p.headline.is_empty() {
        out.push(format!("Headline: {}", p.headline));
    }
    if !p.location.is_empty() {
        out.push(format!("Based in: {}", p.location));
    }
    if p.years_experience > 0.0 {
        out.push(format!("Years of experience: {:.1}", p.years_experience));
    }
    if !p.summary.is_empty() {
        out.push(format!("Summary: {}", p.summary.chars().take(500).collect::<String>()));
    }
    if !p.skills.is_empty() {
        out.push(format!("Skills: {}", p.skills.iter().take(30).cloned().collect::<Vec<_>>().join(", ")));
    }
    for e in p.experience.iter().take(4) {
        let bullets: Vec<String> = e.bullets.iter().take(2).map(|b| b.chars().take(180).collect()).collect();
        out.push(format!("Experience: {} at {} ({}–{}). {}", e.title, e.company, e.start, e.end, bullets.join(" ")));
    }
    for e in p.education.iter().take(2) {
        out.push(format!("Education: {} {} at {} ({})", e.degree, e.field, e.school, e.end));
    }
    out.join("\n")
}

const SYSTEM: &str = "You fill in job application questions for a candidate, using only facts in their résumé summary. \
Write in the first person as the candidate. Rules: \
1) For a question with choices, the value must be exactly one of the given choices, copied character for character. \
1b) For a question marked multiple:true (select all that apply), give every choice that the résumé supports, each copied exactly, joined with \" || \". \
2) For an open question, write a specific, sincere answer of 40 to 110 words, grounded in the résumé and the job; no clichés, no exaggeration. \
3) For a short factual field (a number, a date, a URL, a name), give just the value. \
4) If the résumé doesn't support an answer, or you would have to guess a fact about the candidate, return an empty value. Never invent facts. \
6) Fields marked required:false are optional: answer them only with a short factual value the résumé or job supports, or a choice that plainly fits (for example how they heard about the job: the company's careers site); otherwise leave them empty. Never write long text in an optional field. \
5) reusable is true only when the same answer fits this question at any employer (for example years of experience); false if it mentions this employer or job. \
Reply with JSON only: {\"answers\":[{\"id\":\"...\",\"value\":\"...\",\"reusable\":true}]}";

impl AiAssist {
    async fn ask(&self, fields: Vec<AskField>) -> Result<Vec<AiAnswer>> {
        // Answers already given on this computer to the same employer-independent question.
        let mut out = vec![];
        let mut todo = vec![];
        for f in fields {
            let hit: Option<String> = sqlx::query_scalar("SELECT value FROM ai_answers WHERE qkey = ?").bind(qkey(&f)).fetch_optional(&self.db).await?;
            match hit {
                Some(v) if f.options.is_empty() || v.split("||").all(|p| f.options.iter().any(|o| o.trim() == p.trim())) => out.push(AiAnswer { id: f.id, value: v }),
                _ => todo.push(f),
            }
        }
        if todo.is_empty() {
            return Ok(out);
        }
        let open = todo.iter().filter(|f| f.options.is_empty() && f.kind == "text").count() as u32;
        let max_tokens = (250 + open * 220 + todo.len() as u32 * 40).min(2200);
        let fields_json = serde_json::to_string(&todo.iter().map(|f| serde_json::json!({
            "id": f.id, "question": f.label, "required": f.required, "multiple": f.kind == "multi",
            "choices": if f.options.is_empty() { serde_json::Value::Null } else { serde_json::json!(f.options.iter().take(40).collect::<Vec<_>>()) },
        })).collect::<Vec<_>>())?;
        let user = format!("Employer: {}\nJob: {}\n\nCandidate résumé summary:\n{}\n\nQuestions:\n{}", self.company, self.job, self.profile, fields_json);
        // The model and key as they are in Settings now, not when this application started: a change applies at once.
        let cfg = crate::scan::settings(&self.db).await.map(|s| s.ai).unwrap_or_else(|_| self.cfg.clone());
        let key = ai::key_async().await.unwrap_or_else(|_| self.key.clone());
        let ai = Ai { db: &self.db, http: &self.http, cfg, key };
        let reply: Reply = ai.chat_json("apply_answers", SYSTEM, &user, max_tokens).await?;
        let company = self.company.to_lowercase();
        for a in reply.answers {
            let Some(f) = todo.iter().find(|f| f.id == a.id) else { continue };
            let value = a.value.trim().to_string();
            if value.is_empty() {
                continue;
            }
            // A choice must be one the page offers; for select-all-that-apply, each part must be, and the rest are dropped.
            let value = if f.kind == "multi" && !f.options.is_empty() {
                let parts: Vec<String> = value.split("||").map(|p| p.trim().to_string()).filter(|p| f.options.iter().any(|o| o.trim().eq_ignore_ascii_case(p))).collect();
                if parts.is_empty() { continue; }
                parts.join(" || ")
            } else {
                value
            };
            if f.kind != "multi" && !f.options.is_empty() && !f.options.iter().any(|o| o.trim().eq_ignore_ascii_case(&value)) {
                continue;
            }
            let specific = company.len() > 2 && (value.to_lowercase().contains(&company) || f.label.to_lowercase().contains(&company));
            if a.reusable && !specific {
                let _ = sqlx::query("INSERT INTO ai_answers (qkey, question, value, at) VALUES (?, ?, ?, ?) ON CONFLICT(qkey) DO UPDATE SET value = excluded.value, at = excluded.at")
                    .bind(qkey(f)).bind(&f.label).bind(&value).bind(db::now()).execute(&self.db).await;
            }
            out.push(AiAnswer { id: a.id, value });
        }
        Ok(out)
    }
}

impl Assist for AiAssist {
    fn answer(&self, fields: Vec<AskField>) -> futures_util::future::BoxFuture<'_, Result<Vec<AiAnswer>>> {
        Box::pin(self.ask(fields))
    }
}

/// The AI helper for a job, if there's a key and a résumé. `None` when AI answers can't run.
pub async fn for_job(db: &Db, http: &reqwest::Client, job_id: &str) -> Result<AiAssist> {
    let settings = crate::scan::settings(db).await?;
    let key = ai::key_async().await.map_err(|_| msg("Add your AI key in Settings to answer with AI."))?;
    let profile = crate::scan::load_profile(db).await?.ok_or_else(|| msg("Import your resume first."))?;
    let (company, title, desc): (String, String, String) = sqlx::query_as("SELECT company, title, COALESCE(description, '') FROM jobs WHERE id = ?").bind(job_id).fetch_optional(db).await?.ok_or_else(|| msg("Job not found"))?;
    let desc: String = desc.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(1800).collect();
    Ok(AiAssist { db: db.clone(), http: http.clone(), cfg: settings.ai, key, company, job: format!("{title}\n{desc}"), profile: profile_brief(&profile) })
}

/// The helper for a run, when the user chose "Let AI answer and keep going".
pub async fn for_run(db: &Db, http: &reqwest::Client, job_id: &str) -> Option<Arc<dyn Assist>> {
    let s = crate::scan::settings(db).await.ok()?;
    if s.apply.ai_answers != "auto" {
        return None;
    }
    match for_job(db, http, job_id).await {
        Ok(a) => Some(Arc::new(a)),
        Err(e) => {
            tracing::warn!("AI answers are on but can't run: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_question_same_key_choices_matter() {
        let a = AskField { id: "ca1".into(), label: "Years of Python experience?*".into(), kind: "select".into(), options: vec!["0-1".into(), "2-4".into()], required: true };
        let mut b = a.clone();
        b.id = "ca9".into();
        b.label = "years of python experience".into();
        b.options = vec!["2-4".into(), "0-1".into()];
        assert_eq!(qkey(&a), qkey(&b));
        b.options.push("5+".into());
        assert_ne!(qkey(&a), qkey(&b));
    }
}
