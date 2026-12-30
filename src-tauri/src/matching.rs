//! Matching. Stage 1 runs locally on every job: hard filters, then a 0–100 fit score from structured facts.
//! Stage 2 (in rank.rs) asks the AI to judge only the best few, in batches, and only when the answer isn't cached.
use crate::model::{Preferences, Profile};
use crate::normalize::{self, Level, Place};
use regex::Regex;
use sha2::{Digest, Sha256};

/// Facts about one job that the pipeline stores, so later steps never re-parse text.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub place: Place,
    pub level: Option<Level>,
    pub years: Option<f32>,
    /// Some(true): says it sponsors visas; Some(false): says it can't, or needs citizenship; None: doesn't say.
    pub sponsor: Option<bool>,
    /// Needs US citizenship or a security clearance.
    pub citizens_only: bool,
}

pub fn facts(title: &str, location: &str, description: &str) -> Facts {
    let v = visa(description);
    Facts {
        place: normalize::parse_location(location),
        level: normalize::level(title),
        years: normalize::years_required(description),
        sponsor: if v.no_sponsor || v.citizens_only { Some(false) } else if v.sponsors { Some(true) } else { None },
        citizens_only: v.citizens_only,
    }
}

pub struct JobLite<'a> {
    pub title: &'a str,
    pub location: &'a str,
    pub remote: bool,
    pub description: &'a str,
    pub salary_min: Option<f64>,
    pub salary_max: Option<f64>,
    pub posted: Option<&'a str>,
    pub company_sponsors: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocalScore {
    pub score: f64,
    pub excluded: bool,
    /// Why a job was hidden, in words the user can act on.
    pub reject: Option<String>,
}

impl LocalScore {
    fn reject(why: impl Into<String>) -> Self {
        Self { score: 0.0, excluded: true, reject: Some(why.into()) }
    }
}

/// True for work authorizations that will need an employer to sponsor a visa now or later.
pub fn needs_sponsor(work_auth: &str) -> bool {
    matches!(work_auth, "opt" | "stem_opt" | "h1b" | "other_visa")
}

/// Compiles the profile and preferences once, then scores thousands of jobs quickly.
pub struct Matcher<'a> {
    prefs: &'a Preferences,
    roles: Vec<String>,
    skills: Vec<Regex>,
    exclude: Vec<(String, Regex)>,
    cities: Vec<String>,
    allowed: Vec<Level>,
    user_years: f32,
    max_years: f32,
    sponsor_matters: bool,
    /// The profile lists native iOS or Android skills, so app-platform roles are a real fit.
    native_mobile: bool,
    now: chrono::DateTime<chrono::Utc>,
}

impl<'a> Matcher<'a> {
    pub fn new(profile: &Profile, prefs: &'a Preferences) -> Self {
        let mut seen = std::collections::HashSet::new();
        let skills: Vec<Regex> = profile.skills.iter().filter(|s| s.trim().len() > 1 && seen.insert(s.to_lowercase())).filter_map(|s| word_regex(s)).collect();
        let exclude = prefs.exclude.iter().filter_map(|s| word_regex(s).map(|r| (s.clone(), r))).collect();
        let cities = prefs.locations.iter().filter(|l| !l.to_lowercase().contains("remote"))
            .map(|p| p.split(',').next().unwrap_or(p).trim().to_lowercase()).filter(|c| !c.is_empty()).collect();
        // Target roles: what the user set, else their headline or most recent title.
        let mut roles: Vec<String> = prefs.roles.iter().filter(|r| !r.trim().is_empty()).cloned().collect();
        if roles.is_empty() {
            if let Some(t) = Some(profile.headline.clone()).filter(|h| !h.trim().is_empty()).or_else(|| profile.experience.first().map(|e| e.title.clone())) {
                roles.push(t);
            }
        }
        let allowed: Vec<Level> = prefs.levels.iter().filter_map(|l| Level::parse(l)).collect();
        let user_years = profile.years_experience.max(0.0);
        Self {
            prefs,
            roles,
            skills,
            exclude,
            cities,
            allowed,
            user_years,
            // A posting asking for a couple of years more than you have is still worth a look; far more isn't.
            max_years: prefs.max_years.unwrap_or((user_years + 2.0).max(2.0)),
            sponsor_matters: needs_sponsor(&prefs.work_auth),
            native_mobile: profile.skills.iter().chain(prefs.roles.iter()).any(|k| NATIVE_MOBILE.is_match(k)),
            now: chrono::Utc::now(),
        }
    }

    pub fn title_fit(&self, title: &str) -> f64 {
        if self.roles.is_empty() {
            return 0.6;
        }
        let fit = self.roles.iter().map(|r| normalize::title_fit(title, r)).fold(0.0, f64::max);
        // "Electrical Engineer II" shares "Engineer" with "Software Engineer", but it is another discipline: unless
        // your target roles name that discipline, it fits poorly. Titles that also say software/data/ML are kept.
        let other = OTHER_DISCIPLINE.is_match(title) && !SOFTWARE_WORDS.is_match(title) && !self.roles.iter().any(|r| OTHER_DISCIPLINE.is_match(r));
        let fit = if other { fit * 0.3 } else { fit };
        // "RF Engineer, AI Expert", "Robotics SME": contract work training AI models, not an engineering job.
        let fit = if AI_GIG.is_match(title) { fit * 0.4 } else { fit };
        // "Engineer II", "Device Engineer I": an engineering title that never says software. For a software target it
        // is usually another discipline (an electrical contractor's "Engineer II"), so it ranks well below real matches.
        let software_target = self.roles.iter().any(|r| SOFTWARE_WORDS.is_match(r) || SWE_EXTRA.is_match(r));
        let fit = if software_target && !SOFTWARE_WORDS.is_match(title) && !SWE_EXTRA.is_match(title) && !self.roles.iter().any(|r| normalize::title_core(r) == normalize::title_core(title)) { fit * 0.45 } else { fit };
        // IT and application support is a different job from building software.
        let fit = if SUPPORT_ROLE.is_match(title) && !self.roles.iter().any(|r| SUPPORT_ROLE.is_match(r)) { fit * 0.5 } else { fit };
        // "Android Engineer" fits a generic software target by title, but not someone with no iOS or Android work.
        if !self.native_mobile && NATIVE_MOBILE.is_match(title) { fit * 0.55 } else { fit }
    }

    fn location_ok(&self, f: &Facts, remote: bool, location: &str) -> bool {
        let p = self.prefs;
        let remote = remote || f.place.remote;
        let wants_remote_only = !p.locations.is_empty() && p.locations.iter().all(|l| l.to_lowercase().contains("remote"));
        if remote && p.remote_ok {
            return true;
        }
        if self.cities.is_empty() {
            // No cities chosen: anywhere in the country, unless the user asked for remote only.
            return !wants_remote_only;
        }
        let loc = location.to_lowercase();
        self.cities.iter().any(|c| loc.contains(c.as_str()) || f.place.cities.iter().any(|x| x == c))
    }

    fn level_ok(&self, l: Option<Level>) -> bool {
        match l {
            None => true,
            // No levels chosen: everything except internships and people-manager roles.
            Some(l) if self.allowed.is_empty() => l != Level::Intern && l != Level::Manager,
            Some(l) => self.allowed.contains(&l),
        }
    }

    /// The cheap check that decides whether a job is worth downloading its full description for.
    pub fn worth_details(&self, title: &str, location: &str, remote: bool) -> bool {
        let f = Facts { place: normalize::parse_location(location), level: normalize::level(title), ..Default::default() };
        f.place.open_in(&self.prefs.country) && self.location_ok(&f, remote, location) && self.level_ok(f.level) && self.title_fit(title) >= 0.5
    }

    pub fn score(&self, job: &JobLite, f: &Facts) -> LocalScore {
        let prefs = self.prefs;
        let text_head: String = job.description.chars().take(8000).collect();
        let text = format!("{}\n{}", job.title, text_head);
        if let Some((w, _)) = self.exclude.iter().find(|(_, r)| r.is_match(&text)) {
            return LocalScore::reject(format!("Mentions “{w}”, which you excluded"));
        }
        if !f.place.open_in(&prefs.country) {
            return LocalScore::reject("Outside the country you can work in");
        }
        if !self.location_ok(f, job.remote, job.location) {
            return LocalScore::reject("Not in your locations");
        }
        if !self.level_ok(f.level) {
            return LocalScore::reject(format!("{} role", f.level.map(|l| l.name()).unwrap_or("Different level")));
        }
        if let Some(y) = f.years {
            if y > self.max_years {
                return LocalScore::reject(format!("Asks for {y}+ years of experience"));
            }
        }
        let title = self.title_fit(job.title);
        if title < 0.2 {
            return LocalScore::reject("A different kind of role");
        }
        if let Some(days) = prefs.max_age_days {
            if let Some(p) = job.posted.and_then(|p| chrono::DateTime::parse_from_rfc3339(p).ok()) {
                if (self.now - p.with_timezone(&chrono::Utc)).num_days() > days as i64 {
                    return LocalScore::reject(format!("Posted more than {days} days ago"));
                }
            }
        }
        if prefs.hide_no_pay && job.salary_min.is_none() && job.salary_max.is_none() {
            return LocalScore::reject("Pay not listed");
        }
        // Citizenship or clearance can't be met by anyone who isn't a citizen, whatever the sponsorship setting.
        if f.citizens_only && !prefs.work_auth.is_empty() && prefs.work_auth != "citizen" {
            return LocalScore::reject("Requires US citizenship or a security clearance");
        }
        let sponsor = f.sponsor.or(job.company_sponsors);
        if prefs.hide_no_sponsor && f.sponsor == Some(false) {
            return LocalScore::reject("Says it can't sponsor visas");
        }

        // Skills: a hit in the requirements counts fully, elsewhere half.
        let skills = if self.skills.is_empty() || job.description.is_empty() {
            0.5
        } else {
            let req = normalize::requirements(job.description, 3000);
            let hits: f64 = self.skills.iter().map(|r| if r.is_match(&req) { 1.0 } else if r.is_match(&text) { 0.5 } else { 0.0 }).sum();
            (hits / (self.skills.len().min(10) as f64)).min(1.0)
        };
        let level = match f.level {
            None => 0.75,
            Some(l) if self.allowed.contains(&l) || self.allowed.is_empty() => 1.0,
            Some(_) => 0.3,
        };
        let years = match f.years {
            None => 0.8,
            Some(y) if y <= self.user_years + 0.5 => 1.0,
            Some(_) => 0.55,
        };
        let recency = match job.posted.and_then(|p| chrono::DateTime::parse_from_rfc3339(p).ok()) {
            Some(p) => match (self.now - p.with_timezone(&chrono::Utc)).num_days() {
                d if d <= 3 => 1.0,
                d if d <= 14 => 0.8,
                d if d <= 30 => 0.55,
                _ => 0.25,
            },
            None => 0.5,
        };
        let visa = if !self.sponsor_matters { 1.0 } else { match sponsor { Some(true) => 1.0, None => 0.5, Some(false) => 0.0 } };
        let mut score = 100.0 * (0.40 * title + 0.25 * skills + 0.10 * level + 0.10 * years + 0.05 * recency + 0.10 * visa);
        if let (Some(min), Some(max)) = (prefs.min_pay, job.salary_max) {
            if max < min as f64 {
                score -= 15.0;
            }
        }
        if title < 0.5 {
            score *= 0.7;
        }
        LocalScore { score: (score.clamp(0.0, 100.0) * 10.0).round() / 10.0, excluded: false, reject: None }
    }
}

static AI_GIG: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)\bai expert\b|\bsubject matter expert\b|\bsme\b|\bai trainer\b|\bai tutor\b").unwrap());
static OTHER_DISCIPLINE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)\b(electrical|mechanical|manufacturing|industrial|process|chemical|civil|materials?|metallurgy|thermal|structural|mechatronics?|flight dynamics|propulsion|avionics|rf|antenna|optical|supplier development|quality|production|facilities|hvac|cad|weapons|hardware|harnessing|test engineer|controls engineer|automation & controls)\b").unwrap());
static SOFTWARE_WORDS: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)\b(software|developer|data|machine learning|ml|full[ -]?stack|backend|back-end|frontend|front-end|cloud|platform|devops|web|application|applications)\b").unwrap());
/// Software titles that SOFTWARE_WORDS misses.
static SWE_EXTRA: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)\b(ai|sde|swe|sre|programmer|coder|forward deployed|member of technical staff|mts|research engineer|founding engineer|product engineer|infrastructure|systems engineer|security engineer|automation engineer|qa engineer|test automation|computer vision|nlp|llm|quant(itative)? (developer|engineer)|blockchain|game (developer|engineer)|site reliability)\b").unwrap());
static SUPPORT_ROLE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)\b(application support|technical support|it support|desktop support|help ?desk|support engineer|support specialist|service desk)\b").unwrap());
static NATIVE_MOBILE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)\b(android|ios|swift|swiftui|kotlin|objective-c|mobile)\b").unwrap());

fn word_regex(needle: &str) -> Option<Regex> {
    let n = needle.trim();
    if n.is_empty() {
        return None;
    }
    Regex::new(&format!(r"(?i)(^|[^\w+#.]){}($|[^\w+#])", regex::escape(n))).ok()
}

/// What the local score depends on. When it changes, every job is re-scored; otherwise only new or changed jobs are.
pub fn score_key(p: &Profile, prefs: &Preferences) -> String {
    let mut h = Sha256::new();
    // Bump when scoring or duplicate rules change, so every job is redone once.
    h.update("pipeline-10");
    h.update(serde_json::to_string(&(&p.skills, p.years_experience, &p.headline)).unwrap_or_default());
    h.update(serde_json::to_string(prefs).unwrap_or_default());
    h.update(chrono::Utc::now().format("%Y-%m-%d").to_string()); // recency changes daily
    hex::encode(&h.finalize()[..8])
}

/// What the AI's judgement depends on: only the parts of the profile and preferences that change fit.
/// Editing a phone number or fixing a typo in a bullet must not throw away paid-for rankings.
pub fn rank_key(p: &Profile, prefs: &Preferences) -> String {
    let mut skills: Vec<String> = p.skills.iter().map(|s| s.to_lowercase()).collect();
    skills.sort();
    skills.dedup();
    let edu: Vec<(String, String, String)> = p.education.iter().map(|e| (e.degree.clone(), e.field.clone(), e.end.clone())).collect();
    let titles: Vec<String> = p.experience.iter().take(4).map(|e| e.title.to_lowercase()).collect();
    let mut roles = prefs.roles.clone();
    roles.sort();
    let mut levels = prefs.levels.clone();
    levels.sort();
    let mut h = Sha256::new();
    h.update(serde_json::to_string(&(skills, edu, titles, (p.years_experience * 2.0).round(), roles, levels, &prefs.work_auth, &prefs.country)).unwrap_or_default());
    hex::encode(&h.finalize()[..8])
}

pub fn content_hash(title: &str, location: &str, description: &str) -> String {
    let mut h = Sha256::new();
    h.update(title);
    h.update(location);
    h.update(description);
    hex::encode(&h.finalize()[..8])
}

/// The candidate, as the AI sees them: everything that decides fit, nothing that doesn't.
pub fn candidate_brief(p: &Profile, prefs: &Preferences) -> String {
    let roles: Vec<String> = p.experience.iter().take(4).map(|e| format!("{} at {} ({} – {})", e.title, e.company, e.start, e.end)).collect();
    let edu: Vec<String> = p.education.iter().map(|e| format!("{} {} at {}{}", e.degree, e.field, e.school, if e.end.is_empty() { String::new() } else { format!(", graduating/graduated {}", e.end) })).collect();
    let auth = match prefs.work_auth.as_str() {
        "citizen" => "US citizen",
        "green_card" => "Green card holder",
        "opt" => "F-1 OPT (will need H-1B sponsorship later)",
        "stem_opt" => "F-1 STEM OPT (will need H-1B sponsorship later)",
        "h1b" => "H-1B (needs a transfer)",
        "other_visa" => "Needs visa sponsorship",
        _ => "Not stated",
    };
    format!(
        "Headline: {}\nYears of professional experience: {}\nEducation: {}\nWork authorization: {}\nTarget roles: {}\nTarget levels: {}\nSkills: {}\nRecent roles: {}\nSummary: {}",
        p.headline,
        p.years_experience,
        if edu.is_empty() { "Not stated".into() } else { edu.join("; ") },
        auth,
        prefs.roles.join(", "),
        if prefs.levels.is_empty() { "Any".into() } else { prefs.levels.join(", ") },
        p.skills.join(", "),
        roles.join("; "),
        p.summary.chars().take(600).collect::<String>()
    )
}


/// What a posting says about work authorization.
#[derive(Debug, Default, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Visa {
    /// Says it sponsors visas (H-1B, sponsorship available...).
    pub sponsors: bool,
    /// Says it can't or won't sponsor.
    pub no_sponsor: bool,
    /// Needs US citizenship, a green card or a security clearance.
    pub citizens_only: bool,
    pub mentions_opt: bool,
    pub mentions_stem_opt: bool,
    pub mentions_h1b: bool,
    /// E-Verify employers can hire STEM OPT students.
    pub e_verify: bool,
}

pub fn visa(text: &str) -> Visa {
    static NO: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)(unable|not able|cannot|can't|can not|won't|will not|does not|do not|doesn't|don't|not)\s+(to\s+)?(currently\s+)?(provide|offer|support|sponsor)\w*\s*(any\s+)?(employment\s+)?(visa|sponsor|h-?1)|without\s+(the\s+)?(need\s+for\s+)?(current\s+or\s+future\s+|present\s+or\s+future\s+)?(employer\s+|visa\s+|employment\s+)?sponsorship|not\s+(be\s+)?(eligible|available|able)\s+(for|to)\s+(visa\s+)?sponsor|sponsorship\s+(is\s+)?(not|unavailable)|no\s+(visa\s+)?sponsorship|(unable|not able|cannot|can't|can not|won't|will not|does not|do not|doesn't|don't)\s+(to\s+)?(currently\s+)?sponsor\b|(not|unable to|cannot)\s+(\w+\s+){0,3}(offer|provide)\s+(any\s+)?(immigration|work authorization|visa)[\w\s-]{0,20}(support|sponsorship)|forms? of work authorization that require (immigration )?(support|sponsorship)|(f-?1|opt|cpt|stem opt|h-?1b)[^.]{0,60}\b(not eligible|ineligible|will not be considered)|sponsorship[^.]{0,120}\bis\s+not\s+available|without\s+(\w+\s+){0,4}(need|requirement)\s+(for|of)\s+(\w+\s+){0,3}sponsorship|now\s+or\s+in\s+the\s+future\s+(require|need)[^.]{0,40}sponsorship[^.]{0,40}(not|ineligible)").unwrap());
    static CITIZEN: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)u\.?s\.?\s+citizen(ship)?\s+(is\s+)?required|must\s+be\s+(a\s+)?u\.?s\.?\s+citizen|(security|secret|top secret)\s+clearance|ts/sci|green\s+card\s+holders?\s+only|only\s+(u\.?s\.?\s+)?citizens|(must|required\s+to|requires?|need\s+to)\s+(be\s+)?(a\s+)?(\w+\s+){0,6}u\.?s\.?\s+persons?\b|u\.?s\.?\s+persons?\s+(as\s+defined|only|status\s+is\s+required)|(\bitar\b|export\s+control)[^.]{0,80}(require|must|eligib)|public\s+trust|lived\s+in\s+the\s+(united\s+states|u\.?s\.?)\s+(for\s+)?(at\s+least\s+)?3\s+(out\s+)?of\s+the\s+(past|last)\s+5\s+years").unwrap());
    static YES: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)visa\s+sponsorship\s+(is\s+)?(available|provided|offered)|(we|will|can|able to|happy to|open to|do)\s+(provide\s+|offer\s+)?(visa\s+)?sponsor(ship)?|sponsor(ing|s)?\s+(h-?1b|visas?|work\s+visas?)|h-?1b\s+(sponsorship|transfer)|sponsorship\s+(is\s+)?available|\bvisa:\s*yes|\bvisa\s+sponsorship\b").unwrap());
    static OPT: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"\b(OPT|CPT)\b|(?i)optional\s+practical\s+training").unwrap());
    static STEM: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)stem[\s-]*opt").unwrap());
    static H1B: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)\bh-?1-?b\b").unwrap());
    static EV: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"(?i)\be-?verify").unwrap());
    let no_sponsor = NO.is_match(text);
    Visa {
        no_sponsor,
        sponsors: !no_sponsor && YES.is_match(text),
        citizens_only: CITIZEN.is_match(text),
        mentions_opt: OPT.is_match(text),
        mentions_stem_opt: STEM.is_match(text),
        mentions_h1b: H1B.is_match(text),
        e_verify: EV.is_match(text),
    }
}

#[cfg(test)]
mod visa_wording_tests {
    use super::visa;
    #[test]
    fn restrictions_are_read() {
        assert!(visa("Authorization to work in the USA without restriction or need for sponsorship").no_sponsor);
        assert!(visa("Applicants must be U.S. persons as defined by ITAR.").citizens_only);
        assert!(visa("This role requires access to ITAR-controlled data; candidates must be eligible under export control rules.").citizens_only);
        assert!(!visa("We sponsor H-1B visas and welcome OPT candidates.").no_sponsor);
        assert!(!visa("Our products serve U.S. persons and businesses worldwide.").citizens_only);
        assert!(visa("Please note that sponsorship of new applicants for employment authorization, or any other immigration-related support, is not available for this position.").no_sponsor);
        assert!(visa("Candidates must be able to obtain and maintain a Public Trust clearance").citizens_only);
        assert!(visa("Candidates must have lived in the United States 3 out of the past 5 years").citizens_only);
        // "military" contains the letters "itar": not an ITAR rule.
        assert!(!visa("Military fellows and part-time employees are not eligible for benefits. Applicants must pass a background check.").citizens_only);
    }
}

#[cfg(test)]
mod discipline_tests {
    use super::*;
    #[test]
    fn other_disciplines_fit_poorly() {
        let profile = Profile { skills: vec!["Java".into()], ..Default::default() };
        let prefs = Preferences { roles: vec!["Software Engineer".into()], ..Default::default() };
        let m = Matcher::new(&profile, &prefs);
        assert!(m.title_fit("Software Engineer II") >= 0.8);
        assert!(m.title_fit("Electrical Engineer II - Responsible Engineer") < 0.4, "{}", m.title_fit("Electrical Engineer II"));
        assert!(m.title_fit("Manufacturing Production Process Engineer I") < 0.4);
        assert!(m.title_fit("Software Engineer, Application Security") >= 0.5);
        assert!(m.title_fit("Hardware Software Integration Engineer") >= 0.5);
        assert!(m.title_fit("Electrical Engineer, AI Expert") < 0.3);
        assert!(m.title_fit("Security Researcher, AI Expert") < 0.4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Education, Experience};

    fn prefs() -> Preferences {
        Preferences { roles: vec!["Software Engineer".into()], locations: vec!["Remote, US".into(), "Los Angeles, CA".into()], remote_ok: true, levels: vec!["Junior".into(), "Mid".into()], exclude: vec!["crypto".into()], country: "US".into(), work_auth: "opt".into(), ..Default::default() }
    }
    fn profile() -> Profile {
        Profile { skills: vec!["Python".into(), "React".into(), "TypeScript".into(), "AWS".into(), "C#".into()], years_experience: 1.0,
            education: vec![Education { school: "CSULB".into(), degree: "MS".into(), field: "Computer Science".into(), end: "Dec 2026".into(), ..Default::default() }],
            experience: vec![Experience { title: "Software Engineer Intern".into(), ..Default::default() }], ..Default::default() }
    }
    fn run(title: &str, location: &str, desc: &str) -> LocalScore {
        let (p, pr) = (profile(), prefs());
        let m = Matcher::new(&p, &pr);
        let f = facts(title, location, desc);
        m.score(&JobLite { title, location, remote: false, description: desc, salary_min: None, salary_max: None, posted: None, company_sponsors: None }, &f)
    }

    #[test]
    fn native_app_roles_need_native_skills() {
        let p = prefs();
        let m = Matcher::new(&profile(), &p);
        assert!(m.title_fit("Android Engineer II") < m.title_fit("Software Engineer II, Backend"));
        let mut mobile = profile();
        mobile.skills.push("Kotlin".into());
        let m2 = Matcher::new(&mobile, &p);
        assert!(m2.title_fit("Android Engineer II") > m.title_fit("Android Engineer II"));
    }

    #[test]
    fn hard_filters_explain_themselves() {
        assert_eq!(run("Senior Software Engineer", "Remote - US", "Python").reject.as_deref(), Some("Senior role"));
        assert_eq!(run("Software Engineer", "Toronto, ON", "Python").reject.as_deref(), Some("Outside the country you can work in"));
        assert_eq!(run("Software Engineer", "Bogotá, Colombia", "Python").reject.as_deref(), Some("Outside the country you can work in"));
        assert_eq!(run("Software Engineer", "Remote - US", "You have 5+ years of professional experience with Python.").reject.as_deref(), Some("Asks for 5+ years of experience"));
        assert_eq!(run("Software Engineer", "Remote - US", "Build crypto wallets").reject.as_deref(), Some("Mentions “crypto”, which you excluded"));
        assert_eq!(run("Account Executive", "Remote - US", "Sell").reject.as_deref(), Some("A different kind of role"));
        assert_eq!(run("Software Engineer", "Austin, TX", "Python").reject.as_deref(), Some("Not in your locations"));
    }

    #[test]
    fn good_jobs_score_high_and_rank_sensibly() {
        let great = run("Software Engineer, New Grad", "Remote - US", "Requirements: Python, React, TypeScript, AWS. Visa sponsorship available.");
        let ok = run("Backend Engineer", "Los Angeles, CA", "We use Go and Kafka.");
        let no_visa = run("Software Engineer I", "Remote - US", "Requirements: Python, React. We are unable to sponsor visas.");
        assert!(!great.excluded && great.score >= 85.0, "{great:?}");
        assert!(!ok.excluded && ok.score < great.score - 20.0, "{ok:?}");
        assert!(!no_visa.excluded && no_visa.score < great.score, "{no_visa:?}");
    }

    #[test]
    fn rank_key_ignores_contact_details() {
        let (mut p, pr) = (profile(), prefs());
        let k = rank_key(&p, &pr);
        p.phone = "555".into();
        p.summary = "Edited".into();
        assert_eq!(k, rank_key(&p, &pr));
        p.skills.push("Rust".into());
        assert_ne!(k, rank_key(&p, &pr));
    }

    #[test]
    fn scores_thousands_of_jobs_quickly() {
        let (p, pr) = (profile(), prefs());
        let m = Matcher::new(&p, &pr);
        let desc = "Requirements: Python and React. ".repeat(200);
        let t = std::time::Instant::now();
        for i in 0..5000 {
            let title = if i % 2 == 0 { "Software Engineer" } else { "Frontend Engineer" };
            let f = facts(title, "Remote - US", &desc);
            let _ = m.score(&JobLite { title, location: "Remote - US", remote: true, description: &desc, salary_min: None, salary_max: None, posted: None, company_sponsors: None }, &f);
        }
        let limit = if cfg!(debug_assertions) { 40.0 } else { 3.0 };
        assert!(t.elapsed().as_secs_f64() < limit, "took {:?}", t.elapsed());
    }

    #[test]
    fn sponsorship_refusals_in_many_wordings() {
        for t in [
            "At this time, Capital One will not sponsor a new applicant for employment authorization, or offer any immigration related support for this position (e.g. H1B, F-1 OPT, F-1 STEM OPT, F-1 CPT, J-1, TN, E-3, and O-1, or any other forms of work authorization that require immigration support from an employer).",
            "We are unable to sponsor or take over sponsorship of an employment visa at this time.",
            "Candidates on F-1 OPT or STEM OPT are not eligible for this role.",
            "This role is not eligible for visa sponsorship.",
            "We do not sponsor.",
        ] {
            assert!(visa(t).no_sponsor, "missed: {t}");
        }
        for t in ["We sponsor H-1B visas and STEM OPT extensions.", "Visa sponsorship is available.", "You don't need prior experience; we will train you."] {
            assert!(!visa(t).no_sponsor, "false alarm: {t}");
        }
    }

    #[test]
    fn skill_words_are_exact() {
        let a = run("Software Engineer", "Remote - US", "Requirements: C#, .NET");
        let b = run("Software Engineer", "Remote - US", "Requirements: C, Java");
        assert!(a.score > b.score);
    }
}
