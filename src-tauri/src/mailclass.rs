//! Reads job emails on this computer and decides what each one means for an application.
//! Rules only, no AI: most hiring emails come from a few job systems and say the same things. An email the
//! rules aren't sure about is marked unclear and held until the user chooses to ask the AI or decides themselves.
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// "Thanks for applying", "we received your application"
    Applied,
    /// Online assessment, coding challenge, take-home
    Assessment,
    /// Interview invite or scheduling
    Interview,
    Offer,
    Rejected,
    /// Not about a job application (newsletters, job alerts, marketing)
    NotJob,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Applied => "applied",
            Kind::Assessment => "assessment",
            Kind::Interview => "interviewing",
            Kind::Offer => "offer",
            Kind::Rejected => "rejected",
            Kind::NotJob => "not_job",
        }
    }
    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "applied" => Kind::Applied,
            "assessment" => Kind::Assessment,
            "interviewing" | "interview" => Kind::Interview,
            "offer" => Kind::Offer,
            "rejected" => Kind::Rejected,
            "not_job" | "ignore" => Kind::NotJob,
            _ => return None,
        })
    }
    /// How far along the pipeline a status is. A status never moves backwards because of an email,
    /// except to Rejected, which can follow anything.
    pub fn rank(s: &str) -> i32 {
        match s {
            "applied" => 1,
            "assessment" => 2,
            "interviewing" => 3,
            "offer" => 4,
            "rejected" | "withdrawn" => 5,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    /// None when the rules aren't sure: the email is held for the user.
    pub kind: Option<Kind>,
    pub confidence: f32,
    pub company: Option<String>,
    pub role: Option<String>,
}

/// Senders that are job systems. An email from one of them is about a job, whatever it says.
const ATS_SENDERS: &[&str] = &[
    "greenhouse.io", "greenhouse-mail.io", "lever.co", "hire.lever.co", "ashbyhq.com", "myworkday.com", "myworkdayjobs.com", "workday.com",
    "smartrecruiters.com", "workablemail.com", "workable.com", "icims.com", "jobvite.com", "breezy.hr", "recruitee.com", "bamboohr.com",
    "successfactors.com", "taleo.net", "rippling.com", "dover.com", "gem.com", "hackerrank.com", "codesignal.com", "hirevue.com", "goodtime.io",
    "calendly.com", "wellfound.com", "ycombinator.com", "jazzhr.com", "teamtailor.com", "pinpointhq.com", "personio.de", "avature.net",
];
/// Job-alert and marketing senders: about jobs, but not about an application.
const ALERT_SENDERS: &[&str] = &["jobalerts-noreply@linkedin.com", "jobs-listings@linkedin.com", "alert@indeed.com", "noreply@glassdoor.com", "messages-noreply@linkedin.com", "invitations@linkedin.com", "news@", "newsletter", "digest@", "marketing@", "hello@simplify.jobs"];
/// LinkedIn sends both job alerts and "your application was sent" from this address; only the second is an application.
const LINKEDIN_JOBS: &str = "jobs-noreply@linkedin.com";

struct Rule {
    kind: Kind,
    re: Regex,
    weight: f32,
}

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let r = |kind, pat: &str, weight| Rule { kind, re: Regex::new(&format!("(?i){pat}")).unwrap(), weight };
    vec![
        // Rejections: strongest signals, checked against the whole text.
        r(Kind::Rejected, r"\bunfortunately\b", 1.2),
        r(Kind::Rejected, r"(not|won.?t) (be )?(moving|move) forward|decided to (move|proceed) forward with other|pursue other candidates|other candidates (whose|who)", 2.5),
        r(Kind::Rejected, r"(not|unable to) (to )?(offer you|proceed with your (application|candidacy))|will not be (proceeding|moving|progressing)|no longer (being )?considered|not (been )?selected", 2.5),
        r(Kind::Rejected, r"(position|role|requisition) (has been|was) (filled|closed|cancelled)|decided not to (move|proceed)", 2.0),
        r(Kind::Rejected, r"regret to inform|we.?ve decided to go (in )?(a|another) direction", 2.5),
        r(Kind::Rejected, r"(decided|chosen) to (pursue|move forward with|proceed with) (other|another|a different) (candidates?|applicants?)|not (to )?be moving forward with your|we.?re (not|unable to) (able to )?(move|moving) (you )?forward|isn.?t a match at this time|won.?t be (moving|progressing)", 2.5),
        // Offers.
        r(Kind::Offer, r"(pleased|delighted|excited|happy) to (extend|offer you)|offer letter|extend (you )?an offer|your offer (from|with|at)", 3.0),
        // Interviews.
        r(Kind::Interview, r"\b(schedule|book|set up|arrange) (a|an|your)? ?(time|call|chat|interview|conversation|phone screen)", 2.0),
        r(Kind::Interview, r"\binterview\b", 1.0),
        r(Kind::Interview, r"phone screen|recruiter (call|screen)|onsite|on-site interview|virtual onsite|technical (interview|screen)|hiring manager (call|interview|chat)", 2.0),
        r(Kind::Interview, r"(your|share your) availability|calendly\.com|goodtime\.io|select a time|pick a time|invitation:", 1.6),
        r(Kind::Interview, r"(would like|want|love) to (move you forward|invite you|speak with you|learn more about you)|next round", 1.6),
        // Assessments.
        r(Kind::Assessment, r"hackerrank|codesignal|codility|coderpad|karat|testgorilla|hirevue", 2.4),
        r(Kind::Assessment, r"(online|coding|technical) (assessment|challenge|test|exercise)|take[- ]home|\bOA\b|skills assessment|complete the (assessment|challenge)", 2.4),
        // Confirmations.
        r(Kind::Applied, r"thank(s| you) for (applying|your application|submitting)|(we|we.ve) (have )?received your application|application (has been )?(received|submitted)|successfully (applied|submitted)", 2.4),
        r(Kind::Applied, r"thank(s| you) for (your )?interest in|your application (to|for) .{0,60} (is|was) (received|in)", 1.4),
        r(Kind::Applied, r"your application was sent to|application (is|has been) (in|under) review|we.?ve got your application|we have your application|confirm(ing)? (that )?we.?ve received|application submitted", 2.4),
        // Not about an application.
        r(Kind::NotJob, r"job alert|jobs you may be interested|recommended jobs|new jobs (for|matching)|unsubscribe from (these|job) (alerts|emails)|weekly digest|is hiring|people also viewed", 2.2),
    ]
});

/// Decides what a job email means. `from` is "Name <address>", `body` is plain text.
pub fn classify(from: &str, subject: &str, body: &str) -> Verdict {
    let from_l = from.to_lowercase();
    let subject_l = subject.to_lowercase();
    let text = format!("{subject}\n{}", body.chars().take(6000).collect::<String>());
    let from_ats = ATS_SENDERS.iter().any(|d| from_l.contains(d));
    let linkedin_applied = from_l.contains(LINKEDIN_JOBS) && Regex::new(r"(?i)your application was (sent|submitted|viewed)|you applied (to|for)|application (sent|submitted) to").unwrap().is_match(&text);
    let alert = !linkedin_applied && (ALERT_SENDERS.iter().any(|d| from_l.contains(d)) || from_l.contains(LINKEDIN_JOBS));
    let from_ats = from_ats || linkedin_applied;
    let mut scores: Vec<(Kind, f32)> = vec![];
    for rule in RULES.iter() {
        let hits = rule.re.find_iter(&text).count().min(3) as f32;
        if hits > 0.0 {
            let subject_bonus = if rule.re.is_match(&subject_l) { 1.0 } else { 0.0 };
            add(&mut scores, rule.kind, rule.weight * (1.0 + 0.25 * (hits - 1.0)) + subject_bonus);
        }
    }
    if alert {
        add(&mut scores, Kind::NotJob, 3.0);
    }
    // A rejection usually also thanks you for applying and mentions interviewing; rejection wins over those.
    fn get(scores: &[(Kind, f32)], k: Kind) -> f32 {
        scores.iter().find(|(x, _)| *x == k).map_or(0.0, |(_, s)| *s)
    }
    if get(&scores, Kind::Rejected) >= 2.0 {
        dampen(&mut scores, Kind::Applied, 0.3);
        dampen(&mut scores, Kind::Interview, 0.4);
        dampen(&mut scores, Kind::Assessment, 0.5);
    }
    // "Thanks for applying … we'll reach out to schedule an interview if …" is a confirmation, not an invite.
    static CONDITIONAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bif (your|you|we|there).{0,80}(interview|next steps|reach out|contact you)|should (your|we).{0,60}(move forward|interview)").unwrap());
    if get(&scores, Kind::Applied) >= 2.0 && CONDITIONAL.is_match(&text) {
        dampen(&mut scores, Kind::Interview, 0.3);
        dampen(&mut scores, Kind::Rejected, 0.5);
    }
    scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    let (company, role) = extract_company_role(from, subject, body);
    let (top, second) = (scores.first().copied(), scores.get(1).map_or(0.0, |s| s.1));
    let kind = match top {
        // Sure enough: a clear winner, strong enough, from a job system or with a very clear signal.
        Some((k, s)) if s >= 2.0 && s - second >= 1.0 && (from_ats || s >= 2.6 || k == Kind::NotJob) => Some(k),
        _ => None,
    };
    let confidence = match top {
        Some((_, s)) => ((s - second) / 3.0).clamp(0.0, 1.0),
        None => 0.0,
    };
    Verdict { kind, confidence, company, role }
}

fn add(scores: &mut Vec<(Kind, f32)>, k: Kind, s: f32) {
    if let Some(x) = scores.iter_mut().find(|(x, _)| *x == k) {
        x.1 += s;
    } else {
        scores.push((k, s));
    }
}

fn dampen(scores: &mut [(Kind, f32)], k: Kind, by: f32) {
    if let Some(x) = scores.iter_mut().find(|(x, _)| *x == k) {
        x.1 *= by;
    }
}

/// Company and role from the usual phrasings: "Your application to Stripe", "Thank you for applying to the
/// Software Engineer position at Stripe", "Stripe Recruiting <no-reply@greenhouse.io>".
pub fn extract_company_role(from: &str, subject: &str, body: &str) -> (Option<String>, Option<String>) {
    static ROLE_AT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:[Ff]or|[Tt]o) (?:the |our |a )?(?P<role>[A-Z\[][\w/&+.,()\[\] -]{2,70}?) (?:position |role |opening |job )?(?:at|with) (?P<co>[A-Z][\w&.' -]{1,40}?)(?:[.!,\n]| -| team|$)").unwrap());
    // Only the keywords ignore case: the company must start with a capital ("applying to the Software…" isn't a company).
    static AT_CO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i:application|applying|applied|interest|interview|candidacy|offer)(?: \w+){0,3} (?i:to|at|with|in|from) (?P<co>[A-Z][\w&.' -]{1,40}?)(?:[.!,?\n]| -| team| for| and|$)").unwrap());
    // "Roblox has invited you…", "Affirm would like to invite you…"
    static INVITES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)(?:^|[.!] |\b(?:Hi|Hello|Dear) \w+, )(?P<co>[A-Z][\w&.' -]{1,40}?) (?:has invited you|would like to invite you|invites you|is inviting you|would like to schedule)").unwrap());
    // Subjects like "Notion - next steps", "Roblox | Application Update", "IMC: Online Assessment".
    static SUBJ_CO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:Re: |Fwd?: )?(?P<co>[A-Z][\w&.' ]{1,30}?) ?(?:-|\||:|–) ").unwrap());
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^\s*"?(?P<name>[^"<@]+?)"?\s*<"#).unwrap());
    let text = format!("{subject}\n{}", body.chars().take(1500).collect::<String>());
    let from_l = from.to_lowercase();
    let addr = from_l.rsplit('<').next().unwrap_or(&from_l).trim_end_matches('>').trim().to_string();
    let domain = addr.rsplit('@').next().unwrap_or("").to_string();
    // Scheduling and test tools write on a company's behalf: their own name is never the company.
    const VENDORS: &[&str] = &["codesignal", "hackerrank", "goodtime", "calendly", "codility", "karat", "hirevue", "coderpad", "testgorilla", "linkedin", "workday", "greenhouse", "lever", "ashby", "smartrecruiters", "icims", "indeed", "glassdoor", "gem", "paradox", "rippling", "jobvite", "taleo", "workable"];
    let generic_name = |n: &str| {
        let l = n.to_lowercase();
        ["no-reply", "noreply", "notifications", "do not reply", "donotreply", "scheduling", "recruiting team", "talent team", "careers"].iter().any(|g| l == *g || l.contains(g)) || VENDORS.iter().any(|v| l.contains(v))
    };
    let via_tool = ATS_SENDERS.iter().any(|d| domain.ends_with(d)) || domain.contains("linkedin.com") || domain.contains("workday");
    let personal_mail = ["gmail.com", "outlook.com", "yahoo.com", "hotmail.com", "icloud.com"].contains(&domain.as_str());
    let mut role = None;
    let mut company = None;
    if let Some(c) = ROLE_AT.captures(&text) {
        role = c.name("role").map(|m| m.as_str().trim().trim_end_matches(" position").to_string());
        company = c.name("co").map(|m| m.as_str().trim().to_string());
    }
    let ok = |c: &str| !generic_name(c) && !c.to_lowercase().starts_with("the ") && c.split_whitespace().count() <= 5;
    if company.is_none() {
        company = INVITES.captures(&text).and_then(|c| c.name("co")).map(|m| m.as_str().trim().to_string()).filter(|c| ok(c));
    }
    if company.is_none() {
        company = AT_CO.captures_iter(&text).filter_map(|c| c.name("co").map(|m| m.as_str().trim().to_string())).find(|c| ok(c));
    }
    if company.is_none() {
        company = SUBJ_CO.captures(subject).and_then(|c| c.name("co")).map(|m| m.as_str().trim().to_string())
            .filter(|c| ok(c) && !["re", "fwd", "update", "application", "interview", "invitation", "your", "thank you", "thanks"].contains(&c.to_lowercase().as_str()));
    }
    // A company's own mail server says who it is: jane.kim@notion.so → Notion. A person's name in the sender
    // ("Sam Lee <sam@imc.com>") is not.
    if company.is_none() && !via_tool && !personal_mail && !domain.is_empty() {
        let parts: Vec<&str> = domain.split('.').collect();
        if parts.len() >= 2 {
            let base = parts[parts.len() - 2];
            let base = if ["co", "com"].contains(&base) && parts.len() >= 3 { parts[parts.len() - 3] } else { base };
            if base.len() >= 2 && !VENDORS.contains(&base) {
                company = Some(if base.len() <= 4 { base.to_uppercase() } else { let mut c = base.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() });
            }
        }
    }
    if company.is_none() && via_tool {
        // "Stripe Recruiting <no-reply@greenhouse.io>", "Talent at Ramp", "Notion Careers" → the company name.
        if let Some(n) = NAME.captures(from).and_then(|c| c.name("name")) {
            let n = n.as_str();
            static SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*(recruiting|recruitment|talent( acquisition| team)?|careers|hiring( team)?|jobs|people( team| ops)?|hr|team)\s*$").unwrap());
            static PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(talent|recruiting|careers|hiring|the) (at|@) ").unwrap());
            let c = PREFIX.replace(&SUFFIX.replace(n, ""), "").trim().to_string();
            if !c.is_empty() && ok(&c) && c.split_whitespace().count() <= 4 {
                company = Some(c);
            }
        }
    }
    if company.is_none() && !via_tool && !personal_mail {
        // A named team at a company's own domain we couldn't read: still better than nothing.
        if let Some(n) = NAME.captures(from).and_then(|c| c.name("name")) {
            static TEAMISH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(recruiting|talent|careers|hiring)").unwrap());
            let n = n.as_str().trim();
            if TEAMISH.is_match(n) {
                static SUFFIX2: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\s*(recruiting|recruitment|talent( acquisition| team)?|careers|hiring( team)?)\s*$|^(talent|recruiting|careers) (at|@) ").unwrap());
                let c = SUFFIX2.replace_all(n, "").trim().to_string();
                if !c.is_empty() && ok(&c) {
                    company = Some(c);
                }
            }
        }
    }
    let clean = |s: String| s.trim_matches(|c: char| !c.is_alphanumeric() && c != ')' && c != ']').to_string();
    (company.map(clean).filter(|c| c.len() > 1), role.map(clean).filter(|r| r.len() > 2))
}

/// Whether two company names mean the same company: "IMC" and "IMC Trading", "Stripe, Inc." and "Stripe",
/// but not "Notion" and "Notional". One name's words must be the start of the other's.
pub fn same_company(a: &str, b: &str) -> bool {
    let (ka, kb) = (company_key(a), company_key(b));
    if ka.is_empty() || kb.is_empty() {
        return false;
    }
    if ka == kb {
        return true;
    }
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase().replace(['.', ',', '\''], " ").split_whitespace()
            .filter(|w| !["inc", "llc", "ltd", "corp", "corporation", "co", "the", "technologies", "labs", "hq", "ai"].contains(w)).map(String::from).collect()
    };
    let (wa, wb) = (words(a), words(b));
    let (short, long) = if wa.len() <= wb.len() { (&wa, &wb) } else { (&wb, &wa) };
    !short.is_empty() && long.starts_with(short) && short.concat().len() >= 3
}

/// Normalized company name for matching an email to an application.
pub fn company_key(s: &str) -> String {
    s.to_lowercase().replace(['.', ',', '\''], " ").split_whitespace()
        .filter(|w| !["inc", "llc", "ltd", "corp", "corporation", "co", "the", "technologies", "labs", "hq", "ai"].contains(w))
        .collect::<String>()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(from: &str, subject: &str, body: &str) -> Option<Kind> {
        classify(from, subject, body).kind
    }

    #[test]
    fn confirmations() {
        assert_eq!(kind("Stripe <no-reply@greenhouse.io>", "Thank you for applying to Stripe", "Hi Alex, thanks for applying to the Software Engineer, New Grad position at Stripe. Our team will review your application and if your experience matches, we'll reach out to schedule an interview."), Some(Kind::Applied));
        assert_eq!(kind("Ramp Recruiting <no-reply@hire.lever.co>", "We received your application", "We have received your application for Backend Engineer at Ramp."), Some(Kind::Applied));
    }

    #[test]
    fn rejections_beat_politeness() {
        assert_eq!(kind("Notion <no-reply@ashbyhq.com>", "Your application to Notion", "Thank you for your interest in the Software Engineer role at Notion. Unfortunately, we have decided to move forward with other candidates whose experience more closely matches our needs. We wish you the best."), Some(Kind::Rejected));
        assert_eq!(kind("Datadog <careers@datadoghq.com>", "Update on your application", "After careful consideration, we will not be moving forward with your application at this time."), Some(Kind::Rejected));
        assert_eq!(kind("Talent at Plaid <recruiting@plaid.com>", "Plaid application update", "We regret to inform you that the position has been filled."), Some(Kind::Rejected));
    }

    #[test]
    fn interviews_and_assessments() {
        assert_eq!(kind("Jane Doe <jane@figma.com>", "Figma - next steps", "Hi Alex, I'd love to schedule a phone screen with you this week. Please share your availability or pick a time here: https://calendly.com/jane"), Some(Kind::Interview));
        assert_eq!(kind("Scale AI <no-reply@hackerrank.com>", "Scale AI Online Assessment", "You've been invited to complete the coding challenge for Machine Learning Engineer at Scale AI. Please complete the assessment within 7 days."), Some(Kind::Assessment));
    }

    #[test]
    fn offers() {
        assert_eq!(kind("Sam <sam@rippling.com>", "Your offer from Rippling", "We're delighted to extend an offer for the Software Engineer role. Your offer letter is attached."), Some(Kind::Offer));
    }

    #[test]
    fn alerts_are_not_applications() {
        assert_eq!(kind("LinkedIn <jobalerts-noreply@linkedin.com>", "30 new jobs for Software Engineer", "Jobs you may be interested in: Software Engineer at Stripe..."), Some(Kind::NotJob));
    }

    #[test]
    fn unclear_is_held() {
        // A personal note with no clear signal: held for the user, not guessed.
        assert_eq!(kind("Alex <alex@acme.com>", "Quick question", "Hey, are you still looking? Let's catch up sometime."), None);
        assert_eq!(kind("Acme <no-reply@greenhouse.io>", "Acme update", "There's an update on your application. Log in to view it."), None);
    }

    #[test]
    fn companies_and_roles() {
        assert_eq!(extract_company_role("Stripe <no-reply@greenhouse.io>", "Thank you for applying", "thanks for applying to the Software Engineer position at Stripe."), (Some("Stripe".into()), Some("Software Engineer".into())));
        assert_eq!(extract_company_role("Ramp Recruiting <no-reply@hire.lever.co>", "We received your application", "Thanks!").0, Some("Ramp".into()));
        assert_eq!(extract_company_role("Talent at Plaid <recruiting@plaid.com>", "Update", "").0, Some("Plaid".into()));
        assert_eq!(extract_company_role("Notifications <no-reply@greenhouse.io>", "Your application to Datadog", "").0, Some("Datadog".into()));
        assert_eq!(company_key("Stripe, Inc."), company_key("stripe"));
    }
}
