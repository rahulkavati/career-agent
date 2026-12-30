//! Remembers answers you give on application forms, so the next form that asks the same question is filled for you.
//!
//! Only questions no rule already covers (not your profile, not Application answers) and only what you typed or
//! chose yourself: never an AI-written answer, a consent box, a file, an ID number, or a question about one employer.
//! Learned answers are ordinary custom answers: you see, edit and delete them in Application answers.

use crate::apply::FillField;
use crate::db::Db;
use regex::Regex;
use std::sync::LazyLock;

/// Questions that are about one employer or one posting: their answer doesn't carry to the next application.
static ONE_JOB: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bwhy (do |are |would )?you\b|interest(ed)? in (this|the|our)|cover letter|tell us (about|why)|what (excites|attracts|interests)|additional information|anything else|this (role|position|job|opportunity)|our (company|team|mission)").unwrap()
});
/// The fields of one Work Experience / Education entry: they belong to that one job or school, never a reusable answer.
static PER_ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(job title|title|position|company|employer|location|role description|description|from|to|start date|end date|i currently work here|school( or university)?|university|degree|field of study|major|overall result( \(gpa\))?|gpa)\s*\*?$").unwrap()
});
/// Labels too vague to mean anything on another form, and self-identification questions (those have their own
/// saved answers in Settings; a wording learned from one form, such as "I identify as a non-protected veteran",
/// would change what they say).
static VAGUE_OR_SELF_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(role|search|select|select one|untitled field|type here|answer|other|please specify|address line ?2)\s*\*?$|veteran|military|\brace\b|ethnicit|gender|\bsex\b|disabilit|hispanic|latin|pronoun|sexual orientation").unwrap()
});
/// Never stored, whoever typed them.
static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)social security|\bssn\b|date of birth|birth ?date|\bdob\b|passport|driver'?s licen[cs]e|national (id|insurance)|tax (id|number)|\btin\b|signature|password|bank|routing|account number|credit card").unwrap()
});

pub fn slug(label: &str) -> String {
    let s: String = label.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    s.chars().take(60).collect()
}

/// The answers worth remembering from one step's fields, as (key, question, value).
pub fn learnable(fields: &[FillField], employer: &str) -> Vec<(String, String, String)> {
    let emp = employer.trim().to_lowercase();
    fields
        .iter()
        .filter(|f| matches!(f.status.as_str(), "kept" | "filled"))
        .filter(|f| f.by.as_deref() != Some("ai"))
        .filter(|f| matches!(f.src.as_deref().unwrap_or(""), "" | "custom") || (f.empty && matches!(f.src.as_deref(), Some("profile" | "answer"))))
        .filter(|f| !matches!(f.kind.as_str(), "file" | "consent" | "check" | "date"))
        .filter(|f| f.section.as_deref().unwrap_or("").is_empty() && !PER_ENTRY.is_match(f.label.trim()) && !VAGUE_OR_SELF_ID.is_match(f.label.trim()))
        .filter(|f| {
            let l = f.label.trim();
            !l.is_empty() && l != "Untitled field" && l.chars().count() <= 200 && !ONE_JOB.is_match(l) && !PRIVATE.is_match(l)
                && (emp.len() < 3 || !l.to_lowercase().contains(&emp))
        })
        .filter_map(|f| {
            let v = f.full.clone().unwrap_or_else(|| f.value.clone());
            let v = v.trim();
            if v.is_empty() || v.chars().count() > 500 || (emp.len() >= 3 && v.to_lowercase().contains(&emp)) {
                return None;
            }
            let question = f.label.trim().trim_end_matches('*').trim().to_string();
            // A standard Application answer with nothing saved yet is saved under its own key, so every form's
            // wording of it is filled next time.
            if f.empty {
                if let Some(k) = f.akey.as_deref().filter(|k| !k.is_empty()) {
                    // Application answers keep their own key; a profile detail (postal code, street) becomes "custom:<part>".
                    let key = if f.src.as_deref() == Some("answer") { k.to_string() } else { format!("custom:{k}") };
                    return Some((key, question, v.to_string()));
                }
            }
            let key = slug(&f.label);
            if key.is_empty() {
                return None;
            }
            Some((format!("custom:{key}"), question, v.to_string()))
        })
        .collect()
}

pub async fn remember(db: &Db, fields: &[FillField], employer: &str) {
    for (key, question, value) in learnable(fields, employer) {
        let r = sqlx::query("INSERT INTO answers (key, question, value) VALUES (?, ?, ?) ON CONFLICT(key) DO UPDATE SET question = excluded.question, value = excluded.value WHERE answers.value != excluded.value")
            .bind(&key).bind(&question).bind(&value).execute(db).await;
        match r {
            Ok(done) if done.rows_affected() > 0 => crate::db::log(db, "apply", format!("Remembered your answer to “{question}”.")).await,
            Ok(_) => {}
            Err(e) => tracing::warn!("couldn't remember an answer: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(label: &str, value: &str, status: &str, src: &str, kind: &str, by: Option<&str>) -> FillField {
        FillField { id: "x".into(), label: label.into(), value: value.into(), status: status.into(), kind: kind.into(), src: Some(src.into()), by: by.map(Into::into), ..Default::default() }
    }

    #[test]
    fn never_learns_one_jobs_details() {
        let mut inside = f("Role Description", "Built things", "kept", "", "textarea", None);
        inside.section = Some("Work Experience 3".into());
        let fields = vec![
            inside,
            f("Role Description", "Built things", "kept", "", "textarea", None),
            f("From", "07/2025", "kept", "", "text", None),
            f("Job Title *", "Research Assistant", "kept", "", "text", None),
            f("Preferred programming language", "Rust", "kept", "", "text", None),
        ];
        let mut fields = fields;
        fields.push(f("What is your military status?", "I identify as a non-protected veteran", "kept", "", "select", None));
        fields.push(f("Search", "+1 US", "kept", "", "text", None));
        let got = learnable(&fields, "RTX");
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].2, "Rust");
    }

    #[test]
    fn remembers_only_your_own_answers_to_new_questions() {
        let fields = vec![
            f("Are you open to contract roles?", "Yes", "kept", "", "radio", None),
            f("Preferred programming language", "Rust", "filled", "custom", "text", Some("you")),
            f("Email", "pat.lee@example.com", "kept", "profile", "text", None),
            f("Gender", "Decline", "kept", "answer", "select", None),
            f("Tell us about a project you led", "Built X", "kept", "", "text", None),
            f("Why do you want to work at Acme?", "Because", "kept", "", "text", None),
            f("Have you used Acme products?", "Yes", "kept", "", "radio", None),
            f("Social Security Number", "123", "kept", "", "text", None),
            f("Favourite framework", "React", "filled", "", "text", Some("ai")),
            f("Notes", "", "needs", "", "text", None),
            f("I agree to the terms", "Ticked", "kept", "", "consent", None),
        ];
        let got = learnable(&fields, "Acme");
        let keys: Vec<&str> = got.iter().map(|x| x.1.as_str()).collect();
        assert_eq!(keys, vec!["Are you open to contract roles?", "Preferred programming language"]);
        let mut visa = f("What is your current work visa status?", "F-1 OPT", "kept", "answer", "text", None);
        visa.empty = true;
        visa.akey = Some("visa_status".into());
        let mut zip = f("Zip code", "90840", "kept", "profile", "text", None);
        zip.empty = true;
        zip.akey = Some("postal".into());
        let got2 = learnable(&[visa, zip], "Red Hawk");
        assert_eq!(got2[0], ("visa_status".into(), "What is your current work visa status?".into(), "F-1 OPT".into()));
        assert_eq!(got2[1].0, "custom:postal");
        assert_eq!(got[0].0, "custom:are-you-open-to-contract-roles");
    }

    #[test]
    fn keeps_the_whole_answer_not_the_preview() {
        let mut x = f("Describe your ideal team", "short preview", "kept", "", "text", None);
        x.full = Some("A longer answer the preview cut short.".into());
        assert_eq!(learnable(&[x], "Acme")[0].2, "A longer answer the preview cut short.");
    }
}
