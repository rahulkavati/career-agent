//! Job sources: the public job-board APIs that company career pages are built on (Greenhouse, Lever, Ashby,
//! Workable, SmartRecruiters, Recruitee, Breezy) plus Hacker News hiring posts. No scraping, no sign-in.
use crate::error::{Result, msg};
use crate::resume::unescape;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawJob {
    pub ext_id: String,
    pub title: String,
    pub location: String,
    pub remote: bool,
    pub url: String,
    pub description: String,
    pub salary_min: Option<f64>,
    pub salary_max: Option<f64>,
    pub currency: Option<String>,
    pub posted_at: Option<String>,
    /// Set when one source lists jobs from many companies (Hacker News).
    pub company: Option<String>,
    /// The list had no description; fetch the posting's details only if it passes the cheap filters.
    pub needs_detail: bool,
}

pub enum FetchError {
    NotFound,
    Other(String),
}

/// What a board returned.
pub enum Fetched {
    /// The board hasn't changed since the last scan (HTTP 304).
    NotModified,
    /// `complete` is true when this is the whole board, so jobs missing from it have closed. Searches are not complete.
    Jobs { jobs: Vec<RawJob>, etag: Option<String>, last_modified: Option<String>, complete: bool },
}

/// Validators from the previous scan, for conditional requests.
#[derive(Default, Clone)]
pub struct Cond {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

enum Got {
    NotModified,
    Json(Value, Option<String>, Option<String>),
}

/// One HTTP call with the manners a good API client needs: retries with backoff on network errors, 5xx and 429
/// (honouring Retry-After), 404 reported as NotFound without retrying, and conditional GET when validators exist.
async fn get(http: &reqwest::Client, method: reqwest::Method, url: &str, body: Option<&Value>, cond: Option<&Cond>) -> std::result::Result<Got, FetchError> {
    let mut last = String::new();
    for attempt in 0..3u32 {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(600 * 3u64.pow(attempt - 1))).await;
        }
        let mut req = http.request(method.clone(), url).header("Accept", "application/json");
        // Workday's job pages answer a browser but refuse unknown clients (403) when reading one posting. Ask the
        // way its own career site does: a browser's identity and language, from the posting's page.
        if url.contains(".myworkdayjobs.com/") {
            let page = url.replacen("/wday/cxs/", "/", 1);
            req = req
                .header("User-Agent", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15")
                .header("Accept-Language", "en-US,en;q=0.9")
                .header("Referer", page);
        }
        if let Some(b) = body {
            req = req.json(b);
        }
        if let Some(c) = cond {
            if let Some(e) = &c.etag {
                req = req.header("If-None-Match", e);
            }
            if let Some(m) = &c.last_modified {
                req = req.header("If-Modified-Since", m);
            }
        }
        let res = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                last = if e.is_timeout() { "timed out".into() } else { e.to_string() };
                continue;
            }
        };
        let status = res.status().as_u16();
        match status {
            304 => return Ok(Got::NotModified),
            404 | 410 => return Err(FetchError::NotFound),
            // Workday answers a closed or withdrawn posting with 403/406 and an error code in JSON ("S22"), even to a
            // browser. A block by its firewall is an HTML page instead, and stays an error.
            403 | 406 if url.contains(".myworkdayjobs.com/") => {
                let body = res.text().await.unwrap_or_default();
                if body.contains("\"errorCode\"") {
                    return Err(FetchError::NotFound);
                }
                return Err(FetchError::Other(format!("status {status}")));
            }
            429 | 500..=599 => {
                let wait = res.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0).min(20);
                if wait > 0 {
                    tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                }
                last = format!("status {status}");
                continue;
            }
            s if !(200..300).contains(&s) => return Err(FetchError::Other(format!("status {s}"))),
            _ => {}
        }
        let h = |k: &str| res.headers().get(k).and_then(|v| v.to_str().ok()).map(String::from);
        let (etag, lm) = (h("etag"), h("last-modified"));
        return match res.json::<Value>().await {
            Ok(v) => Ok(Got::Json(v, etag, lm)),
            Err(e) => Err(FetchError::Other(format!("unreadable response: {e}"))),
        };
    }
    Err(FetchError::Other(last))
}

async fn get_json(http: &reqwest::Client, url: &str) -> std::result::Result<Value, FetchError> {
    match get(http, reqwest::Method::GET, url, None, None).await? {
        Got::Json(v, ..) => Ok(v),
        Got::NotModified => Err(FetchError::Other("unexpected 304".into())),
    }
}

pub fn board_url(ats: &str, slug: &str) -> Option<String> {
    Some(match ats {
        "greenhouse" => format!("https://boards-api.greenhouse.io/v1/boards/{slug}/jobs"),
        "lever" => format!("https://api.lever.co/v0/postings/{slug}?mode=json"),
        "ashby" => format!("https://api.ashbyhq.com/posting-api/job-board/{slug}?includeCompensation=true"),
        "workable" => format!("https://apply.workable.com/api/v1/widget/accounts/{slug}?details=true"),
        "smartrecruiters" => format!("https://api.smartrecruiters.com/v1/companies/{slug}/postings?limit=100"),
        "recruitee" => format!("https://{slug}.recruitee.com/api/offers/"),
        "breezy" => format!("https://{slug}.breezy.hr/json"),
        "workday" => { let (h, _, site) = workday_parts(slug)?; format!("https://{h}/{site}") }
        "newgrad" => NEWGRAD_URL.to_string(),
        _ => return None,
    })
}

/// Lists a board's open jobs. `roles` are the user's target roles, used by sources that are searched rather than
/// listed in full (Workday), so a scan asks those big boards only for relevant jobs.
pub async fn fetch(http: &reqwest::Client, ats: &str, slug: &str, cond: &Cond, roles: &[String]) -> std::result::Result<Fetched, FetchError> {
    if ats == "hn" {
        let jobs = crate::hn::fetch(http, slug).await.map_err(FetchError::Other)?;
        return Ok(Fetched::Jobs { jobs, etag: None, last_modified: None, complete: true });
    }
    if ats == "workday" {
        return workday_search(http, slug, roles).await;
    }
    if ats == "smartrecruiters" {
        // Paged: 100 per page, up to 1,000 jobs.
        let mut jobs = vec![];
        for page in 0..10 {
            let v = get_json(http, &format!("https://api.smartrecruiters.com/v1/companies/{slug}/postings?limit=100&offset={}", page * 100)).await?;
            let batch = parse_smartrecruiters(&v, slug);
            let total = v["totalFound"].as_u64().unwrap_or(0) as usize;
            let n = batch.len();
            jobs.extend(batch);
            if n < 100 || jobs.len() >= total {
                break;
            }
        }
        return Ok(Fetched::Jobs { jobs, etag: None, last_modified: None, complete: true });
    }
    let url = board_url(ats, slug).ok_or_else(|| FetchError::Other(format!("Unknown source {ats}")))?;
    let (v, etag, lm) = match get(http, reqwest::Method::GET, &url, None, Some(cond)).await? {
        Got::NotModified => return Ok(Fetched::NotModified),
        Got::Json(v, e, l) => (v, e, l),
    };
    let jobs = match ats {
        "newgrad" => parse_newgrad(&v),
        "greenhouse" => parse_greenhouse(&v),
        "lever" => parse_lever(&v),
        "workable" => parse_workable(&v),
        "recruitee" => parse_recruitee(&v),
        "breezy" => parse_breezy(&v),
        _ => parse_ashby(&v),
    };
    Ok(Fetched::Jobs { jobs, etag, last_modified: lm, complete: true })
}

/// The full description of one posting, for sources whose list doesn't include it.
pub async fn fetch_detail(http: &reqwest::Client, ats: &str, slug: &str, ext_id: &str, url: &str) -> std::result::Result<String, FetchError> {
    match ats {
        "greenhouse" => {
            let v = get_json(http, &format!("https://boards-api.greenhouse.io/v1/boards/{slug}/jobs/{ext_id}")).await?;
            Ok(html_to_text(&unescape(&s(&v["content"]))))
        }
        "smartrecruiters" => {
            let v = get_json(http, &format!("https://api.smartrecruiters.com/v1/companies/{slug}/postings/{ext_id}")).await?;
            let sec = &v["jobAd"]["sections"];
            let parts = ["jobDescription", "qualifications", "additionalInformation"].iter().map(|k| s(&sec[*k]["text"])).collect::<Vec<_>>().join("\n");
            Ok(html_to_text(&parts))
        }
        "workday" => {
            let (host, tenant, site) = workday_parts(slug).ok_or(FetchError::NotFound)?;
            let path = url.split(&format!("/{site}")).nth(1).unwrap_or("");
            let v = get_json(http, &format!("https://{host}/wday/cxs/{tenant}/{site}{path}")).await?;
            Ok(html_to_text(&s(&v["jobPostingInfo"]["jobDescription"])))
        }
        "lever" => {
            let v = get_json(http, &format!("https://api.lever.co/v0/postings/{slug}/{ext_id}")).await?;
            let lists = v["lists"].as_array().into_iter().flatten().map(|l| format!("{}\n{}", s(&l["text"]), html_to_text(&s(&l["content"])))).collect::<Vec<_>>().join("\n");
            Ok(format!("{}\n{}\n{}", s(&v["descriptionPlain"]), lists, s(&v["additionalPlain"])))
        }
        // No single-posting endpoint: the company's board feed holds every description; pick this one.
        "ashby" => {
            let v = get_json(http, &format!("https://api.ashbyhq.com/posting-api/job-board/{slug}?includeCompensation=true")).await?;
            let j = v["jobs"].as_array().into_iter().flatten().find(|j| s(&j["id"]) == ext_id).ok_or(FetchError::NotFound)?;
            Ok(if s(&j["descriptionPlain"]).is_empty() { html_to_text(&s(&j["descriptionHtml"])) } else { s(&j["descriptionPlain"]) })
        }
        "workable" => {
            let v = get_json(http, &format!("https://apply.workable.com/api/v1/widget/accounts/{slug}?details=true")).await?;
            let j = v["jobs"].as_array().into_iter().flatten().find(|j| s(&j["shortcode"]).eq_ignore_ascii_case(ext_id)).ok_or(FetchError::NotFound)?;
            Ok(html_to_text(&format!("{}\n{}\n{}", s(&j["description"]), s(&j["requirements"]), s(&j["benefits"]))))
        }
        // A list of postings from many companies: read each posting from the company board it links to.
        "newgrad" => {
            let Some((ats, board)) = detect_opt(url) else { return Ok(String::new()) };
            let ext = match ats.as_str() {
                "greenhouse" => posting_id(url, r"/jobs/(\d+)").or_else(|| posting_id(url, r"[?&]gh_jid=(\d+)")),
                "lever" => posting_id(url, r"lever\.co/[^/]+/([0-9a-f-]{36})"),
                "smartrecruiters" => posting_id(url, r"smartrecruiters\.com/[^/]+/(\d+)"),
                "workday" => Some(String::new()),
                "ashby" => posting_id(url, r"ashbyhq\.com/[^/]+/([0-9a-f-]{36})"),
                "workable" => posting_id(url, r"/j/([0-9A-Za-z]+)"),
                _ => None,
            };
            match ext {
                // Company career sites (Oracle, Apple, iCIMS, custom sites): read the posting page itself. Most
                // carry the description as structured data (JobPosting); otherwise the page's own description.
                None => page_description(http, url).await,
                Some(ext) => Box::pin(fetch_detail(http, &ats, &board, &ext, url)).await,
            }
        }
        _ => Err(FetchError::Other("no detail endpoint".into())),
    }
}

/// The description from a posting's own page, for sites with no job feed.
async fn page_description(http: &reqwest::Client, url: &str) -> std::result::Result<String, FetchError> {
    let res = http.get(url)
        .header("User-Agent", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15")
        .header("Accept", "text/html,application/xhtml+xml")
        .header("Accept-Language", "en-US,en;q=0.9")
        .timeout(std::time::Duration::from_secs(20))
        .send().await.map_err(|e| FetchError::Other(e.to_string()))?;
    match res.status().as_u16() {
        404 | 410 => return Err(FetchError::NotFound),
        s if !(200..300).contains(&s) => return Err(FetchError::Other(format!("status {s}"))),
        _ => {}
    }
    let html = res.text().await.map_err(|e| FetchError::Other(e.to_string()))?;
    let d = crate::quick::parse_posting(&html, url).description;
    // A meta tag of a sentence or two isn't a description; leave the job judged on its title.
    Ok(if d.chars().count() >= 300 { d } else { String::new() })
}

fn posting_id(url: &str, re: &str) -> Option<String> {
    Regex::new(re).ok()?.captures(url)?.get(1).map(|m| m.as_str().to_string())
}

/// The community-kept list of open new-grad roles (SimplifyJobs/New-Grad-Positions on GitHub), refreshed daily.
/// One public file; conditional requests mean it is downloaded again only when it changed.
pub const NEWGRAD_URL: &str = "https://raw.githubusercontent.com/SimplifyJobs/New-Grad-Positions/dev/.github/scripts/listings.json";

/// Open, visible entries become jobs. Each keeps its own company. Postings the list marks as not sponsoring or
/// needing citizenship say so in their description, so the usual visa filters apply before details are read.
pub fn parse_newgrad(v: &Value) -> Vec<RawJob> {
    v.as_array().into_iter().flatten().filter(|j| j["active"].as_bool() == Some(true) && j["is_visible"].as_bool() != Some(false)).filter_map(|j| {
        let url = s(&j["url"]);
        let title = s(&j["title"]);
        let company = s(&j["company_name"]);
        if url.is_empty() || title.is_empty() || company.is_empty() {
            return None;
        }
        let location = j["locations"].as_array().into_iter().flatten().filter_map(|l| l.as_str()).collect::<Vec<_>>().join("; ");
        let note = match j["sponsorship"].as_str().unwrap_or("") {
            "Does Not Offer Sponsorship" => "This role does not offer visa sponsorship.",
            "U.S. Citizenship is Required" => "U.S. citizenship is required for this role.",
            "Offers Sponsorship" => "Visa sponsorship is available.",
            _ => "",
        };
        let posted = j["date_posted"].as_i64().and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|d| d.to_rfc3339());
        Some(RawJob {
            ext_id: { let id = s(&j["id"]); if id.is_empty() { url.clone() } else { id } },
            title,
            remote: location.to_lowercase().contains("remote"),
            location,
            url,
            description: note.to_string(),
            salary_min: None,
            salary_max: None,
            currency: None,
            posted_at: posted,
            company: Some(company),
            // A known refusal needs no details: the filters already have what they need.
            needs_detail: note.is_empty() || note.starts_with("Visa sponsorship"),
        })
    }).collect()
}

/// Workday boards are named "host|tenant|site", e.g. "nvidia.wd5.myworkdayjobs.com|nvidia|NVIDIAExternalCareerSite".
fn workday_parts(slug: &str) -> Option<(&str, &str, &str)> {
    let mut it = slug.split('|');
    Some((it.next()?, it.next()?, it.next()?))
}

/// Workday boards hold thousands of jobs, so they are searched for each target role instead of listed in full.
async fn workday_search(http: &reqwest::Client, slug: &str, roles: &[String]) -> std::result::Result<Fetched, FetchError> {
    let (host, tenant, site) = workday_parts(slug).ok_or(FetchError::NotFound)?;
    let api = format!("https://{host}/wday/cxs/{tenant}/{site}/jobs");
    let mut queries: Vec<String> = roles.iter().map(|r| crate::normalize::title_core(r)).filter(|q| !q.is_empty()).collect();
    queries.dedup();
    if queries.is_empty() {
        queries.push("software engineer".into());
    }
    let mut jobs: Vec<RawJob> = vec![];
    for q in queries.iter().take(4) {
        for page in 0..3 {
            let body = serde_json::json!({ "appliedFacets": {}, "limit": 20, "offset": page * 20, "searchText": q });
            let v = match get(http, reqwest::Method::POST, &api, Some(&body), None).await? {
                Got::Json(v, ..) => v,
                Got::NotModified => break,
            };
            let batch = parse_workday(&v, host, site);
            let n = batch.len();
            for j in batch {
                if !jobs.iter().any(|x| x.ext_id == j.ext_id) {
                    jobs.push(j);
                }
            }
            if n < 20 {
                break;
            }
        }
    }
    Ok(Fetched::Jobs { jobs, etag: None, last_modified: None, complete: false })
}

pub fn parse_workday(v: &Value, host: &str, site: &str) -> Vec<RawJob> {
    let now = chrono::Utc::now();
    v["jobPostings"].as_array().into_iter().flatten().filter_map(|j| {
        let path = s(&j["externalPath"]);
        if path.is_empty() {
            return None;
        }
        let posted = s(&j["postedOn"]).to_lowercase();
        static DAYS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)\+?\s*days?").unwrap());
        let days = if posted.contains("today") { Some(0) } else if posted.contains("yesterday") { Some(1) } else { DAYS.captures(&posted).and_then(|c| c[1].parse::<i64>().ok()) };
        let mut location = s(&j["locationsText"]);
        // "2 Locations" says nowhere; the link names the first office ("/job/Bengaluru/…").
        if location.is_empty() || crate::normalize::vague_location(&location) {
            if let Some(l) = crate::normalize::location_from_url(&format!("https://{host}/{site}{path}")) {
                location = l;
            }
        }
        Some(RawJob {
            ext_id: j["bulletFields"].as_array().and_then(|b| b.first()).map(s).filter(|x| !x.is_empty()).unwrap_or_else(|| path.clone()),
            title: s(&j["title"]),
            remote: s(&j["remoteType"]).to_lowercase().contains("remote") || location.to_lowercase().contains("remote"),
            location,
            url: format!("https://{host}/{site}{path}"),
            posted_at: days.map(|d| (now - chrono::Duration::days(d)).to_rfc3339()),
            needs_detail: true,
            ..Default::default()
        })
    }).collect()
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_string()
}

pub fn parse_greenhouse(v: &Value) -> Vec<RawJob> {
    v["jobs"].as_array().into_iter().flatten().map(|j| {
        let location = s(&j["location"]["name"]);
        // The list has no content; details are fetched later for the jobs that pass the cheap filters.
        let description = if j["content"].is_string() { html_to_text(&unescape(&s(&j["content"]))) } else { String::new() };
        let (min, max, cur) = salary_from_text(&description);
        RawJob {
            ext_id: j["id"].as_i64().map(|i| i.to_string()).unwrap_or_else(|| s(&j["id"])),
            title: s(&j["title"]),
            remote: location.to_lowercase().contains("remote"),
            location,
            url: s(&j["absolute_url"]),
            description,
            salary_min: min,
            salary_max: max,
            currency: cur,
            posted_at: j["first_published"].as_str().or(j["updated_at"].as_str()).map(String::from),
            company: None,
            needs_detail: !j["content"].is_string(),
        }
    }).collect()
}

pub fn parse_lever(v: &Value) -> Vec<RawJob> {
    v.as_array().into_iter().flatten().map(|j| {
        let location = s(&j["categories"]["location"]);
        let mut description = s(&j["descriptionPlain"]);
        for list in j["lists"].as_array().into_iter().flatten() {
            description += &format!("\n\n{}\n{}", s(&list["text"]), html_to_text(&s(&list["content"])));
        }
        description += &format!("\n\n{}", s(&j["additionalPlain"]));
        let (mut min, mut max, mut cur) = (j["salaryRange"]["min"].as_f64(), j["salaryRange"]["max"].as_f64(), j["salaryRange"]["currency"].as_str().map(String::from));
        if min.is_none() {
            (min, max, cur) = salary_from_text(&description);
        }
        RawJob {
            ext_id: s(&j["id"]),
            title: s(&j["text"]),
            remote: s(&j["workplaceType"]) == "remote" || location.to_lowercase().contains("remote"),
            location,
            url: s(&j["hostedUrl"]),
            description: description.trim().to_string(),
            salary_min: min,
            salary_max: max,
            currency: cur,
            posted_at: j["createdAt"].as_i64().and_then(|ms| chrono::DateTime::from_timestamp_millis(ms)).map(|d| d.to_rfc3339()),
            company: None,
            needs_detail: false,
        }
    }).collect()
}

pub fn parse_ashby(v: &Value) -> Vec<RawJob> {
    v["jobs"].as_array().into_iter().flatten().filter(|j| j["isListed"].as_bool().unwrap_or(true)).map(|j| {
        let location = s(&j["location"]);
        let description = if j["descriptionPlain"].is_string() { s(&j["descriptionPlain"]) } else { html_to_text(&s(&j["descriptionHtml"])) };
        let mut sal = (None, None, None);
        for c in j["compensation"]["summaryComponents"].as_array().into_iter().flatten() {
            if s(&c["compensationType"]).eq_ignore_ascii_case("salary") {
                sal = (c["minValue"].as_f64(), c["maxValue"].as_f64(), c["currencyCode"].as_str().map(String::from));
            }
        }
        if sal.0.is_none() {
            sal = salary_from_text(&description);
        }
        RawJob {
            ext_id: s(&j["id"]),
            title: s(&j["title"]),
            remote: j["isRemote"].as_bool().unwrap_or(false) || s(&j["workplaceType"]).eq_ignore_ascii_case("remote") || location.to_lowercase().contains("remote"),
            location,
            url: if j["jobUrl"].is_string() { s(&j["jobUrl"]) } else { s(&j["applyUrl"]) },
            description,
            salary_min: sal.0,
            salary_max: sal.1,
            currency: sal.2,
            posted_at: j["publishedAt"].as_str().map(String::from),
            company: None,
            needs_detail: false,
        }
    }).collect()
}

fn first_str(v: &Value, keys: &[&str]) -> String {
    keys.iter().map(|k| v.pointer(k).map(s).unwrap_or_default()).find(|x| !x.is_empty()).unwrap_or_default()
}

pub fn parse_workable(v: &Value) -> Vec<RawJob> {
    v["jobs"].as_array().into_iter().flatten().map(|j| {
        let location = {
            let l = first_str(j, &["/location/location_str"]);
            if l.is_empty() { [s(&j["city"]), s(&j["state"]), s(&j["country"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ") } else { l }
        };
        let remote = j["telecommuting"].as_bool().unwrap_or(false) || j.pointer("/location/telecommuting").and_then(Value::as_bool).unwrap_or(false)
            || first_str(j, &["/location/workplace_type", "/workplace_type"]) == "remote";
        let description = html_to_text(&first_str(j, &["/full_description", "/description"]));
        let (min, max, cur) = salary_from_text(&description);
        RawJob {
            ext_id: first_str(j, &["/shortcode", "/id", "/code"]),
            title: s(&j["title"]),
            location, remote,
            url: first_str(j, &["/url", "/shortlink", "/application_url"]),
            description, salary_min: min, salary_max: max, currency: cur,
            posted_at: { let p = first_str(j, &["/published_on", "/created_at"]); if p.is_empty() { None } else if p.len() == 10 { Some(format!("{p}T00:00:00Z")) } else { Some(p) } },
            company: None,
            needs_detail: false,
        }
    }).collect()
}

pub fn parse_smartrecruiters(v: &Value, slug: &str) -> Vec<RawJob> {
    v["content"].as_array().into_iter().flatten().map(|j| {
        let id = s(&j["id"]);
        let location = first_str(j, &["/location/fullLocation"]);
        let location = if location.is_empty() { [s(&j["location"]["city"]), s(&j["location"]["region"]), s(&j["location"]["country"]).to_uppercase()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ") } else { location };
        RawJob {
            url: format!("https://jobs.smartrecruiters.com/{slug}/{id}"),
            ext_id: id,
            title: s(&j["name"]),
            remote: j["location"]["remote"].as_bool().unwrap_or(false),
            location,
            description: String::new(),
            posted_at: Some(s(&j["releasedDate"])).filter(|x| !x.is_empty()),
            needs_detail: true,
            ..Default::default()
        }
    }).collect()
}

pub fn parse_recruitee(v: &Value) -> Vec<RawJob> {
    v["offers"].as_array().into_iter().flatten().map(|j| {
        let description = html_to_text(&format!("{}\n{}", s(&j["description"]), s(&j["requirements"])));
        let (mut min, mut max, mut cur) = salary_from_text(&description);
        if let (Some(lo), Some(hi)) = (j["salary"]["min"].as_f64(), j["salary"]["max"].as_f64()) {
            if lo > 1000.0 { min = Some(lo); max = Some(hi); cur = Some(s(&j["salary"]["currency"])).filter(|c| !c.is_empty()); }
        }
        // Dates come as "2026-05-29 14:07:42 UTC".
        let posted = s(&j["published_at"]);
        let posted = posted.get(0..19).map(|d| format!("{}Z", d.replace(' ', "T")));
        RawJob {
            ext_id: j["id"].as_i64().map(|i| i.to_string()).unwrap_or_else(|| s(&j["id"])),
            title: s(&j["title"]),
            location: first_str(j, &["/location", "/city"]),
            remote: j["remote"].as_bool().unwrap_or(false),
            url: first_str(j, &["/careers_url", "/careers_apply_url"]),
            description, salary_min: min, salary_max: max, currency: cur, posted_at: posted, company: None, needs_detail: false,
        }
    }).collect()
}

pub fn parse_breezy(v: &Value) -> Vec<RawJob> {
    v.as_array().into_iter().flatten().map(|j| RawJob {
        ext_id: s(&j["id"]),
        title: s(&j["name"]),
        location: first_str(j, &["/location/name"]),
        remote: j["location"]["is_remote"].as_bool().unwrap_or(false),
        url: s(&j["url"]),
        posted_at: Some(s(&j["published_date"])).filter(|x| !x.is_empty()),
        ..Default::default()
    }).collect()
}

pub fn html_to_text(html: &str) -> String {
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<(br|/p|/li|/h\d|/div|/ul)[^>]*>").unwrap());
    static LI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<li[^>]*>").unwrap());
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
    static WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]+").unwrap());
    static NL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n\s*\n\s*\n+").unwrap());
    let t = BLOCK.replace_all(html, "\n");
    let t = LI.replace_all(&t, "• ");
    let t = TAG.replace_all(&t, "");
    let t = unescape(&t);
    let t = WS.replace_all(&t, " ");
    NL.replace_all(&t, "\n\n").trim().to_string()
}

/// Finds a pay range written in the posting, e.g. "$185,000 - $230,000" or "$185k–$230k".
pub fn salary_from_text(text: &str) -> (Option<f64>, Option<f64>, Option<String>) {
    static RANGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(\$|USD\s?|£|€)\s?(\d{2,3}(?:[,.]\d{3})?)\s?(k)?\s?(?:-|–|—|to)\s?(?:\$|USD\s?|£|€)?\s?(\d{2,3}(?:[,.]\d{3})?)\s?(k)?").unwrap()
    });
    let Some(c) = RANGE.captures(text) else { return (None, None, None) };
    let num = |m: Option<regex::Match>, k: bool| -> Option<f64> {
        let raw: String = m?.as_str().chars().filter(|c| c.is_ascii_digit()).collect();
        let mut n: f64 = raw.parse().ok()?;
        if k || n < 1000.0 {
            n *= 1000.0;
        }
        Some(n)
    };
    let k = c.get(3).is_some() || c.get(5).is_some();
    let (Some(lo), Some(hi)) = (num(c.get(2), k), num(c.get(4), k)) else { return (None, None, None) };
    if lo < 20_000.0 || hi < lo {
        return (None, None, None);
    }
    let cur = match c.get(1).map(|m| m.as_str().trim()) {
        Some("£") => "GBP",
        Some("€") => "EUR",
        _ => "USD",
    };
    (Some(lo), Some(hi), Some(cur.into()))
}

/// Turns a careers URL into a source, e.g. https://jobs.lever.co/plaid -> ("lever", "plaid").
pub fn detect(url: &str) -> Result<(String, String)> {
    detect_opt(url).ok_or_else(|| msg("Paste a careers link on Greenhouse, Lever, Ashby, Workable, SmartRecruiters, Recruitee, Breezy or Workday, for example jobs.lever.co/company."))
}

pub fn detect_opt(url: &str) -> Option<(String, String)> {
    static RE: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| vec![
        ("greenhouse", Regex::new(r"(?i)(?:boards|job-boards)(?:\.eu)?\.greenhouse\.io/(?:embed/job_board\?for=)?([\w-]+)").unwrap()),
        ("greenhouse", Regex::new(r"(?i)boards-api\.greenhouse\.io/v1/boards/([\w-]+)").unwrap()),
        ("lever", Regex::new(r"(?i)jobs\.(?:eu\.)?lever\.co/([\w-]+)").unwrap()),
        ("ashby", Regex::new(r"(?i)jobs\.ashbyhq\.com/([\w.%-]+)").unwrap()),
        ("workable", Regex::new(r"(?i)apply\.workable\.com/([\w-]+)").unwrap()),
        ("workable", Regex::new(r"(?i)(?:https?://)?([\w-]+)\.workable\.com").unwrap()),
        ("smartrecruiters", Regex::new(r"(?i)(?:jobs|careers)\.smartrecruiters\.com/([\w-]+)").unwrap()),
        ("recruitee", Regex::new(r"(?i)(?:https?://)?([\w-]+)\.recruitee\.com").unwrap()),
        ("breezy", Regex::new(r"(?i)(?:https?://)?([\w-]+)\.breezy\.hr").unwrap()),
        ("workday", Regex::new(r"(?i)(?:https?://)?(([\w-]+)\.wd\d+\.myworkdayjobs\.com)/(?:[a-z]{2}-[A-Z]{2}/)?([\w-]+)").unwrap()),
    ]);
    const NOT_SLUGS: &[&str] = &["www", "apply", "api", "jobs", "careers", "app", "embed", "v1", "boards", "job-boards", "static", "assets"];
    for (ats, re) in RE.iter() {
        if let Some(c) = re.captures(url.trim()) {
            if *ats == "workday" {
                let (host, tenant, site) = (c.get(1)?.as_str().to_lowercase(), c.get(2)?.as_str().to_lowercase(), c.get(3)?.as_str().to_string());
                if ["wday", "job"].contains(&site.to_lowercase().as_str()) {
                    continue;
                }
                return Some(("workday".into(), format!("{host}|{tenant}|{site}")));
            }
            let slug = c.get(1)?.as_str().trim_end_matches('.').to_string();
            if NOT_SLUGS.contains(&slug.to_lowercase().as_str()) {
                continue;
            }
            let slug = if matches!(*ats, "ashby" | "smartrecruiters") { slug } else { slug.to_lowercase() };
            return Some((ats.to_string(), slug));
        }
    }
    None
}

/// Starter companies. Boards that no longer exist are turned off automatically after the first scan.
pub const SEED: &[(&str, &str, &str)] = &[
    ("NVIDIA", "workday", "nvidia.wd5.myworkdayjobs.com|nvidia|NVIDIAExternalCareerSite"), ("Salesforce", "workday", "salesforce.wd12.myworkdayjobs.com|salesforce|External_Career_Site"),
    ("Adobe", "workday", "adobe.wd5.myworkdayjobs.com|adobe|external_experienced"), ("Intel", "workday", "intel.wd1.myworkdayjobs.com|intel|External"),
    ("Workday", "workday", "workday.wd5.myworkdayjobs.com|workday|Workday"), ("Capital One", "workday", "capitalone.wd12.myworkdayjobs.com|capitalone|Capital_One"),
    ("PayPal", "workday", "paypal.wd1.myworkdayjobs.com|paypal|jobs"),
    ("Airbnb", "greenhouse", "airbnb"), ("Stripe", "greenhouse", "stripe"), ("Figma", "greenhouse", "figma"),
    ("Discord", "greenhouse", "discord"), ("Dropbox", "greenhouse", "dropbox"), ("Pinterest", "greenhouse", "pinterest"),
    ("Reddit", "greenhouse", "reddit"), ("Coinbase", "greenhouse", "coinbase"), ("Robinhood", "greenhouse", "robinhood"),
    ("Instacart", "greenhouse", "instacart"), ("GitLab", "greenhouse", "gitlab"), ("Cloudflare", "greenhouse", "cloudflare"),
    ("Datadog", "greenhouse", "datadog"), ("Asana", "greenhouse", "asana"), ("Airtable", "greenhouse", "airtable"),
    ("Twilio", "greenhouse", "twilio"), ("Squarespace", "greenhouse", "squarespace"), ("MongoDB", "greenhouse", "mongodb"),
    ("Elastic", "greenhouse", "elastic"), ("Duolingo", "greenhouse", "duolingo"), ("Lyft", "greenhouse", "lyft"),
    ("Brex", "greenhouse", "brex"), ("Vercel", "greenhouse", "vercel"), ("Webflow", "greenhouse", "webflow"),
    ("Gusto", "greenhouse", "gusto"), ("Grammarly", "greenhouse", "grammarly"), ("Samsara", "greenhouse", "samsara"),
    ("Plaid", "lever", "plaid"), ("Palantir", "lever", "palantir"), ("Spotify", "lever", "spotify"),
    ("Linear", "ashby", "linear"), ("Ramp", "ashby", "ramp"), ("Notion", "ashby", "notion"),
    ("OpenAI", "ashby", "openai"), ("Replit", "ashby", "replit"), ("PostHog", "ashby", "posthog"),
    ("Deel", "ashby", "deel"), ("Supabase", "ashby", "supabase"), ("Retool", "ashby", "retool"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_boards() {
        assert_eq!(detect("https://jobs.lever.co/plaid/abc").unwrap(), ("lever".into(), "plaid".into()));
        assert_eq!(detect("boards.greenhouse.io/Stripe").unwrap(), ("greenhouse".into(), "stripe".into()));
        assert_eq!(detect("https://job-boards.greenhouse.io/figma/jobs/1").unwrap(), ("greenhouse".into(), "figma".into()));
        assert_eq!(detect("https://jobs.ashbyhq.com/linear").unwrap(), ("ashby".into(), "linear".into()));
        assert!(detect("https://example.com/careers").is_err());
        assert_eq!(detect("https://apply.workable.com/huggingface/j/123").unwrap(), ("workable".into(), "huggingface".into()));
        assert_eq!(detect("https://jobs.smartrecruiters.com/Visa/744000").unwrap(), ("smartrecruiters".into(), "Visa".into()));
        assert_eq!(detect("https://bunq.recruitee.com/o/eng").unwrap(), ("recruitee".into(), "bunq".into()));
        assert_eq!(detect("https://acme.breezy.hr/p/1").unwrap(), ("breezy".into(), "acme".into()));
        assert!(detect_opt("https://www.workable.com").is_none());
    }

    #[test]
    fn salary_ranges() {
        assert_eq!(salary_from_text("Pay: $185,000 - $230,000 per year").0, Some(185000.0));
        assert_eq!(salary_from_text("range $185k–$230k").1, Some(230000.0));
        assert_eq!(salary_from_text("no pay here").0, None);
    }

    #[test]
    fn reads_the_new_grad_list() {
        let v = json!([
            {"company_name": "Acme", "title": "Software Engineer, New Grad", "active": true, "is_visible": true, "id": "a1",
             "url": "https://job-boards.greenhouse.io/acme/jobs/123", "locations": ["San Jose, CA", "Remote in USA"], "date_posted": 1797469976, "sponsorship": "Other"},
            {"company_name": "Gov Co", "title": "Backend Engineer", "active": true, "id": "b2", "url": "https://jobs.lever.co/govco/0f0e0d0c-0b0a-0908-0706-050403020100",
             "locations": ["Washington, DC"], "date_posted": 1797469976, "sponsorship": "U.S. Citizenship is Required"},
            {"company_name": "Closed Co", "title": "SWE", "active": false, "id": "c3", "url": "https://x.example/1", "locations": [], "date_posted": 1}
        ]);
        let jobs = parse_newgrad(&v);
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].company.as_deref(), Some("Acme"));
        assert_eq!(jobs[0].location, "San Jose, CA; Remote in USA");
        assert!(jobs[0].remote && jobs[0].needs_detail);
        assert!(jobs[0].posted_at.as_deref().unwrap().starts_with("2026-12-1"));
        assert!(!jobs[1].needs_detail);
        assert!(crate::matching::visa(&jobs[1].description).citizens_only);
        assert_eq!(posting_id(&jobs[0].url, r"/jobs/(\d+)").as_deref(), Some("123"));
        assert_eq!(posting_id(&jobs[1].url, r"lever\.co/[^/]+/([0-9a-f-]{36})").as_deref(), Some("0f0e0d0c-0b0a-0908-0706-050403020100"));
        let refuses = parse_newgrad(&json!([{"company_name": "N", "title": "SWE", "active": true, "id": "d", "url": "https://x.example/2", "locations": [], "date_posted": 1, "sponsorship": "Does Not Offer Sponsorship"}]));
        assert!(crate::matching::visa(&refuses[0].description).no_sponsor);
    }

    #[test]
    fn parses_each_source() {
        let gh = json!({"jobs":[{"id":1,"title":"Frontend Engineer","location":{"name":"Remote, US"},"absolute_url":"https://x","content":"&lt;p&gt;Build UI. $150,000 - $200,000&lt;/p&gt;"}]});
        let j = &parse_greenhouse(&gh)[0];
        assert!(j.remote && j.description.contains("Build UI") && j.salary_max == Some(200000.0));
        let lv = json!([{"id":"a","text":"UI Engineer","categories":{"location":"New York"},"hostedUrl":"https://y","descriptionPlain":"React","lists":[],"createdAt":1700000000000i64}]);
        let j = &parse_lever(&lv)[0];
        assert_eq!(j.title, "UI Engineer");
        assert!(!j.remote && j.posted_at.is_some());
        let ab = json!({"jobs":[{"id":"z","title":"Design Engineer","location":"SF","isRemote":true,"jobUrl":"https://z","descriptionPlain":"TS","compensation":{"summaryComponents":[{"compensationType":"Salary","minValue":170000,"maxValue":210000,"currencyCode":"USD"}]}}]});
        let j = &parse_ashby(&ab)[0];
        assert!(j.remote && j.salary_min == Some(170000.0));
    }

    #[test]
    fn html_cleanup() {
        assert_eq!(html_to_text("<ul><li>One</li><li>Two &amp; three</li></ul>"), "• One\n• Two & three");
    }
}

#[cfg(test)]
mod workday_tests {
    use super::*;
    #[test]
    fn detects_and_parses_workday() {
        assert_eq!(detect_opt("https://nvidia.wd5.myworkdayjobs.com/en-US/NVIDIAExternalCareerSite/job/US-CA-Santa-Clara/Software-Engineer_JR1"), Some(("workday".into(), "nvidia.wd5.myworkdayjobs.com|nvidia|NVIDIAExternalCareerSite".into())));
        let v = serde_json::json!({"total": 2, "jobPostings": [
            {"title": "Software Engineer, New College Grad 2026", "externalPath": "/job/US-CA-Santa-Clara/Software-Engineer_JR2001", "locationsText": "US, CA, Santa Clara", "postedOn": "Posted 3 Days Ago", "bulletFields": ["JR2001"]},
            {"title": "Senior Engineer", "externalPath": "/job/x/JR2", "locationsText": "2 Locations", "postedOn": "Posted Today", "bulletFields": ["JR2"]}]});
        let jobs = parse_workday(&v, "nvidia.wd5.myworkdayjobs.com", "NVIDIAExternalCareerSite");
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].ext_id, "JR2001");
        assert_eq!(jobs[0].url, "https://nvidia.wd5.myworkdayjobs.com/NVIDIAExternalCareerSite/job/US-CA-Santa-Clara/Software-Engineer_JR2001");
        assert!(jobs[0].needs_detail && jobs[0].posted_at.is_some());
    }
}

