//! Turns raw postings into structured facts the pipeline can filter on: countries, seniority, years required,
//! role family, sponsorship signals and a duplicate key. Everything here is pure, fast and unit tested.
use regex::Regex;
use std::collections::BTreeSet;
use std::sync::LazyLock;

// ---------- locations ----------

const US_STATES: &[(&str, &str)] = &[
    ("al", "alabama"), ("ak", "alaska"), ("az", "arizona"), ("ar", "arkansas"), ("ca", "california"), ("co", "colorado"), ("ct", "connecticut"),
    ("de", "delaware"), ("fl", "florida"), ("ga", "georgia"), ("hi", "hawaii"), ("id", "idaho"), ("il", "illinois"), ("in", "indiana"),
    ("ia", "iowa"), ("ks", "kansas"), ("ky", "kentucky"), ("la", "louisiana"), ("me", "maine"), ("md", "maryland"), ("ma", "massachusetts"),
    ("mi", "michigan"), ("mn", "minnesota"), ("ms", "mississippi"), ("mo", "missouri"), ("mt", "montana"), ("ne", "nebraska"), ("nv", "nevada"),
    ("nh", "new hampshire"), ("nj", "new jersey"), ("nm", "new mexico"), ("ny", "new york"), ("nc", "north carolina"), ("nd", "north dakota"),
    ("oh", "ohio"), ("ok", "oklahoma"), ("or", "oregon"), ("pa", "pennsylvania"), ("ri", "rhode island"), ("sc", "south carolina"),
    ("sd", "south dakota"), ("tn", "tennessee"), ("tx", "texas"), ("ut", "utah"), ("vt", "vermont"), ("va", "virginia"), ("wa", "washington"),
    ("wv", "west virginia"), ("wi", "wisconsin"), ("wy", "wyoming"), ("dc", "district of columbia"),
];
const CA_PROVINCES: &[(&str, &str)] = &[
    ("on", "ontario"), ("bc", "british columbia"), ("qc", "quebec"), ("ab", "alberta"), ("mb", "manitoba"), ("sk", "saskatchewan"),
    ("ns", "nova scotia"), ("nb", "new brunswick"), ("nl", "newfoundland"), ("pe", "prince edward island"),
];
/// Country names and common spellings, mapped to a code. "OTHER" means some country outside the supported list.
const COUNTRY_NAMES: &[(&str, &str)] = &[
    ("united states", "US"), ("united states of america", "US"), ("usa", "US"), ("u.s.", "US"), ("u.s.a.", "US"), ("us", "US"), ("america", "US"),
    ("canada", "CA"), ("united kingdom", "UK"), ("uk", "UK"), ("england", "UK"), ("scotland", "UK"), ("wales", "UK"), ("great britain", "UK"), ("gb", "UK"),
    ("india", "IN"), ("germany", "DE"), ("deutschland", "DE"),
];
const OTHER_COUNTRIES: &[&str] = &[
    "argentina", "australia", "austria", "bangladesh", "belgium", "brazil", "bulgaria", "chile", "china", "colombia", "costa rica", "croatia",
    "cyprus", "czech republic", "czechia", "denmark", "egypt", "estonia", "finland", "france", "greece", "hong kong", "hungary", "indonesia",
    "ireland", "israel", "italy", "japan", "kenya", "latvia", "lithuania", "luxembourg", "malaysia", "malta", "mexico", "morocco", "netherlands",
    "new zealand", "nigeria", "norway", "pakistan", "peru", "philippines", "poland", "portugal", "romania", "serbia", "singapore", "slovakia",
    "slovenia", "south africa", "south korea", "korea", "spain", "sri lanka", "sweden", "switzerland", "taiwan", "thailand", "turkey", "türkiye",
    "ukraine", "united arab emirates", "uae", "uruguay", "vietnam", "saudi arabia", "qatar", "ghana", "ecuador", "guatemala", "armenia",
];
/// Cities that are usually written without a country.
const CITIES: &[(&str, &str)] = &[
    ("new york", "US"), ("nyc", "US"), ("san francisco", "US"), ("sf", "US"), ("bay area", "US"), ("silicon valley", "US"), ("seattle", "US"),
    ("austin", "US"), ("boston", "US"), ("chicago", "US"), ("los angeles", "US"), ("denver", "US"), ("atlanta", "US"), ("mountain view", "US"),
    ("palo alto", "US"), ("menlo park", "US"), ("sunnyvale", "US"), ("san jose", "US"), ("san diego", "US"), ("santa clara", "US"),
    ("redwood city", "US"), ("cupertino", "US"), ("irvine", "US"), ("long beach", "US"), ("portland", "US"), ("miami", "US"), ("dallas", "US"),
    ("houston", "US"), ("phoenix", "US"), ("pittsburgh", "US"), ("philadelphia", "US"), ("washington dc", "US"), ("raleigh", "US"),
    ("salt lake city", "US"), ("minneapolis", "US"), ("detroit", "US"), ("nashville", "US"), ("brooklyn", "US"), ("cambridge, ma", "US"),
    ("toronto", "CA"), ("vancouver, bc", "CA"), ("montreal", "CA"), ("montréal", "CA"), ("ottawa", "CA"), ("calgary", "CA"), ("waterloo", "CA"),
    ("london", "UK"), ("manchester", "UK"), ("edinburgh", "UK"), ("bristol", "UK"), ("cambridge, uk", "UK"),
    ("bangalore", "IN"), ("bengaluru", "IN"), ("hyderabad", "IN"), ("pune", "IN"), ("mumbai", "IN"), ("delhi", "IN"), ("new delhi", "IN"),
    ("gurgaon", "IN"), ("gurugram", "IN"), ("noida", "IN"), ("chennai", "IN"),
    ("berlin", "DE"), ("munich", "DE"), ("münchen", "DE"), ("hamburg", "DE"), ("frankfurt", "DE"), ("cologne", "DE"),
    ("paris", "OTHER"), ("dublin", "OTHER"), ("amsterdam", "OTHER"), ("madrid", "OTHER"), ("barcelona", "OTHER"), ("lisbon", "OTHER"),
    ("warsaw", "OTHER"), ("krakow", "OTHER"), ("prague", "OTHER"), ("bucharest", "OTHER"), ("tallinn", "OTHER"), ("stockholm", "OTHER"),
    ("copenhagen", "OTHER"), ("oslo", "OTHER"), ("helsinki", "OTHER"), ("zurich", "OTHER"), ("vienna", "OTHER"), ("milan", "OTHER"),
    ("tokyo", "OTHER"), ("seoul", "OTHER"), ("sydney", "OTHER"), ("melbourne", "OTHER"), ("sao paulo", "OTHER"), ("são paulo", "OTHER"),
    ("mexico city", "OTHER"), ("buenos aires", "OTHER"), ("bogota", "OTHER"), ("bogotá", "OTHER"), ("tel aviv", "OTHER"), ("dubai", "OTHER"),
    ("manila", "OTHER"), ("jakarta", "OTHER"), ("kuala lumpur", "OTHER"), ("shanghai", "OTHER"), ("beijing", "OTHER"), ("shenzhen", "OTHER"),
    ("taipei", "OTHER"), ("singapore", "OTHER"), ("hong kong", "OTHER"),
];
/// Regions that include several countries.
const REGIONS: &[(&str, &[&str])] = &[
    ("north america", &["US", "CA"]), ("americas", &["US", "CA", "OTHER"]), ("emea", &["UK", "DE", "OTHER"]), ("europe", &["UK", "DE", "OTHER"]),
    ("eu", &["DE", "OTHER"]), ("apac", &["IN", "OTHER"]), ("asia", &["IN", "OTHER"]), ("latam", &["OTHER"]), ("dach", &["DE", "OTHER"]),
    ("worldwide", &["*"]), ("anywhere", &["*"]), ("global", &["*"]), ("international", &["*"]),
];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Place {
    /// Country codes the posting is open in ("US", "CA", "UK", "IN", "DE", "OTHER", or "*" for anywhere). Empty when unknown.
    pub countries: BTreeSet<&'static str>,
    pub remote: bool,
    /// Lower-cased city names found, for matching the user's preferred cities.
    pub cities: Vec<String>,
}

impl Place {
    /// Open to someone who can work in `country`. Unknown locations are allowed: dropping them would lose real jobs.
    pub fn open_in(&self, country: &str) -> bool {
        if country.is_empty() || country == "any" || self.countries.is_empty() || self.countries.contains("*") {
            return true;
        }
        self.countries.iter().any(|c| *c == country)
    }
    pub fn as_codes(&self) -> String {
        self.countries.iter().copied().collect::<Vec<_>>().join(",")
    }
}

static REMOTE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(remote|work from home|wfh|distributed|anywhere)\b").unwrap());
static NOT_REMOTE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(no|not|non)[- ](remote)\b|\bremote[- ]?(is )?not\b|\bonsite only\b|\bon-site only\b").unwrap());

/// "San Francisco, CA; New York, NY", "Remote - US", "Toronto, ON, Canada", "Bengaluru, Karnataka, India", "London".
pub fn parse_location(raw: &str) -> Place {
    let mut p = Place::default();
    let original = raw.trim();
    if original.is_empty() {
        return p;
    }
    p.remote = REMOTE_RE.is_match(original) && !NOT_REMOTE_RE.is_match(original);
    static SPLIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*(?:;|\||/|·|•|\bor\b|\band\b|\n)\s*").unwrap());
    for seg in SPLIT.split(original) {
        let seg_l = seg.to_lowercase();
        let seg_l = seg_l.trim().trim_matches(|c: char| c == '(' || c == ')' || c == '-' || c == '–' || c.is_whitespace());
        if seg_l.is_empty() {
            continue;
        }
        let mut found = false;
        // Parts separated by commas, dashes or parentheses: the last meaningful part usually names the state or country.
        static PARTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*(?:,|\(|\)|\s-\s|\s–\s|:)\s*").unwrap());
        let parts: Vec<&str> = PARTS.split(seg_l).map(str::trim).filter(|s| !s.is_empty()).collect();
        // Region and country words anywhere in the segment.
        for (name, codes) in REGIONS {
            if has_word(seg_l, name) {
                p.countries.extend(codes.iter().copied());
                found = true;
            }
        }
        for (name, code) in COUNTRY_NAMES {
            // "us" and "uk" must be standalone words, and "us" never inside a sentence like "join us".
            let ok = if name.len() <= 3 { parts.iter().any(|x| x == name || x.split_whitespace().any(|w| w == *name && (x.starts_with("remote") || x.len() <= 8))) } else { has_word(seg_l, name) };
            if ok {
                p.countries.insert(code);
                found = true;
            }
        }
        for name in OTHER_COUNTRIES {
            if has_word(seg_l, name) {
                p.countries.insert("OTHER");
                found = true;
            }
        }
        // State or province: a two-letter part after a city ("Austin, TX") or a full state name.
        // Georgia the country, by its cities.
        if ["tbilisi", "batumi", "kutaisi"].iter().any(|c| has_word(seg_l, c)) {
            p.countries.insert("OTHER");
            found = true;
        } else if parts.len() >= 2 {
            for part in &parts[1..] {
                if US_STATES.iter().any(|(code, name)| part == code || part == name) {
                    p.countries.insert("US");
                    found = true;
                }
                if CA_PROVINCES.iter().any(|(code, name)| part == code || part == name) && !US_STATES.iter().any(|(_, n)| part == n) {
                    // "ON" or "Ontario" after a city means Canada. ("CA" is California in a "City, CA" pattern.)
                    if !(part.len() == 2 && US_STATES.iter().any(|(c, _)| c == part)) {
                        p.countries.insert("CA");
                        found = true;
                    }
                }
            }
        } else if parts.len() == 1 {
            let only = parts[0];
            if US_STATES.iter().any(|(_, name)| only == *name && *name != "georgia" && *name != "washington") {
                p.countries.insert("US");
                found = true;
            }
        }
        // A city name only decides the country when the segment names none: "San Jose, Costa Rica" is not in the US.
        let named_country = found;
        for (city, code) in CITIES {
            if has_word(seg_l, city) {
                p.cities.push(city.split(',').next().unwrap_or(city).to_string());
                if !named_country {
                    p.countries.insert(code);
                }
                found = true;
            }
        }
        if !found {
            if let Some(first) = parts.first() {
                if !REMOTE_RE.is_match(first) {
                    p.cities.push(first.to_string());
                }
            }
        }
    }
    // "Vancouver" alone is the Canadian city; Vancouver, Washington says so.
    let lower = original.to_lowercase();
    if p.countries.is_empty() && has_word(&lower, "vancouver") && !has_word(&lower, "wa") && !lower.contains("washington") {
        p.countries.insert("CA");
    }
    // "Georgia" alone is ambiguous; with a US city it is the state, so the country is US only.
    if p.countries.contains("US") && p.countries.contains("OTHER") && original.to_lowercase().contains("georgia") && !OTHER_COUNTRIES.iter().any(|c| *c != "georgia" && has_word(&original.to_lowercase(), c)) {
        p.countries.remove("OTHER");
    }
    p.cities.sort();
    p.cities.dedup();
    p
}

fn has_word(hay: &str, w: &str) -> bool {
    hay.match_indices(w).any(|(i, _)| {
        let before = hay[..i].chars().next_back().map_or(true, |c| !c.is_alphanumeric());
        let after = hay[i + w.len()..].chars().next().map_or(true, |c| !c.is_alphanumeric());
        before && after
    })
}

// ---------- seniority ----------

/// Seniority from the title. `None` when the title doesn't say (most "Software Engineer" postings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Intern,
    Junior,
    Mid,
    Senior,
    Staff,
    Principal,
    Manager,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Intern => "Intern",
            Level::Junior => "Junior",
            Level::Mid => "Mid",
            Level::Senior => "Senior",
            Level::Staff => "Staff",
            Level::Principal => "Principal",
            Level::Manager => "Manager",
        }
    }
    pub fn parse(s: &str) -> Option<Level> {
        Some(match s {
            "Intern" => Level::Intern,
            "Junior" | "Entry" => Level::Junior,
            "Mid" => Level::Mid,
            "Senior" => Level::Senior,
            "Staff" => Level::Staff,
            "Principal" => Level::Principal,
            "Manager" => Level::Manager,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod staff_plus_test {
    #[test]
    fn staff_plus_is_staff() {
        assert_eq!(super::level("Staff+ Hypervisor Engineer, Security Labs"), Some(super::Level::Staff));
        assert_eq!(super::level("Software Engineer (Level 5)"), Some(super::Level::Senior));
    }
}

pub fn level(title: &str) -> Option<Level> {
    // "Member of Technical Staff" is the standard engineer title at many AI labs, not a Staff level.
    let t = format!(" {} ", title.to_lowercase().replace("technical staff", "technical team").replace(['(', ')', ',', '/', '-', '–', '|', ':', '+'], " "));
    let has = |w: &str| t.contains(&format!(" {w} "));
    if has("intern") || has("internship") || has("co op") || has("coop") || t.contains(" summer 20") {
        Some(Level::Intern)
    } else if has("vp") || has("vice president") || has("director") || has("head of") || (has("manager") && !has("product manager") && !has("program manager") && !has("project manager")) || has("engineering manager") {
        Some(Level::Manager)
    } else if has("principal") || has("distinguished") || has("fellow") {
        Some(Level::Principal)
    } else if has("staff") || has("architect") {
        Some(Level::Staff)
    } else if has("senior") || has("sr") || has("sr.") || has("lead") || has("iii") || has("iv") || has("level 3") || has("level 4") || has("level 5") || has("level 6") || has("l5") || has("e5") || trailing_level(&t) >= 3 {
        Some(Level::Senior)
    } else if trailing_level(&t) == 1 || has("new grad") || has("new graduate") || has("graduate") || has("entry level") || has("entry") || has("junior") || has("jr") || has("jr.")
        || has("early career") || has("university") || has("apprentice") || has("associate") || has("i") || has("level 1") || has("l3") || has("e3")
    {
        Some(Level::Junior)
    } else if has("ii") || has("level 2") || has("mid") || has("intermediate") || has("l4") || has("e4") || trailing_level(&t) == 2 {
        Some(Level::Mid)
    } else {
        None
    }
}

/// A level written as a number after the role, as some large employers do: "Full-stack Engineer 4", "Analyst 2".
fn trailing_level(t: &str) -> u32 {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(engineer|developer|scientist|analyst|designer|manager|architect|specialist|administrator|programmer)\s+([1-6])\b").unwrap());
    RE.captures(t).and_then(|c| c[2].parse().ok()).unwrap_or(0)
}

// ---------- years of experience required ----------

static YEARS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:at least|minimum(?: of)?|min\.?)?\s*\b(\d{1,2}|one|two|three|four|five|six|seven|eight|nine|ten)\s*\+?\s*(?:(?:-|–|to)\s*(\d{1,2})\s*\+?\s*)?(?:years?|yrs?)\b(?:\s*of)?([^.\n]{0,70})").unwrap()
});

/// The smallest "N years" requirement that talks about experience. None when the posting doesn't say.
pub fn years_required(text: &str) -> Option<f32> {
    let mut best: Option<f32> = None;
    let mut pos = 0;
    while let Some(c) = YEARS_RE.captures_at(text, pos) {
        // Resume right after the number, so "8+ years ..., or 6+ years" finds both.
        pos = c.get(1).unwrap().end();
        let tail = c.get(3).map_or("", |m| m.as_str()).to_lowercase();
        let start = c.get(0).unwrap().start();
        let before = text[..start].chars().rev().take(60).collect::<String>().chars().rev().collect::<String>().to_lowercase();
        let about_experience = tail.contains("experience") || tail.contains("industry") || tail.contains("professional") || tail.contains("working") || tail.contains("building") || tail.contains("developing") || before.contains("experience");
        // Company age, benefits and vesting talk about years too.
        let not_req = tail.contains("old") || tail.contains("vest") || tail.contains("history") || tail.contains("in business") || before.contains("founded") || before.contains("over the") || before.contains("for the past") || tail.contains("ago");
        if !about_experience || not_req {
            continue;
        }
        let n = word_num(c.get(1).unwrap().as_str());
        if let Some(n) = n {
            if (1.0..=20.0).contains(&n) {
                best = Some(best.map_or(n, |b: f32| b.min(n)));
            }
        }
    }
    best
}

fn word_num(s: &str) -> Option<f32> {
    Some(match s.to_lowercase().as_str() {
        "one" => 1.0,
        "two" => 2.0,
        "three" => 3.0,
        "four" => 4.0,
        "five" => 5.0,
        "six" => 6.0,
        "seven" => 7.0,
        "eight" => 8.0,
        "nine" => 9.0,
        "ten" => 10.0,
        n => n.parse().ok()?,
    })
}

// ---------- titles and role families ----------

/// Lower-case title with abbreviations expanded and level words, team suffixes and punctuation removed.
pub fn title_core(title: &str) -> String {
    let mut t = format!(" {} ", title.to_lowercase());
    // Drop bracketed notes and anything after a team separator: "Software Engineer, Payments (Remote)" → "software engineer".
    static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\([^)]*\)|\[[^\]]*\]").unwrap());
    t = BRACKETS.replace_all(&t, " ").to_string();
    for sep in [" - ", " – ", " — ", ", ", " | ", ": "] {
        if let Some(i) = t.find(sep) {
            let head = &t[..i];
            if head.split_whitespace().count() >= 2 {
                t = format!(" {head} ");
            }
        }
    }
    for (a, b) in [
        (" sr. ", " senior "), (" sr ", " senior "), (" jr. ", " junior "), (" jr ", " junior "), (" swe ", " software engineer "), (" sde ", " software engineer "),
        (" software development engineer ", " software engineer "), (" member of technical staff ", " software engineer "), (" mts ", " software engineer "),
        (" eng ", " engineer "), (" engr ", " engineer "), (" developer ", " engineer "), (" dev ", " engineer "), (" programmer ", " engineer "),
        (" ml ", " machine learning "), (" ai/ml ", " machine learning "), (" front-end ", " frontend "), (" front end ", " frontend "), (" back-end ", " backend "),
        (" back end ", " backend "), (" full-stack ", " fullstack "), (" full stack ", " fullstack "), (" fe ", " frontend "), (" be ", " backend "),
        (" ui ", " frontend "), (" site reliability ", " sre "), (" devops ", " sre "), (" qa ", " quality "), (" sdet ", " quality engineer "),
    ] {
        while t.contains(a) {
            t = t.replace(a, b);
        }
    }
    let t: String = t.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    const DROP: &[&str] = &["senior", "junior", "staff", "principal", "lead", "intern", "new", "grad", "graduate", "entry", "level", "i", "ii", "iii", "iv", "v", "associate", "early", "career", "mid", "the", "a", "and", "of", "remote", "hybrid", "onsite", "us", "usa", "2025", "2026", "2027"];
    t.split_whitespace().filter(|w| !DROP.contains(w)).collect::<Vec<_>>().join(" ")
}

/// Role families. A title can be in more than one ("Machine Learning Engineer" is ml and software).
const FAMILIES: &[(&str, &[&str])] = &[
    ("frontend", &["frontend", "web engineer", "javascript", "react", "design engineer"]),
    ("backend", &["backend", "api engineer", "distributed systems", "server"]),
    ("fullstack", &["fullstack"]),
    ("mobile", &["mobile", "ios", "android", "flutter", "react native"]),
    ("ml", &["machine learning", "ai engineer", "applied scientist", "research engineer", "deep learning", "nlp", "computer vision", "llm", "ai research", "applied ai", "mlops"]),
    ("data_eng", &["data engineer", "analytics engineer", "etl", "data platform"]),
    ("data_sci", &["data scientist", "data science", "quantitative", "statistician", "research scientist"]),
    ("data_an", &["data analyst", "business analyst", "analytics", "bi engineer", "business intelligence"]),
    ("infra", &["sre", "infrastructure", "platform engineer", "cloud engineer", "systems engineer", "devops", "reliability", "kubernetes", "network engineer"]),
    ("security", &["security", "appsec", "detection", "penetration", "cyber"]),
    ("embedded", &["embedded", "firmware", "hardware engineer", "fpga", "asic", "robotics", "autonomy", "silicon"]),
    ("quality", &["quality", "test engineer", "automation engineer"]),
    ("software", &["software engineer", "engineer", "solutions engineer", "forward deployed", "founding engineer", "product engineer", "game", "compiler", "graphics"]),
    ("pm", &["product manager", "program manager", "technical program", "product owner"]),
    ("design", &["designer", "ux", "user experience", "product design"]),
    ("other", &["recruiter", "sales", "account executive", "marketing", "counsel", "legal", "finance", "accountant", "customer success", "support specialist", "operations", "people partner", "hr ", "office manager", "executive assistant"]),
];

pub fn families(core: &str) -> Vec<&'static str> {
    let t = format!(" {core} ");
    let mut out: Vec<&'static str> = FAMILIES.iter().filter(|(_, words)| words.iter().any(|w| t.contains(&format!(" {} ", w.trim())) || (w.contains(' ') && t.contains(w)))).map(|(f, _)| *f).collect();
    // A "manager" title with engineering words is still not an engineering IC role unless it's a product or program manager.
    if out.contains(&"other") && out.len() > 1 {
        out.retain(|f| *f != "software");
    }
    out
}

const ENGINEERING: &[&str] = &["frontend", "backend", "fullstack", "mobile", "ml", "data_eng", "infra", "security", "embedded", "quality", "software"];

/// 0..1: how close a job title is to one target role. Same specialization scores highest; a generic software role
/// is a good fit for any engineering target and the other way round; a different discipline scores low.
pub fn title_fit(job_title: &str, target: &str) -> f64 {
    let jc = title_core(job_title);
    let tc = title_core(target);
    if jc.is_empty() || tc.is_empty() {
        return 0.0;
    }
    if jc == tc {
        return 1.0;
    }
    let jf = families(&jc);
    let tf = families(&tc);
    if jf.contains(&"other") || jf.is_empty() {
        return if word_overlap(&jc, &tc) > 0.6 { 0.5 } else { 0.0 };
    }
    fn specific(f: &[&'static str]) -> Vec<&'static str> { f.iter().filter(|x| **x != "software").copied().collect() }
    let (js, ts) = (specific(&jf), specific(&tf));
    let overlap = word_overlap(&jc, &tc);
    let base = if !ts.is_empty() && js.iter().any(|f| ts.contains(f)) {
        0.9
    } else if ts.is_empty() && jf.iter().any(|f| ENGINEERING.contains(f)) && tf.contains(&"software") {
        // Target "Software Engineer": every engineering specialization fits, generic ones best.
        if js.is_empty() { 0.95 } else if js.iter().any(|f| ["frontend", "backend", "fullstack", "mobile", "infra", "ml", "data_eng"].contains(f)) { 0.8 } else { 0.6 }
    } else if js.is_empty() && jf.contains(&"software") && ts.iter().all(|f| ENGINEERING.contains(f)) {
        // Generic "Software Engineer" for a specialized target: often a fit, the AI step decides.
        0.7
    } else if js.contains(&"fullstack") && ts.iter().any(|f| *f == "frontend" || *f == "backend") || ts.contains(&"fullstack") && js.iter().any(|f| *f == "frontend" || *f == "backend") {
        0.75
    } else if jf.iter().any(|f| ENGINEERING.contains(f)) && tf.iter().any(|f| ENGINEERING.contains(f)) {
        0.35
    } else if js.iter().any(|f| ts.contains(f)) {
        0.8
    } else {
        0.1
    };
    (base + 0.1 * overlap).min(1.0)
}

fn word_overlap(a: &str, b: &str) -> f64 {
    let aw: BTreeSet<&str> = a.split_whitespace().collect();
    let bw: BTreeSet<&str> = b.split_whitespace().collect();
    if aw.is_empty() || bw.is_empty() {
        return 0.0;
    }
    aw.intersection(&bw).count() as f64 / aw.len().max(bw.len()) as f64
}

// ---------- duplicates ----------

/// Same company and same role, whatever the location or source: one posting per (company, role).
/// The posting's own identity from its link, when the job system has one: the same posting found on the new-grad
/// list and on the company board is one job even when the two titles are written differently.
pub fn posting_key(url: &str) -> Option<String> {
    static RES: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| vec![
        ("gh", Regex::new(r"(?i)greenhouse\.io/[^?#]*?/jobs/(\d+)").unwrap()),
        ("gh", Regex::new(r"(?i)[?&]gh_jid=(\d+)").unwrap()),
        ("lever", Regex::new(r"(?i)lever\.co/[^/]+/([0-9a-f-]{36})").unwrap()),
        ("ashby", Regex::new(r"(?i)ashbyhq\.com/[^/]+/([0-9a-f-]{36})").unwrap()),
        ("workable", Regex::new(r"(?i)workable\.com/(?:[^/]+/)?j/([0-9a-z]{6,})").unwrap()),
        ("sr", Regex::new(r"(?i)smartrecruiters\.com/[^/]+/(\d{6,})").unwrap()),
        ("wd", Regex::new(r"(?i)(\w+)\.wd\d+\.myworkdayjobs\.com/.*?_((?:JR|R|REQ)?-?\d{4,}(?:-\d+)?)(?:[/?#]|$)").unwrap()),
    ]);
    for (k, re) in RES.iter() {
        if let Some(c) = re.captures(url) {
            let id = c.iter().skip(1).flatten().map(|m| m.as_str().to_lowercase()).collect::<Vec<_>>().join(":");
            return Some(format!("{k}:{id}"));
        }
    }
    None
}

#[cfg(test)]
mod posting_key_tests {
    use super::posting_key;
    #[test]
    fn same_posting_same_key() {
        assert_eq!(posting_key("https://apply.workable.com/weekday-1/j/F7299B70B0/apply"), posting_key("https://apply.workable.com/j/F7299B70B0"));
        assert_eq!(posting_key("https://boards.greenhouse.io/cloudflare/jobs/8495452?gh_jid=8495452"), Some("gh:8495452".into()));
        assert_eq!(posting_key("http://www.actively.ai/careers?gh_jid=5516477008"), Some("gh:5516477008".into()));
        assert_eq!(posting_key("https://jobs.lever.co/ion/50fd812c-dded-459b-925a-d10c7eeb0a98/apply"), posting_key("https://jobs.lever.co/ion/50fd812c-dded-459b-925a-d10c7eeb0a98"));
        assert_eq!(posting_key("https://example.com/careers/123"), None);
    }
}

pub fn dedup_key(company: &str, title: &str) -> String {
    let c: String = company.to_lowercase().replace(['(', ')', ',', '.'], " ").split_whitespace()
        .filter(|w| !["inc", "llc", "ltd", "corp", "corporation", "co", "the", "technologies", "yc", "gmbh"].contains(w))
        .collect::<Vec<_>>().join(" ").chars().filter(|c| c.is_alphanumeric()).collect();
    format!("{c}|{}", dedup_title(title))
}

/// The title with only location and formatting differences removed. Team names stay, so
/// "Software Engineer, Payments" and "Software Engineer, Infrastructure" remain two roles.
pub fn dedup_title(title: &str) -> String {
    static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^)]*)\)|\[([^\]]*)\]").unwrap());
    let mut t = title.to_lowercase();
    // Bracketed parts that name a place or "remote" are locations, not part of the role.
    t = BRACKETS.replace_all(&t, |c: &regex::Captures| {
        let inner = c.get(1).or_else(|| c.get(2)).map_or("", |m| m.as_str());
        let p = parse_location(inner);
        if p.remote || !p.countries.is_empty() { String::new() } else { format!(" {inner} ") }
    }).to_string();
    // A trailing " - City" or ", Remote" is a location too.
    for sep in [" - ", " – ", " — ", ", ", " | "] {
        if let Some(i) = t.rfind(sep) {
            let tail = &t[i + sep.len()..];
            let p = parse_location(tail);
            if (p.remote || !p.countries.is_empty()) && tail.split_whitespace().count() <= 4 {
                t.truncate(i);
            }
        }
    }
    for (a, b) in [(" sr. ", " senior "), (" sr ", " senior "), (" jr. ", " junior "), (" jr ", " junior "), ("front-end", "frontend"), ("back-end", "backend"), ("full-stack", "fullstack"), ("full stack", "fullstack")] {
        t = format!(" {t} ").replace(a, b);
    }
    t.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------- the most useful part of a description ----------

/// The requirements section if there is one (where skills and years matter), else the start of the text.
pub fn requirements(desc: &str, max: usize) -> String {
    static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(requirements|qualifications|what you.ll need|what we.re looking for|you (?:have|bring|might be a fit)|about you|who you are|minimum qualifications|basic qualifications|must have|skills)\b").unwrap());
    let start = HEAD.find(desc).map(|m| m.start()).unwrap_or(0);
    let s: String = desc[start..].chars().take(max).collect();
    if s.chars().count() < max / 3 && start > 0 {
        return desc.chars().take(max).collect();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(s: &str) -> String {
        parse_location(s).as_codes()
    }

    #[test]
    fn locations() {
        assert_eq!(codes("San Francisco, CA"), "US");
        assert_eq!(codes("Austin, TX; New York, NY"), "US");
        assert_eq!(codes("Remote - US"), "US");
        assert_eq!(codes("Remote (United States)"), "US");
        assert_eq!(codes("Toronto, ON, Canada"), "CA");
        assert_eq!(codes("Vancouver, BC"), "CA");
        assert_eq!(codes("Bogotá, Colombia"), "OTHER");
        assert_eq!(codes("Bengaluru, Karnataka, India"), "IN");
        assert_eq!(codes("London"), "UK");
        assert_eq!(codes("Savannah, Georgia"), "US");
        assert_eq!(codes("Tbilisi, Georgia"), "OTHER");
        assert_eq!(codes("Remote - North America"), "CA,US");
        assert_eq!(codes("Remote"), "");
        assert_eq!(codes("Seattle, WA or Remote"), "US");
        assert_eq!(codes("Berlin, Germany"), "DE");
        assert_eq!(codes("Washington, DC"), "US");
        assert_eq!(codes("Costa Rica, San Jose"), "OTHER");
        assert_eq!(codes("San Jose, CA"), "US");
        assert_eq!(codes("London, ON"), "CA");
        assert_eq!(codes("Atlanta, Georgia"), "US");
        assert_eq!(codes("Remote in USA"), "US");
        assert!(parse_location("Remote").remote);
        assert!(!parse_location("No remote, onsite only in NYC").remote);
        assert!(parse_location("Paris, France").countries.contains("OTHER"));
        assert!(parse_location("Remote - Worldwide").open_in("US"));
        assert!(!parse_location("Toronto, ON").open_in("US"));
        assert!(parse_location("").open_in("US"));
    }

    #[test]
    fn levels() {
        assert_eq!(level("Software Engineer, New Grad 2026"), Some(Level::Junior));
        assert_eq!(level("Software Engineer I"), Some(Level::Junior));
        assert_eq!(level("Software Engineer II"), Some(Level::Mid));
        assert_eq!(level("Senior Software Engineer"), Some(Level::Senior));
        assert_eq!(level("Sr. Backend Engineer"), Some(Level::Senior));
        assert_eq!(level("Staff Engineer, Platform"), Some(Level::Staff));
        assert_eq!(level("Engineering Manager, Payments"), Some(Level::Manager));
        assert_eq!(level("Product Manager"), None);
        assert_eq!(level("Software Engineering Intern (Summer 2026)"), Some(Level::Intern));
        assert_eq!(level("Software Engineer"), None);
        assert_eq!(level("Tech Lead, Mobile"), Some(Level::Senior));
        assert_eq!(level("Member of Technical Staff"), None);
        assert_eq!(level("Full-stack Engineer 4 (TypeScript, Node, AWS)"), Some(Level::Senior));
        assert_eq!(level("Data Analyst 2"), Some(Level::Mid));
        assert_eq!(level("Software Engineer 1"), Some(Level::Junior));
        assert_eq!(level("Senior Member of Technical Staff"), Some(Level::Senior));
    }

    #[test]
    fn years() {
        assert_eq!(years_required("You have 5+ years of professional software experience."), Some(5.0));
        assert_eq!(years_required("3-5 years of experience building web apps"), Some(3.0));
        assert_eq!(years_required("Minimum of two years experience with Python"), Some(2.0));
        assert_eq!(years_required("Experience: 7 years in backend systems"), Some(7.0));
        assert_eq!(years_required("We were founded 10 years ago and have grown fast."), None);
        assert_eq!(years_required("Options vest over 4 years."), None);
        assert_eq!(years_required("Strong CS fundamentals. New grads welcome."), None);
        assert_eq!(years_required("8+ years of experience, or 6+ years with a Master's"), Some(6.0));
    }

    #[test]
    fn titles() {
        assert_eq!(title_core("Sr. Software Engineer - Payments (Remote)"), "software engineer");
        assert_eq!(title_core("SWE II, Infrastructure"), "software engineer");
        assert!(title_fit("Member of Technical Staff", "Software Engineer") > 0.9);
        assert!(title_fit("Frontend Engineer", "Software Engineer") >= 0.8);
        assert!(title_fit("Backend Engineer", "Frontend Engineer") < 0.5);
        assert!(title_fit("Full Stack Developer", "Frontend Engineer") >= 0.75);
        assert!(title_fit("Machine Learning Engineer", "ML Engineer") > 0.9);
        assert!(title_fit("Account Executive", "Software Engineer") < 0.2);
        assert!(title_fit("Software Engineer", "Backend Engineer") >= 0.7);
        assert!(title_fit("Data Scientist", "Software Engineer") < 0.5);
        assert!(title_fit("Senior Product Designer", "Software Engineer") < 0.2);
    }

    #[test]
    fn duplicates() {
        assert_eq!(dedup_key("Stripe", "Software Engineer, Payments (New York)"), dedup_key("Stripe, Inc.", "Software Engineer - Payments"));
        assert_eq!(dedup_key("Ramp", "Software Engineer - Backend (Remote)"), dedup_key("Ramp", "Software Engineer, Backend"));
        assert_eq!(dedup_key("Acme", "Data Engineer - New York, NY"), dedup_key("Acme", "Data Engineer"));
        assert_ne!(dedup_key("Stripe", "Software Engineer, Payments"), dedup_key("Stripe", "Software Engineer, Infrastructure"));
        assert_ne!(dedup_key("Acme", "Backend Engineer"), dedup_key("Acme", "Frontend Engineer"));
        assert_ne!(dedup_key("Acme", "Software Engineer (Machine Learning)"), dedup_key("Acme", "Software Engineer"));
        assert_ne!(dedup_key("Stripe", "Senior Software Engineer"), dedup_key("Stripe", "Software Engineer"));
        assert_ne!(dedup_key("Stripe", "Software Engineer"), dedup_key("Plaid", "Software Engineer"));
    }

    #[test]
    fn requirements_section() {
        let d = "We are a great company with lots of history and perks. ".repeat(10) + "Requirements: Python, Rust, 3+ years of experience.";
        assert!(requirements(&d, 120).starts_with("Requirements"));
    }
}

/// A location that names no place ("2 Locations", "Multiple Locations").
pub fn vague_location(loc: &str) -> bool {
    static V: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*(\d+\s+locations?|multiple locations?|various locations?|see (job )?description)\s*$").unwrap());
    V.is_match(loc)
}

/// The place a job board's own link names when the listing gives none:
/// "…myworkdayjobs.com/AccentureCareers/job/Bengaluru/AGBG-…" → "Bengaluru".
pub fn location_from_url(url: &str) -> Option<String> {
    if !url.contains("myworkdayjobs.com") && !url.contains("myworkdaysite.com") {
        return None;
    }
    let path = url.split("://").nth(1)?.split_once('/')?.1;
    let segs: Vec<&str> = path.split('/').collect();
    let i = segs.iter().position(|s| *s == "job")?;
    let seg = segs.get(i + 1)?;
    if seg.is_empty() || segs.len() < i + 3 {
        return None;
    }
    let place = seg.replace(['-', '_'], " ");
    let place = place.split_whitespace().collect::<Vec<_>>().join(" ");
    (!place.is_empty() && !place.chars().all(|c| c.is_ascii_digit())).then_some(place)
}

#[cfg(test)]
mod place_from_link_tests {
    use super::*;
    #[test]
    fn workday_links_name_the_office() {
        assert_eq!(location_from_url("https://accenture.wd103.myworkdayjobs.com/AccentureCareers/job/Bengaluru/AGBG-Full-Stack_R1"), Some("Bengaluru".into()));
        assert_eq!(location_from_url("https://x.wd5.myworkdayjobs.com/site/job/US-CA-Santa-Clara/SWE_JR1"), Some("US CA Santa Clara".into()));
        assert_eq!(location_from_url("https://boards.greenhouse.io/x/jobs/1"), None);
        assert!(vague_location("2 Locations") && vague_location("Multiple Locations") && !vague_location("Austin, TX"));
        assert!(parse_location("Bengaluru").countries.contains("IN"));
        assert!(parse_location("US CA Santa Clara").countries.contains("US"));
        assert!(parse_location("Vancouver").countries.contains("CA"));
        assert!(parse_location("Vancouver, WA").countries.contains("US"));
    }
}
