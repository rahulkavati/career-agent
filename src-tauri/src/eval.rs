//! Quality check for the whole local pipeline (store → facts → score → dedup → shortlist), without the AI.
//! A labelled set of realistic postings for a new-grad MS CS profile on OPT. Each is marked good or bad fit.
//! The check fails if a bad fit reaches the top 10, or if too few good fits make the shortlist.
//! Add a posting here whenever a real one is ranked wrongly, so the mistake can't come back.
#![cfg(test)]
use crate::model::{Education, Experience, Preferences, Profile, Settings};
use crate::sources::RawJob;

struct Case {
    company: &'static str,
    title: &'static str,
    location: &'static str,
    desc: &'static str,
    good: bool,
}

const fn c(company: &'static str, title: &'static str, location: &'static str, desc: &'static str, good: bool) -> Case {
    Case { company, title, location, desc, good }
}

const CASES: &[Case] = &[
    // Good fits: entry or unspecified level, software or backend/ML, US, skills overlap, no hard blockers.
    c("Stripe", "Software Engineer, New Grad", "San Francisco, CA", "Requirements: strong CS fundamentals; Python or Java; experience with APIs. New grads welcome. Visa sponsorship available.", true),
    c("Plaid", "Software Engineer I", "Remote - US", "What you'll need: Python, AWS, SQL. 0-2 years of experience. We sponsor H-1B.", true),
    c("Notion", "Software Engineer, Early Career", "New York, NY", "Qualifications: React, TypeScript, Node. You have shipped projects in school or internships.", true),
    c("Ramp", "Backend Engineer", "Remote - US", "You have: Python, PostgreSQL, AWS, Docker. 1+ years of experience building backend services.", true),
    c("Scale AI", "Machine Learning Engineer, University Grad", "San Francisco, CA", "Requirements: Python, PyTorch, machine learning coursework or research. MS preferred.", true),
    c("Datadog", "Software Engineer - Early Career", "Boston, MA", "Requirements: Java or Go or Python; Kubernetes a plus. We provide visa sponsorship.", true),
    c("Anthropic", "Member of Technical Staff", "Remote - US", "You have: Python, distributed systems, strong engineering fundamentals.", true),
    c("Figma", "Software Engineer, Full Stack", "Remote - US", "Requirements: React, TypeScript, Python, AWS. 1-3 years of experience.", true),
    c("Rippling", "Software Engineer", "Los Angeles, CA", "Requirements: Python, Django, React, SQL. 2+ years experience or a Master's degree.", true),
    c("Snowflake", "Software Engineer - New Grad 2026", "San Mateo, CA", "Basic qualifications: BS/MS in Computer Science; Java, C++ or Python.", true),
    c("Airtable", "Software Engineer, Product", "Remote - US", "You have: TypeScript, React, Node.js, SQL. Experience through internships counts.", true),
    c("Databricks", "Software Engineer, New Grad", "Mountain View, CA", "Requirements: Python, Scala or Java; Spark a plus; MS students graduating 2026.", true),
    // Bad fits: too senior, too many years, wrong country, wrong profession, clearance, internship, manager.
    c("Stripe", "Staff Software Engineer, Payments", "San Francisco, CA", "Requirements: 10+ years of experience leading large systems.", false),
    c("Plaid", "Senior Backend Engineer", "Remote - US", "Requirements: Python, AWS, 6+ years of professional experience.", false),
    c("Shopify", "Software Engineer", "Toronto, ON, Canada", "Requirements: Ruby, React.", false),
    c("Globant", "Software Engineer", "Bogotá, Colombia", "Requirements: Java, Python.", false),
    c("Infosys", "Software Engineer", "Bengaluru, Karnataka, India", "Requirements: Java, Python, AWS.", false),
    c("Ramp", "Account Executive", "New York, NY", "Sell our product to finance teams. 2+ years of SaaS sales experience.", false),
    c("Anduril", "Software Engineer, Mission Software", "Costa Mesa, CA", "Requirements: Python, C++. Must be a U.S. citizen. Active Secret clearance required.", false),
    c("Datadog", "Engineering Manager, Platform", "Remote - US", "Requirements: 5+ years managing engineers.", false),
    c("Notion", "Software Engineering Intern (Summer 2027)", "San Francisco, CA", "For students returning to school.", false),
    c("Coinbase", "Senior Software Engineer, Crypto Infrastructure", "Remote - US", "Requirements: Go, 5+ years, blockchain.", false),
    c("Acme Health", "Senior Data Scientist", "Remote - US", "Requirements: 7+ years of experience in statistics.", false),
    c("Figma", "Senior Product Designer", "Remote - US", "Portfolio of shipped product design work.", false),
    c("Contoso", "Principal Software Architect", "Seattle, WA", "Requirements: 12+ years of experience.", false),
    c("Northwind", "Software Engineer", "London, United Kingdom", "Requirements: Python, AWS.", false),
    c("Wayfair", "Software Engineer III", "Boston, MA", "Requirements: Java, 5+ years of experience.", false),
];

/// The same role posted in three cities, and again on Hacker News: must show once.
const DUPLICATES: &[(&str, &str, &str, &str)] = &[
    ("Ramp", "Software Engineer, Backend", "New York, NY", "Requirements: Python, PostgreSQL, AWS. New grads welcome."),
    ("Ramp", "Software Engineer, Backend", "San Francisco, CA", "Requirements: Python, PostgreSQL, AWS. New grads welcome."),
    ("Ramp", "Software Engineer - Backend (Remote)", "Remote - US", "Requirements: Python, PostgreSQL, AWS. New grads welcome."),
];

fn profile() -> Profile {
    Profile {
        headline: "Software Engineer".into(),
        years_experience: 1.0,
        skills: ["Python", "Java", "React", "TypeScript", "AWS", "SQL", "PostgreSQL", "Docker", "PyTorch", "Node.js"].iter().map(|s| s.to_string()).collect(),
        education: vec![Education { school: "California State University, Long Beach".into(), degree: "MS".into(), field: "Computer Science".into(), end: "Dec 2026".into(), ..Default::default() }],
        experience: vec![Experience { title: "Software Engineer Intern".into(), company: "Acme".into(), ..Default::default() }],
        ..Default::default()
    }
}

fn prefs() -> Preferences {
    Preferences {
        roles: vec!["Software Engineer".into(), "Backend Engineer".into(), "Machine Learning Engineer".into()],
        locations: vec![],
        remote_ok: true,
        levels: vec!["Junior".into(), "Mid".into()],
        exclude: vec!["crypto".into()],
        country: "US".into(),
        work_auth: "opt".into(),
        min_match: 50,
        ..Default::default()
    }
}

#[tokio::test]
async fn top_of_the_list_is_right() {
    let db = crate::db::open_memory().await.unwrap();
    let mut st = Settings::default();
    st.prefs = prefs();
    crate::db::set(&db, "settings", &st).await.unwrap();
    sqlx::query("INSERT OR REPLACE INTO profile (id, data, updated_at) VALUES (1, ?, ?)").bind(serde_json::to_string(&profile()).unwrap()).bind(crate::db::now()).execute(&db).await.unwrap();
    sqlx::query("INSERT INTO companies (id, name, ats, slug) VALUES (201, 'Mixed', 'lever', 'mixed')").execute(&db).await.unwrap();
    let mut jobs: Vec<(String, RawJob)> = CASES.iter().enumerate().map(|(i, k)| (k.company.to_string(), RawJob { ext_id: format!("c{i}"), title: k.title.into(), location: k.location.into(), url: format!("https://x/{i}"), description: k.desc.into(), posted_at: Some(crate::db::now()), ..Default::default() })).collect();
    jobs.extend(DUPLICATES.iter().enumerate().map(|(i, d)| (d.0.to_string(), RawJob { ext_id: format!("d{i}"), title: d.1.into(), location: d.2.into(), url: format!("https://d/{i}"), description: d.3.into(), posted_at: Some(crate::db::now()), ..Default::default() })));
    for (company, j) in &jobs {
        crate::scan::store_jobs(&db, 201, company, "lever", std::slice::from_ref(j)).await.unwrap();
    }
    let short = crate::scan::rescore(&db).await.unwrap();
    let top: Vec<(String, String, f64)> = sqlx::query_as("SELECT company, title, final_score FROM jobs WHERE shortlist IS NOT NULL ORDER BY shortlist").fetch_all(&db).await.unwrap();
    let is_good = |company: &str, title: &str| CASES.iter().find(|k| k.company == company && k.title == title).map(|k| k.good).unwrap_or(true);
    let report = top.iter().map(|(c, t, s)| format!("{s:5.1} {} {c}: {t}", if is_good(c, t) { "good" } else { "BAD " })).collect::<Vec<_>>().join("\n");
    println!("shortlist ({short}):\n{report}");

    // No bad fit anywhere in the shortlist.
    let bad: Vec<_> = top.iter().filter(|(c, t, _)| !is_good(c, t)).collect();
    assert!(bad.is_empty(), "bad fits in the shortlist:\n{report}");
    // Every good fit makes it.
    let goods = CASES.iter().filter(|k| k.good).count();
    let found = top.iter().filter(|(c, t, _)| CASES.iter().any(|k| k.good && k.company == c && k.title == t)).count();
    assert_eq!(found, goods, "good fits missing from the shortlist:\n{report}");
    // The duplicated role appears once.
    let ramp_backend = top.iter().filter(|(c, t, _)| c == "Ramp" && t.contains("Software Engineer") && t.contains("Backend")).count();
    assert_eq!(ramp_backend, 1, "duplicates not merged:\n{report}");
    // Every hidden job says why.
    let silent: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM jobs WHERE excluded = 1 AND (reject IS NULL OR reject = '')").fetch_one(&db).await.unwrap();
    assert_eq!(silent, 0);
}
