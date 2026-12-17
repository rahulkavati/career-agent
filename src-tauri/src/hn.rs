//! Hacker News as a job source, through its official public APIs:
//! - "Ask HN: Who is hiring?" (monthly thread, via the Algolia HN Search API), mostly startups;
//! - HN job posts (YC startups, via the HN Firebase API).
//! Each post becomes a job, and links to company job boards in them are used to discover new companies.
use crate::sources::{RawJob, html_to_text, salary_from_text};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

const ALGOLIA: &str = "https://hn.algolia.com/api/v1";
const FIREBASE: &str = "https://hacker-news.firebaseio.com/v0";

pub async fn fetch(http: &reqwest::Client, slug: &str) -> Result<Vec<RawJob>, String> {
    match slug {
        "whoishiring" => who_is_hiring(http).await,
        "jobs" => hn_jobs(http).await,
        _ => Err(format!("Unknown Hacker News source {slug}")),
    }
}

async fn get_json(http: &reqwest::Client, url: &str) -> Result<Value, String> {
    let r = http.get(url).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("status {}", r.status()));
    }
    r.json().await.map_err(|e| e.to_string())
}

async fn who_is_hiring(http: &reqwest::Client) -> Result<Vec<RawJob>, String> {
    let list = get_json(http, &format!("{ALGOLIA}/search_by_date?tags=story,author_whoishiring&hitsPerPage=10")).await?;
    let thread = list["hits"].as_array().into_iter().flatten()
        .find(|h| h["title"].as_str().is_some_and(|t| t.to_lowercase().starts_with("ask hn: who is hiring")))
        .ok_or("No Who is hiring thread found")?;
    let id = thread["objectID"].as_str().ok_or("thread id")?.to_string();
    let item = get_json(http, &format!("{ALGOLIA}/items/{id}")).await?;
    Ok(item["children"].as_array().into_iter().flatten().filter_map(parse_comment).collect())
}

/// One top-level "Who is hiring" comment. The first line is usually "Company | Role | Location | ...".
pub fn parse_comment(c: &Value) -> Option<RawJob> {
    let html = c["text"].as_str()?;
    if html.len() < 40 {
        return None;
    }
    let id = c["id"].as_i64().map(|i| i.to_string()).or_else(|| c["id"].as_str().map(String::from))?;
    let first_html = html.split("<p>").next().unwrap_or(html);
    let first = html_to_text(first_html);
    let parts: Vec<String> = first.split('|').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 {
        return None;
    }
    static YC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\((?:YC|yc)[^)]*\)").unwrap());
    static ROLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)engineer|developer|scientist|designer|manager|lead|founding|intern|architect|analyst|sre|devops|researcher|programmer|full[- ]?stack|frontend|backend|head of|director|cto|product").unwrap());
    static PLACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)remote|onsite|on-site|hybrid|, ?[A-Z]{2}\b|new york|san francisco|sf\b|nyc|london|berlin|seattle|boston|austin|toronto|usa|united states|europe|\bus\b|\buk\b").unwrap());
    let company = YC.replace(&parts[0], "").trim().to_string();
    if company.is_empty() || company.len() > 80 {
        return None;
    }
    let title = parts.iter().skip(1).find(|p| ROLE.is_match(p) && p.len() < 140).cloned().unwrap_or_else(|| "Several roles".into());
    let location = parts.iter().skip(1).filter(|p| PLACE.is_match(p) && !ROLE.is_match(p) && p.len() < 120).cloned().collect::<Vec<_>>().join(" · ");
    let description = html_to_text(html);
    // "Remote" in the header line, or in the post without a "no remote" style negation.
    let remote = crate::normalize::parse_location(&location).remote || crate::normalize::parse_location(&first).remote;
    let (min, max, cur) = salary_from_text(&description);
    let url = links(html).into_iter().find(|u| crate::sources::detect_opt(u).is_some())
        .unwrap_or_else(|| format!("https://news.ycombinator.com/item?id={id}"));
    Some(RawJob {
        ext_id: id,
        title,
        location: if location.is_empty() { if remote { "Remote".into() } else { String::new() } } else { location },
        remote,
        url,
        description,
        salary_min: min,
        salary_max: max,
        currency: cur,
        posted_at: c["created_at"].as_str().map(String::from),
        company: Some(company),
        needs_detail: false,
    })
}

async fn hn_jobs(http: &reqwest::Client) -> Result<Vec<RawJob>, String> {
    let ids: Vec<i64> = serde_json::from_value(get_json(http, &format!("{FIREBASE}/jobstories.json")).await?).map_err(|e| e.to_string())?;
    // At most 8 requests in flight, so one source never floods the network on a slow laptop.
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(8));
    let mut set = tokio::task::JoinSet::new();
    for id in ids.into_iter().take(80) {
        let (http, sem) = (http.clone(), sem.clone());
        set.spawn(async move {
            let _p = sem.acquire().await;
            get_json(&http, &format!("{FIREBASE}/item/{id}.json")).await.ok()
        });
    }
    let mut out = vec![];
    while let Some(r) = set.join_next().await {
        if let Ok(Some(v)) = r {
            if let Some(j) = parse_job_story(&v) {
                out.push(j);
            }
        }
    }
    Ok(out)
}

/// An HN job post, titled like "Acme (YC S21) Is Hiring a Founding Engineer".
pub fn parse_job_story(v: &Value) -> Option<RawJob> {
    let title = v["title"].as_str()?.trim();
    let id = v["id"].as_i64()?;
    static HIRING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(.+?)(?:\s*\((?:YC|yc)[^)]*\))?\s+(?:is\s+)?hiring\s*(?:an?\s+|for\s+)?(.*)$").unwrap());
    let (company, role) = match HIRING.captures(title) {
        Some(c) => (c[1].trim().to_string(), c.get(2).map(|m| m.as_str().trim().trim_end_matches('.').to_string()).filter(|r| !r.is_empty()).unwrap_or_else(|| "Several roles".into())),
        None => (title.split_whitespace().next().unwrap_or("").to_string(), title.to_string()),
    };
    let text = v["text"].as_str().map(html_to_text).unwrap_or_default();
    let remote = crate::normalize::parse_location(title).remote;
    let (min, max, cur) = salary_from_text(&format!("{title} {text}"));
    let role = role.split(" in ").next().unwrap_or(&role).to_string();
    let location = title.rsplit_once(" in ").map(|(_, l)| l.trim().trim_end_matches(')').to_string()).filter(|l| l.len() < 60).unwrap_or_else(|| if remote { "Remote".into() } else { String::new() });
    Some(RawJob {
        ext_id: id.to_string(),
        title: capitalize(&role),
        location,
        remote,
        url: v["url"].as_str().map(String::from).unwrap_or_else(|| format!("https://news.ycombinator.com/item?id={id}")),
        description: if text.is_empty() { title.to_string() } else { text },
        salary_min: min,
        salary_max: max,
        currency: cur,
        posted_at: v["time"].as_i64().and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|d| d.to_rfc3339()),
        company: Some(company),
        needs_detail: false,
    })
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Every link in an HN comment's HTML.
pub fn links(html: &str) -> Vec<String> {
    static HREF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"href="([^"]+)""#).unwrap());
    HREF.captures_iter(html).map(|c| crate::resume::unescape(&c[1].replace("&#x2F;", "/").replace("&#x27;", "'")).to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_who_is_hiring_comment() {
        let c = json!({"id": 123, "created_at": "2026-12-01T17:00:00Z", "text": "Acme (YC W21) | Senior Backend Engineer | Remote (US) | $160k-$200k | Full-time<p>We build things. Apply: <a href=\"https:&#x2F;&#x2F;jobs.ashbyhq.com&#x2F;acme&#x2F;123\">jobs.ashbyhq.com/acme</a> We sponsor H-1B."});
        let j = parse_comment(&c).unwrap();
        assert_eq!(j.company.as_deref(), Some("Acme"));
        assert_eq!(j.title, "Senior Backend Engineer");
        assert!(j.remote && j.location.contains("Remote"));
        assert_eq!(j.salary_min, Some(160000.0));
        assert_eq!(j.url, "https://jobs.ashbyhq.com/acme/123");
    }

    #[test]
    fn parses_job_story() {
        let v = json!({"id": 9, "time": 1765000000, "title": "Plato (YC S21) Is Hiring a Founding Engineer in San Francisco", "url": "https://www.ycombinator.com/companies/plato/jobs/x"});
        let j = parse_job_story(&v).unwrap();
        assert_eq!(j.company.as_deref(), Some("Plato"));
        assert_eq!(j.title, "Founding Engineer");
        assert_eq!(j.location, "San Francisco");
    }
}
