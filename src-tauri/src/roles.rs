//! Role names for the "add a role" box: real titles from the postings already on this computer (cleaned of
//! levels, teams and locations, with how many postings use them), common roles across fields, and the user's own.
use crate::db::Db;
use crate::error::Result;
use regex::Regex;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Common roles across fields, so suggestions work before the first search and outside tech.
pub const COMMON: &[&str] = &[
    // Software
    "Software Engineer", "Backend Engineer", "Frontend Engineer", "Full Stack Engineer", "Mobile Engineer", "iOS Engineer", "Android Engineer",
    "Web Developer", "Software Developer", "Platform Engineer", "Infrastructure Engineer", "Site Reliability Engineer", "DevOps Engineer",
    "Cloud Engineer", "Systems Engineer", "Embedded Software Engineer", "Firmware Engineer", "Game Developer", "Graphics Engineer",
    "Security Engineer", "Application Security Engineer", "Cloud Security Engineer", "QA Engineer", "Software Engineer in Test", "Test Automation Engineer",
    "Solutions Engineer", "Sales Engineer", "Forward Deployed Engineer", "Developer Advocate", "Technical Writer", "Founding Engineer", "Product Engineer",
    "Member of Technical Staff", "Distributed Systems Engineer", "Compiler Engineer", "Network Engineer", "Salesforce Developer", "Blockchain Engineer", "AR/VR Engineer",
    // Data and AI
    "Machine Learning Engineer", "AI Engineer", "Applied Scientist", "Research Scientist", "Research Engineer", "Data Scientist", "Data Engineer",
    "Analytics Engineer", "Data Analyst", "Business Intelligence Analyst", "MLOps Engineer", "Computer Vision Engineer", "NLP Engineer",
    "Quantitative Analyst", "Quantitative Researcher", "Quantitative Developer", "Statistician", "Database Administrator", "Data Architect",
    // Product, design, program
    "Product Manager", "Technical Product Manager", "Associate Product Manager", "Product Owner", "Program Manager", "Technical Program Manager",
    "Project Manager", "Scrum Master", "Product Designer", "UX Designer", "UI Designer", "UX Researcher", "Visual Designer", "Design Engineer",
    "Engineering Manager", "Solutions Architect", "Software Architect", "Enterprise Architect",
    // Hardware and engineering
    "Hardware Engineer", "Electrical Engineer", "Mechanical Engineer", "FPGA Engineer", "ASIC Design Engineer", "Verification Engineer",
    "Robotics Engineer", "Controls Engineer", "Manufacturing Engineer", "Process Engineer", "Quality Engineer", "Reliability Engineer",
    "Civil Engineer", "Chemical Engineer", "Aerospace Engineer", "Biomedical Engineer", "Industrial Engineer",
    // IT and support
    "IT Support Specialist", "Systems Administrator", "Help Desk Technician", "IT Analyst", "Technical Support Engineer", "Customer Support Engineer",
    "Implementation Specialist", "Business Systems Analyst", "ERP Consultant",
    // Business
    "Business Analyst", "Financial Analyst", "Strategy Analyst", "Operations Analyst", "Consultant", "Management Consultant", "Accountant",
    "Investment Banking Analyst", "Risk Analyst", "Product Marketing Manager", "Marketing Manager", "Growth Marketing Manager", "Content Marketing Manager",
    "SEO Specialist", "Account Executive", "Sales Development Representative", "Customer Success Manager", "Account Manager", "Partnerships Manager",
    "Operations Manager", "Recruiter", "Technical Recruiter", "HR Generalist", "People Operations Specialist", "Supply Chain Analyst",
    // Other fields
    "Registered Nurse", "Clinical Research Coordinator", "Pharmacist", "Lab Technician", "Teacher", "Instructional Designer", "Paralegal",
    "Graphic Designer", "Video Editor", "Copywriter", "Communications Manager",
];

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoleSuggestion {
    pub name: String,
    /// Open postings on this computer that use this role, when known.
    pub postings: i64,
    /// "mine" (added by the user), "postings" (seen in real postings) or "common".
    pub kind: String,
}

/// A role name from a posting title: "Sr. Software Engineer II, Payments (Remote - US)" → "Software Engineer".
/// Returns None for titles that don't make a reusable role name.
pub fn role_from_title(title: &str) -> Option<String> {
    static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^)]*\)|\[[^\]]*\]").unwrap());
    static LEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(senior|sr\.?|staff|principal|lead|junior|jr\.?|entry[- ]level|early career|new grad|graduate|intern|distinguished|head of)\s+").unwrap());
    static TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s+(i{1,3}|iv|v|[1-5]|l[1-9]|level \d|new grad(uate)?|university grad(uate)?|early career|intern(ship)?|20\d\d)$").unwrap());
    let mut t = BRACKETS.replace_all(title, " ").to_string();
    // Team, location or note after a separator: keep only the role part.
    for sep in [" - ", " – ", " — ", ", ", " | ", ": ", " @ ", " / "] {
        if let Some(i) = t.find(sep) {
            let head = t[..i].trim();
            if head.split_whitespace().count() >= 2 || head.len() >= 8 {
                t = head.to_string();
            }
        }
    }
    let mut t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    for _ in 0..3 {
        t = LEAD.replace(&t, "").trim().to_string();
        t = TAIL.replace(&t, "").trim().to_string();
    }
    let t = t.trim_matches(|c: char| !c.is_alphanumeric() && c != ')' && c != '+' && c != '#').to_string();
    let words = t.split_whitespace().count();
    if t.len() < 3 || t.len() > 48 || words > 6 || t.chars().filter(|c| c.is_ascii_digit()).count() > 2 {
        return None;
    }
    // Needs at least one word that names a job.
    static JOBWORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(engineer|developer|scientist|analyst|manager|designer|architect|researcher|specialist|administrator|consultant|recruiter|nurse|technician|director|lead|writer|advocate|representative|executive|coordinator|associate|accountant|officer|strategist|editor|teacher|programmer|owner|partner|operator|planner|counsel|attorney|paralegal|pharmacist|therapist|marketer|producer|instructor)s?\b").unwrap());
    if !JOBWORD.is_match(&t) {
        return None;
    }
    // Title Case without shouting: keep acronyms (iOS, AI, QA, SRE) as written.
    Some(t.split(' ').map(|w| if w.chars().all(|c| c.is_lowercase()) && w.len() > 3 { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() } else { w.to_string() }).collect::<Vec<_>>().join(" "))
}

/// Rebuilds the list of role names from the open postings on this computer. Runs after each search.
pub async fn rebuild(db: &Db) -> Result<i64> {
    let titles: Vec<(String,)> = sqlx::query_as("SELECT title FROM jobs WHERE closed = 0").fetch_all(db).await?;
    let mut counts: HashMap<String, (String, i64, HashMap<String, i64>)> = HashMap::new();
    for (t,) in &titles {
        if let Some(r) = role_from_title(t) {
            let e = counts.entry(r.to_lowercase()).or_insert_with(|| (r.clone(), 0, HashMap::new()));
            e.1 += 1;
            *e.2.entry(r).or_insert(0) += 1;
        }
    }
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM role_catalog").execute(&mut *tx).await?;
    let mut n = 0;
    for (key, (_, count, spellings)) in &counts {
        // The most common spelling wins ("iOS Engineer", not "Ios Engineer").
        let name = spellings.iter().max_by_key(|(_, c)| **c).map(|(s, _)| s.clone()).unwrap_or_default();
        sqlx::query("INSERT INTO role_catalog (key, name, postings) VALUES (?, ?, ?)").bind(key).bind(name).bind(count).execute(&mut *tx).await?;
        n += 1;
    }
    tx.commit().await?;
    Ok(n)
}

fn match_rank(name: &str, q: &str) -> Option<u8> {
    let n = name.to_lowercase();
    if q.is_empty() {
        return Some(1);
    }
    if n == q {
        Some(4)
    } else if n.starts_with(q) {
        Some(3)
    } else if n.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(q)) || q.split_whitespace().all(|qw| n.split_whitespace().any(|w| w.starts_with(qw))) {
        Some(2)
    } else if n.contains(q) {
        Some(1)
    } else {
        None
    }
}

/// Suggestions for what the user is typing. Their own roles first, then the best-matching names, with the
/// names that appear in many real postings ahead of rarer ones.
pub async fn suggest(db: &Db, q: &str, mine: &[String], exclude: &[String], limit: usize) -> Result<Vec<RoleSuggestion>> {
    let ql = q.trim().to_lowercase();
    let taken: std::collections::HashSet<String> = exclude.iter().map(|e| e.to_lowercase()).collect();
    let catalog: Vec<(String, i64)> = if ql.is_empty() {
        sqlx::query_as("SELECT name, postings FROM role_catalog ORDER BY postings DESC LIMIT 60").fetch_all(db).await?
    } else {
        sqlx::query_as("SELECT name, postings FROM role_catalog WHERE key LIKE ? ORDER BY postings DESC LIMIT 400").bind(format!("%{}%", ql.split_whitespace().next().unwrap_or(""))).fetch_all(db).await?
    };
    let postings: HashMap<String, i64> = catalog.iter().map(|(n, c)| (n.to_lowercase(), *c)).collect();
    let mut out: Vec<(u8, u8, i64, RoleSuggestion)> = vec![];
    let mut seen = std::collections::HashSet::new();
    let mut push = |name: &str, kind: &str, prio: u8, out: &mut Vec<(u8, u8, i64, RoleSuggestion)>| {
        let key = name.to_lowercase();
        if taken.contains(&key) || !seen.insert(key.clone()) {
            return;
        }
        if let Some(m) = match_rank(name, &ql) {
            let n = postings.get(&key).copied().unwrap_or(0);
            out.push((m, prio, n, RoleSuggestion { name: name.to_string(), postings: n, kind: kind.into() }));
        }
    };
    for r in mine {
        push(r, "mine", 2, &mut out);
    }
    for (name, _) in &catalog {
        push(name, "postings", 1, &mut out);
    }
    for r in COMMON {
        push(r, "common", 0, &mut out);
    }
    // Best match first; among equals, the user's own, then the most common in postings.
    out.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)).then(a.3.name.len().cmp(&b.3.name.len())));
    Ok(out.into_iter().take(limit).map(|x| x.3).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_become_roles() {
        assert_eq!(role_from_title("Sr. Software Engineer II, Payments (Remote - US)").as_deref(), Some("Software Engineer"));
        assert_eq!(role_from_title("Senior Backend Engineer - Infrastructure").as_deref(), Some("Backend Engineer"));
        assert_eq!(role_from_title("Machine Learning Engineer, New Grad 2026").as_deref(), Some("Machine Learning Engineer"));
        assert_eq!(role_from_title("iOS Engineer").as_deref(), Some("iOS Engineer"));
        assert_eq!(role_from_title("staff data scientist").as_deref(), Some("Data Scientist"));
        assert_eq!(role_from_title("Member of Technical Staff").as_deref(), None);
        assert_eq!(role_from_title("Join our team!").as_deref(), None);
        assert_eq!(role_from_title("Software Engineer I").as_deref(), Some("Software Engineer"));
    }

    #[tokio::test]
    async fn suggestions_rank_sensibly() {
        let db = crate::db::open_memory().await.unwrap();
        for (i, t) in ["Software Engineer", "Senior Software Engineer", "Software Engineer II", "Site Reliability Engineer", "Solutions Engineer"].iter().enumerate() {
            sqlx::query("INSERT INTO jobs (id, company, title, location, remote, url, source, description, first_seen, last_seen, content_hash) VALUES (?, 'A', ?, '', 0, 'u', 'lever', '', 'x', 'x', '')").bind(format!("j{i}")).bind(t).execute(&db).await.unwrap();
        }
        rebuild(&db).await.unwrap();
        let s = suggest(&db, "softw", &["Software Engineer, Payments".into()], &[], 5).await.unwrap();
        assert_eq!(s[0].kind, "mine");
        let se = s.iter().find(|x| x.name == "Software Engineer").unwrap();
        assert_eq!(se.postings, 3);
        assert_eq!(se.kind, "postings");
        let none = suggest(&db, "software", &[], &["Software Engineer".into()], 5).await.unwrap();
        assert!(none.iter().all(|x| x.name != "Software Engineer"));
        let sre = suggest(&db, "sre", &[], &[], 5).await.unwrap();
        assert!(sre.is_empty() || sre.iter().all(|x| x.name.to_lowercase().contains("sre") || x.name.split_whitespace().any(|w| w.to_lowercase().starts_with("sre"))));
        let nurse = suggest(&db, "nurse", &[], &[], 5).await.unwrap();
        assert_eq!(nurse[0].name, "Registered Nurse");
    }
}
