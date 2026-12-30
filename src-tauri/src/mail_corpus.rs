//! A test set of realistic hiring emails (real templates from the job systems, with the user's own applications),
//! run against the classifier and the application matcher. The bar: no email filed under the wrong kind or the
//! wrong application. Unsure is allowed (it's held for the user); wrong is not.
#![cfg(test)]
use crate::gmail::{pick, Pick};
use crate::mailclass::{classify, Kind};

struct Case {
    from: &'static str,
    subject: &'static str,
    body: &'static str,
    kind: Option<Kind>,
    company: Option<&'static str>,
}

const fn c(from: &'static str, subject: &'static str, body: &'static str, kind: Option<Kind>, company: Option<&'static str>) -> Case {
    Case { from, subject, body, kind, company }
}

use Kind::*;

static CASES: &[Case] = &[
    // ---- Confirmations, one per job system the user applied through ----
    c("Notion <no-reply@ashbyhq.com>", "Thanks for applying to Notion!", "Hi Alex, Thank you for your interest in Notion! We've received your application for the Software Engineer, New Grad (Dec 2026) role and our team will review it shortly. If your background is a match, we'll reach out to schedule next steps.", Some(Applied), Some("Notion")),
    c("Affirm Recruiting <no-reply@us.greenhouse-mail.io>", "Thank you for applying to Affirm", "Hi Alex, Thank you for applying for the Software Engineer, Early Career (SF) position at Affirm. We have received your application and our team will be reviewing it soon.", Some(Applied), Some("Affirm")),
    c("Twitch <no-reply@us.greenhouse-mail.io>", "Thank you for your application to Twitch", "Hi Alex, Thanks for applying to the Software Dev Engineer I - Security Platform role at Twitch. Your application has been received. If there is a fit, someone will be getting back to you.", Some(Applied), Some("Twitch")),
    c("IMC Trading <no-reply@greenhouse.io>", "Thank you for your application", "Dear Alex, Step one, done! Thank you for applying to the Software Engineer, Early Career position at IMC. We will be in touch shortly with next steps.", Some(Applied), Some("IMC")),
    c("Roblox Recruiting <no-reply@us.greenhouse-mail.io>", "Thank you for applying to Roblox!", "Hi Alex, Thank you for applying to the [2027] Machine Learning Engineer, Early Career role at Roblox! Your application has been received.", Some(Applied), Some("Roblox")),
    c("Northwestern Medicine <noreply@smartrecruiters.com>", "Thank you for your application", "Dear Alex, Thank you for applying for the Quantitative Research Engineer (Griffin Esophageal Center) position at Northwestern Medicine. We have received your application and will review it.", Some(Applied), Some("Northwestern Medicine")),
    c("GitLab <no-reply@greenhouse.io>", "Thank you for applying to GitLab!", "Hi Alex, Thank you for applying to the Intermediate Backend Engineer position at GitLab. We've received your application.", Some(Applied), Some("GitLab")),
    c("Workday <oracle@myworkday.com>", "Application Received: Software Engineer", "Thank you for your interest in Oracle. We have received your application for Software Engineer and will be in touch.", Some(Applied), Some("Oracle")),
    c("LinkedIn <jobs-noreply@linkedin.com>", "Alex, your application was sent to Plaid", "Your application was sent to Plaid. Software Engineer, New Grad - Plaid - San Francisco, CA. Applied on December 20.", Some(Applied), Some("Plaid")),
    // ---- Rejections, including polite ones that mention interviews ----
    c("Affirm Recruiting <no-reply@us.greenhouse-mail.io>", "Update on your application to Affirm", "Hi Alex, Thank you for your interest in the Software Engineer I, Backend role at Affirm and for taking the time to apply. After careful review, we have decided to move forward with other candidates whose experience more closely aligns with our needs at this time.", Some(Rejected), Some("Affirm")),
    c("Twitch <no-reply@us.greenhouse-mail.io>", "Your application to Twitch", "Hi Alex, thank you for interviewing interest in the Software Engineer I, Payments role. Unfortunately, we will not be moving forward with your application at this time. We encourage you to apply to future roles.", Some(Rejected), Some("Twitch")),
    c("Notion <no-reply@ashbyhq.com>", "Your application to Notion", "Hi Alex, Thank you for your interest in the Software Engineer, Early Career (AI) role at Notion. Unfortunately we've decided to pursue other candidates for this position. We hope you'll consider Notion again in the future.", Some(Rejected), Some("Notion")),
    c("Roblox Recruiting <no-reply@us.greenhouse-mail.io>", "Roblox | Application Update", "Hi Alex, Thank you for your interest in Roblox. We received many strong applications, and unfortunately we have decided not to move forward with your candidacy for the Software Engineer, Early Career role.", Some(Rejected), Some("Roblox")),
    c("Talent at Plaid <recruiting@plaid.com>", "Plaid application update", "We regret to inform you that the position has been filled.", Some(Rejected), Some("Plaid")),
    // ---- Assessments and interviews ----
    c("IMC Trading <no-reply@hackerrank.com>", "IMC Software Engineer Online Assessment", "Hi Alex, You've been invited to complete the coding challenge for Software Engineer, Early Career at IMC. Please complete the assessment within 7 days.", Some(Assessment), Some("IMC")),
    c("CodeSignal <noreply@codesignal.com>", "Roblox has invited you to take a CodeSignal assessment", "Roblox has invited you to complete a General Coding Assessment for the [2027] Machine Learning Engineer, Early Career role.", Some(Assessment), Some("Roblox")),
    c("Jane Kim <jane.kim@notion.so>", "Notion - next steps", "Hi Alex, Thanks for applying to the Software Engineer, New Grad (Dec 2026) role. I'd love to schedule a 30 minute recruiter call with you this week. Please share your availability or pick a time here: https://calendly.com/janekim", Some(Interview), Some("Notion")),
    c("GoodTime <scheduling@goodtime.io>", "Interview Invitation: Affirm Technical Interview", "Hi Alex, Affirm would like to invite you to a technical interview for Software Engineer, Early Career (SF). Please select a time that works for you.", Some(Interview), Some("Affirm")),
    // ---- Offers ----
    c("Sam Lee <sam@imc.com>", "Your offer from IMC", "Hi Alex, We're delighted to extend an offer for the Software Engineer, Early Career role. Your offer letter is attached.", Some(Offer), Some("IMC")),
    // ---- Not about an application: must never touch the tracker ----
    c("LinkedIn Job Alerts <jobalerts-noreply@linkedin.com>", "30+ new jobs for Software Engineer in Los Angeles", "Software Engineer jobs you may be interested in. Notion is hiring. Affirm is hiring. Unsubscribe from these alerts.", Some(NotJob), None),
    c("LinkedIn <jobs-noreply@linkedin.com>", "Software Engineer at Twitch and 9 more jobs", "Jobs you may be interested in: Twitch - Software Engineer I, Commerce. Recommended jobs for you.", Some(NotJob), None),
    c("Glassdoor <noreply@glassdoor.com>", "Notion is hiring: Software Engineer", "New jobs matching your search. Notion is hiring Software Engineer.", Some(NotJob), None),
    c("Simplify <hello@simplify.jobs>", "Weekly digest: new grad roles", "Here are this week's new grad roles. Applications open at Stripe, Roblox and more.", Some(NotJob), None),
];

#[test]
fn every_email_files_correctly_or_waits() {
    let mut wrong = vec![];
    let mut held = 0;
    for (i, t) in CASES.iter().enumerate() {
        let v = classify(t.from, t.subject, t.body);
        match (v.kind, t.kind) {
            (None, _) => held += 1,
            (Some(got), Some(want)) if got == want => {}
            (got, want) => wrong.push(format!("#{i} {:?}: got {got:?}, want {want:?}", t.subject)),
        }
        if let (Some(want), Some(k)) = (t.company, v.kind) {
            if k != NotJob {
                let got = v.company.clone().unwrap_or_default();
                if crate::mailclass::company_key(&got) != crate::mailclass::company_key(want) {
                    wrong.push(format!("#{i} {:?}: company {got:?}, want {want:?}", t.subject));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "filed wrongly:\n{}", wrong.join("\n"));
    // Held is safe but costs the user a look; keep it rare.
    assert!(held * 10 <= CASES.len(), "{held} of {} emails held", CASES.len());
}

fn apps() -> Vec<(String, String, String)> {
    [
        ("tw-irvine", "Twitch", "Software Dev Engineer I - Security Platform (Irvine)"),
        ("tw-pay", "Twitch", "Software Engineer I, Payments (SF)"),
        ("no-ng", "Notion", "Software Engineer, New Grad (Dec 2026)"),
        ("no-ai", "Notion", "Software Engineer, Early Career (AI)"),
        ("af-sf", "Affirm", "Software Engineer, Early Career (SF)"),
        ("af-be", "Affirm", "Software Engineer I, Backend (Remote US)"),
        ("rb-swe", "Roblox", "Software Engineer, Early Career"),
        ("rb-ml", "Roblox", "[2027] Machine Learning Engineer, Early Career"),
        ("imc", "IMC Trading", "Software Engineer, Early Career (Chicago)"),
        ("gl", "GitLab", "Intermediate Backend Engineer"),
    ].iter().map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string())).collect()
}

/// The emails above, matched to the user's real applications: twins at the same company must go to the right one.
#[test]
fn each_email_reaches_the_right_application() {
    let rows = apps();
    let expect: &[(usize, Pick)] = &[
        (0, Pick::One("no-ng".into())),
        (1, Pick::One("af-sf".into())),
        (2, Pick::One("tw-irvine".into())),
        (3, Pick::One("imc".into())),
        (4, Pick::One("rb-ml".into())),
        (9, Pick::One("af-be".into())),
        (10, Pick::One("tw-pay".into())),
        (11, Pick::One("no-ai".into())),
        (12, Pick::One("rb-swe".into())),
        (14, Pick::One("imc".into())),
        (15, Pick::One("rb-ml".into())),
        (16, Pick::One("no-ng".into())),
        (17, Pick::One("af-sf".into())),
    ];
    let mut wrong = vec![];
    for (i, want) in expect {
        let t = &CASES[*i];
        let v = classify(t.from, t.subject, t.body);
        let co = v.company.clone().or(t.company.map(String::from)).unwrap_or_default();
        let got = pick(&rows, &co, v.role.as_deref(), &format!("{}\n{}", t.subject, t.body));
        if &got != want {
            wrong.push(format!("#{i} {:?}: got {got:?}, want {want:?} (role {:?})", t.subject, v.role));
        }
    }
    assert!(wrong.is_empty(), "matched wrongly:\n{}", wrong.join("\n"));
}

/// Nothing in the email says which of two roles: the user is asked, never a guess.
#[test]
fn ambiguous_email_is_held_not_guessed() {
    let rows = apps();
    let got = pick(&rows, "Twitch", None, "Hi Alex, thanks for your patience. We'll be in touch soon about your application.");
    assert_eq!(got, Pick::Many(vec!["tw-irvine".into(), "tw-pay".into()]));
    assert_eq!(pick(&rows, "Stripe", None, ""), Pick::None);
    assert_eq!(pick(&rows, "GitLab", None, ""), Pick::One("gl".into()));
}
