//! Tailors a resume to one job by rewording existing bullets. It may not add experience.
use crate::ai::Ai;
use crate::error::{Result, msg};
use crate::model::Profile;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Change {
    pub section: String,
    pub before: String,
    pub after: String,
    pub reason: String,
    /// Terms in `after` that do not appear anywhere in the profile. The user must check these.
    pub unverified: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct AiTailor {
    summary: String,
    changes: Vec<Change>,
}

fn known_text(p: &Profile) -> String {
    crate::resume::profile_text(p).to_lowercase()
}

/// Capitalized or technical words in `after` that the profile never mentions.
pub fn unverified_terms(after: &str, before: &str, known: &str) -> Vec<String> {
    let before_l = before.to_lowercase();
    let mut out: Vec<String> = after
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == '(' || c == ')')
        .map(|w| w.trim_matches(|c: char| c == '.' || c == ':' || c == '"' || c == '\''))
        .filter(|w| w.len() > 1)
        .filter(|w| w.chars().next().is_some_and(|c| c.is_uppercase()) || w.chars().any(|c| c.is_ascii_digit()) || w.contains('.') || w.contains('#') || w.contains('+'))
        .filter(|w| {
            let l = w.to_lowercase();
            !known.contains(&l) && !before_l.contains(&l)
        })
        .map(String::from)
        .collect();
    out.sort();
    out.dedup();
    out
}

pub async fn tailor(ai: &Ai<'_>, profile: &Profile, job_title: &str, company: &str, description: &str) -> Result<(Profile, Vec<Change>)> {
    let bullets: Vec<String> = profile.experience.iter().flat_map(|e| e.bullets.iter().map(move |b| format!("[{}] {}", e.company, b))).collect();
    if bullets.is_empty() {
        return Err(msg("Your profile has no experience bullets to tailor yet."));
    }
    let desc: String = description.chars().take(3500).collect();
    let user = format!(
        "Job: {job_title} at {company}\n{desc}\n\nCurrent summary: {}\nCurrent bullets:\n{}\n\nRewrite the summary and at most 5 bullets so they speak to this job. Rules: keep every fact true; reuse only skills, tools, numbers and employers already in the bullets or summary; do not add new claims; keep each bullet under 30 words.\nReturn JSON: {{\"summary\": new summary, \"changes\": [{{\"section\": company name, \"before\": exact current bullet text without the [company] prefix, \"after\": rewritten bullet, \"reason\": short reason}}]}}",
        profile.summary,
        bullets.join("\n")
    );
    let r: AiTailor = ai.chat_json("tailor", "You edit resumes truthfully. You never invent experience.", &user, 5000).await?;
    apply(profile, r.summary, r.changes)
}

/// Applies AI edits. Drops any edit whose "before" is not a real bullet, and flags new terms.
fn apply(profile: &Profile, summary: String, changes: Vec<Change>) -> Result<(Profile, Vec<Change>)> {
    let known = known_text(profile);
    let mut out = profile.clone();
    let mut kept = vec![];
    if !summary.trim().is_empty() && summary.trim() != profile.summary.trim() {
        let unverified = unverified_terms(&summary, &profile.summary, &known);
        kept.push(Change { section: "Summary".into(), before: profile.summary.clone(), after: summary.trim().into(), reason: "Fits the job".into(), unverified });
        out.summary = summary.trim().into();
    }
    for mut c in changes {
        let before = c.before.trim();
        let Some(slot) = out.experience.iter_mut().flat_map(|e| e.bullets.iter_mut()).find(|b| b.trim() == before) else { continue };
        if c.after.trim().is_empty() || c.after.trim() == before {
            continue;
        }
        c.unverified = unverified_terms(&c.after, before, &known);
        *slot = c.after.trim().to_string();
        kept.push(c);
    }
    Ok((out, kept))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Experience;

    #[test]
    fn drops_invented_bullets_and_flags_new_terms() {
        let p = Profile {
            summary: "Engineer.".into(),
            skills: vec!["React".into()],
            experience: vec![Experience { company: "Acme".into(), bullets: vec!["Built React components".into()], ..Default::default() }],
            ..Default::default()
        };
        let changes = vec![
            Change { before: "Built React components".into(), after: "Built a React design system adopted by Kubernetes teams".into(), ..Default::default() },
            Change { before: "Led a team of 40".into(), after: "Led a team of 50".into(), ..Default::default() },
        ];
        let (out, kept) = apply(&p, String::new(), changes).unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].unverified, vec!["Kubernetes".to_string()]);
        assert!(out.experience[0].bullets[0].contains("design system"));
    }
}
