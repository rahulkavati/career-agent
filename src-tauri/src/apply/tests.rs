use super::*;
use std::sync::atomic::AtomicBool;

fn obs(url: &str, kind: &str) -> Obs {
    Obs { url: url.into(), ready: true, kind: kind.into(), heading: "My Information".into(), step_key: "k1".into(), fields: 4, ..Default::default() }
}

#[test]
fn tenants_and_posting_refs() {
    assert_eq!(tenant_of("https://nvidia.wd5.myworkdayjobs.com/en-US/NVIDIAExternalCareerSite/job/Santa-Clara/Engineer_JR1990001/apply"), "nvidia.wd5.myworkdayjobs.com/nvidiaexternalcareersite");
    assert_eq!(tenant_of("http://127.0.0.1:47811/acme/job/ACME-101/apply/step-2"), "127.0.0.1/acme");
    assert_eq!(tenant_of("https://job-boards.greenhouse.io/embed/job_app?for=mongodb&token=8383896"), "job-boards.greenhouse.io/mongodb");
    assert_eq!(tenant_of("https://jobs.lever.co/acme/1234/apply"), "jobs.lever.co/acme");
    assert_eq!(ref_of("https://nvidia.wd5.myworkdayjobs.com/en-US/Site/job/Santa-Clara/Engineer_JR1990001/apply/applyManually").as_deref(), Some("JR1990001"));
    assert_eq!(ref_of("https://x.wd1.myworkdayjobs.com/Site/job/Remote/Engineer_R-12345").as_deref(), None);
    assert_eq!(ref_of("https://x.wd1.myworkdayjobs.com/Site/job/Remote/Engineer_R12345").as_deref(), Some("R12345"));
    assert_eq!(ref_of("http://127.0.0.1:47811/acme/job/ACME-101/apply/step-3").as_deref(), Some("ACME-101"));
    assert_eq!(origin_of("http://127.0.0.1:47811/acme/job/ACME-101"), "http://127.0.0.1:47811");
}

#[test]
fn a_page_must_belong_to_the_same_application() {
    let b = binding_for("Acme Robotics", "http://127.0.0.1:47811/acme/job/ACME-101");
    let mut o = obs("http://127.0.0.1:47811/acme/job/ACME-101/apply/step-1", "form");
    o.employer = Some("Acme Robotics".into());
    o.posting_ref = Some("ACME-101".into());
    assert_eq!(check(&b, &o), Verdict::Ok);
    // Same job system, another employer's portal.
    let mut g = o.clone();
    g.url = "http://127.0.0.1:47811/globex/job/GLX-201/apply".into();
    assert!(matches!(check(&b, &g), Verdict::Wrong(_)));
    // Same employer, another posting.
    let mut p = o.clone();
    p.posting_ref = Some("ACME-102".into());
    p.url = "http://127.0.0.1:47811/acme/job/ACME-102/apply/step-1".into();
    assert!(matches!(check(&b, &p), Verdict::Wrong(_)));
    // The page names another company.
    let mut e = o.clone();
    e.employer = Some("Globex Labs".into());
    assert!(matches!(check(&b, &e), Verdict::Wrong(_)));
    // A sign-in page, on the portal or at an identity provider, pauses.
    let mut l = o.clone();
    l.kind = "login".into();
    l.url = "http://127.0.0.1:47811/acme/login?next=x".into();
    assert_eq!(check(&b, &l), Verdict::Login);
    l.url = "https://login.microsoftonline.com/common/oauth2/authorize".into();
    assert_eq!(check(&b, &l), Verdict::Login);
    // But another employer's sign-in on the same system is the wrong place, not a sign-in to wait through.
    l.url = "http://127.0.0.1:47811/globex/login".into();
    assert!(matches!(check(&b, &l), Verdict::Wrong(_)));
    // Another site entirely.
    let mut x = o.clone();
    x.url = "https://evil.example/acme/job/ACME-101".into();
    assert!(matches!(check(&b, &x), Verdict::Wrong(_)));
    assert!(employer_matches("Acme Robotics Careers", "Acme Robotics, Inc."));
    assert!(!employer_matches("Globex Labs", "Acme Robotics"));
}

#[test]
fn embedded_forms_are_followed_only_to_this_employers_job_system_page() {
    let b = binding_for("MongoDB", "https://www.mongodb.com/careers/jobs/8383896");
    assert!(frame_allowed(&b, "mongodb", "https://job-boards.greenhouse.io/embed/job_app?for=mongodb&token=8383896"));
    assert!(!frame_allowed(&b, "mongodb", "https://job-boards.greenhouse.io/embed/job_app?for=othercorp&token=1"));
    assert!(!frame_allowed(&b, "mongodb", "https://greenhouse.io.evil.example/embed/job_app?for=mongodb"));
    assert!(!frame_allowed(&b, "mongodb", "http://job-boards.greenhouse.io/embed/job_app?for=mongodb"));
    assert!(frame_allowed(&b, "", "https://jobs.lever.co/mongodb/abc/apply"));
}

// ---------- the state machine against a scripted page ----------

#[derive(Default)]
struct Script {
    steps: Vec<Obs>,
    cur: usize,
    fills: usize,
    clicks: usize,
    /// Observations until a click shows its effect.
    delay: u32,
    countdown: Option<u32>,
    marker: Option<String>,
    needs_on: Vec<usize>,
    click_does_nothing: bool,
    override_page: Option<Obs>,
    ai_set: usize,
    /// Steps that also ask a sensitive question the AI must leave alone.
    gender_on: Vec<usize>,
}

struct Fake(Arc<Mutex<Script>>);

impl Page for Fake {
    async fn observe(&self) -> Result<Obs> {
        let mut s = self.0.lock().unwrap();
        if let Some(o) = &s.override_page {
            return Ok(o.clone());
        }
        if let Some(n) = s.countdown {
            if n == 0 {
                s.countdown = None;
                s.marker = None;
                s.cur += 1;
            } else {
                s.countdown = Some(n - 1);
            }
        }
        let mut o = s.steps[s.cur].clone();
        o.marker = s.marker.clone();
        Ok(o)
    }
    async fn start_fill(&self) -> Result<String> {
        self.0.lock().unwrap().fills += 1;
        Ok("started".into())
    }
    async fn fill_state(&self) -> Result<Option<FillState>> {
        Ok(Some(FillState { state: "done".into(), ..Default::default() }))
    }
    async fn verify(&self) -> Result<Option<FillState>> {
        let s = self.0.lock().unwrap();
        let needs = s.needs_on.contains(&s.cur);
        let mut fields = vec![FillField { id: "ca0".into(), label: "Why us?".into(), status: if needs { "needs" } else { "filled" }.into(), required: true, kind: "text".into(), ..Default::default() }];
        if s.gender_on.contains(&s.cur) {
            fields.push(FillField { id: "ca1".into(), label: "Gender".into(), status: "needs".into(), required: true, kind: "select".into(), options: vec!["Female".into(), "Male".into(), "Decline to self-identify".into()], ..Default::default() });
        }
        Ok(Some(FillState { state: "done".into(), fields, url: String::new() }))
    }
    async fn stop_fill(&self) {}
    async fn click_continue(&self, attempt: &str) -> Result<bool> {
        let mut s = self.0.lock().unwrap();
        s.clicks += 1;
        s.marker = Some(attempt.into());
        if !s.click_does_nothing {
            s.countdown = Some(s.delay);
        }
        Ok(true)
    }
    async fn navigate(&self, _url: &str) -> Result<()> {
        Ok(())
    }
    async fn set_field(&self, _id: &str, _value: &str, _by: &str) -> Result<bool> {
        let mut s = self.0.lock().unwrap();
        s.ai_set += 1;
        // The AI's answer makes the step complete.
        let cur = s.cur;
        s.needs_on.retain(|x| *x != cur);
        Ok(true)
    }
}

fn wizard() -> Vec<Obs> {
    let base = "http://127.0.0.1:47811/globex/job/GLX-201/apply";
    ["My Information", "My Experience", "Application Questions", "Review"].iter().enumerate().map(|(i, h)| Obs {
        url: base.into(), ready: true, kind: if i == 3 { "review" } else { "form" }.into(), heading: h.to_string(),
        progress: Progress { label: h.to_string(), current: i as i64 + 1, total: 4 }, step_key: format!("s{}", i + 1), fields: if i == 3 { 0 } else { 3 },
        continue_text: if i == 3 { None } else { Some("Save and Continue".into()) }, submit_text: if i == 3 { Some("Submit application".into()) } else { None },
        employer: Some("Globex Labs".into()), posting_ref: Some("GLX-201".into()), ..Default::default()
    }).collect()
}

fn fast() -> Timing {
    Timing { tick: Duration::from_millis(5), settle: Duration::from_millis(500), outcome: Duration::from_millis(400), fill: Duration::from_secs(2), watch: Duration::from_millis(200) }
}

async fn engine(db: &Db, s: &Arc<Mutex<Script>>, stop: &Arc<StopToken>) -> Engine<Fake> {
    Engine { db: db.clone(), page: Fake(s.clone()), stop: stop.clone(), generation: stop.begin(), notify: Arc::new(|_: &Run| {}), timing: fast(), company_slug: String::new(), assist: None }
}

#[tokio::test]
async fn walks_a_same_url_wizard_to_review_with_one_click_per_step() {
    let db = db::open_memory().await.unwrap();
    let s = Arc::new(Mutex::new(Script { steps: wizard(), delay: 3, ..Default::default() }));
    let stop = Arc::new(StopToken::default());
    let run = create_run(&db, "fixture:globex:GLX-201", "Globex Labs", "http://127.0.0.1:47811/globex/job/GLX-201/apply").await.unwrap();
    let r = engine(&db, &s, &stop).await.drive(run).await.unwrap();
    assert_eq!(r.status, "review");
    assert_eq!(s.lock().unwrap().clicks, 3);
    assert_eq!(r.continues, 3);
    assert!(r.pending.is_none());
    let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM applications").fetch_one(&db).await.unwrap();
    assert_eq!(applied, 0, "reaching Review is not an application");
}

#[tokio::test]
async fn after_a_quit_it_inspects_the_portal_and_never_clicks_twice() {
    let db = db::open_memory().await.unwrap();
    let stop = Arc::new(StopToken::default());
    // Quit while the first Continue is in flight: the click is recorded, the page hasn't moved yet.
    let s = Arc::new(Mutex::new(Script { steps: wizard(), click_does_nothing: true, ..Default::default() }));
    let run = create_run(&db, "fixture:globex:GLX-201", "Globex Labs", "http://127.0.0.1:47811/globex/job/GLX-201/apply").await.unwrap();
    let r = engine(&db, &s, &stop).await.drive(run).await.unwrap();
    assert_eq!(r.status, "attention");
    assert!(r.pending.is_some(), "the intended transition is on disk");

    // Reopen, case 1: the employer saved the next page before the quit. No click; the run carries on from there.
    let saved = Arc::new(Mutex::new(Script { steps: wizard(), cur: 1, needs_on: vec![2], ..Default::default() }));
    let r1 = engine(&db, &saved, &stop).await.drive(get_run(&db, &r.id).await.unwrap()).await.unwrap();
    assert_eq!(saved.lock().unwrap().clicks, 1, "only the Continue on step 2");
    assert_eq!(r1.status, "needs_input");
    assert_eq!(r1.step_title, "Application Questions");

    // Reopen, case 2: the portal never got the click (still on step 1, a fresh page without our mark).
    let db2 = db::open_memory().await.unwrap();
    let s2 = Arc::new(Mutex::new(Script { steps: wizard(), click_does_nothing: true, ..Default::default() }));
    let run2 = create_run(&db2, "fixture:globex:GLX-201", "Globex Labs", "http://127.0.0.1:47811/globex/job/GLX-201/apply").await.unwrap();
    let paused = engine(&db2, &s2, &stop).await.drive(run2).await.unwrap();
    let fresh = Arc::new(Mutex::new(Script { steps: wizard(), ..Default::default() }));
    let r2 = engine(&db2, &fresh, &stop).await.drive(get_run(&db2, &paused.id).await.unwrap()).await.unwrap();
    assert_eq!(r2.status, "attention", "it asks instead of clicking again");
    assert_eq!(fresh.lock().unwrap().clicks, 0);
    assert_eq!(fresh.lock().unwrap().fills, 0);
}

#[tokio::test]
async fn a_loading_placeholder_does_not_count_as_the_next_step() {
    let db = db::open_memory().await.unwrap();
    let stop = Arc::new(StopToken::default());
    let s = Arc::new(Mutex::new(Script { steps: wizard(), click_does_nothing: true, ..Default::default() }));
    let run = create_run(&db, "fixture:globex:GLX-201", "Globex Labs", "http://127.0.0.1:47811/globex/job/GLX-201/apply").await.unwrap();
    let paused = engine(&db, &s, &stop).await.drive(run).await.unwrap();
    assert!(paused.pending.is_some());
    // Reopened: the portal first shows "Loading…", then step 1 again.
    let mut loading = wizard()[0].clone();
    loading.kind = "unknown".into();
    loading.step_key = "loading".into();
    loading.heading = String::new();
    loading.fields = 0;
    let mut steps = vec![loading];
    steps.extend(wizard());
    let s2 = Arc::new(Mutex::new(Script { steps, ..Default::default() }));
    let s2c = s2.clone();
    let flip = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        s2c.lock().unwrap().cur = 1;
    });
    let r = engine(&db, &s2, &stop).await.drive(get_run(&db, &paused.id).await.unwrap()).await.unwrap();
    flip.await.unwrap();
    assert_eq!(r.status, "attention", "{}", r.attention);
    assert_eq!(s2.lock().unwrap().clicks, 0, "no second click");
    assert!(r.pending.is_some());
}

struct ScriptedAssist(Arc<Mutex<Vec<String>>>);
impl Assist for ScriptedAssist {
    fn answer(&self, fields: Vec<AskField>) -> futures_util::future::BoxFuture<'_, Result<Vec<AiAnswer>>> {
        self.0.lock().unwrap().extend(fields.iter().map(|f| f.label.clone()));
        Box::pin(async move { Ok(fields.into_iter().map(|f| AiAnswer { id: f.id, value: "A grounded answer".into() }).collect()) })
    }
}

#[tokio::test]
async fn ai_answers_open_questions_once_per_page_and_never_sensitive_ones() {
    let db = db::open_memory().await.unwrap();
    let stop = Arc::new(StopToken::default());
    let s = Arc::new(Mutex::new(Script { steps: wizard(), needs_on: vec![1, 2], gender_on: vec![2], ..Default::default() }));
    let asked = Arc::new(Mutex::new(vec![]));
    let run = create_run(&db, "fixture:globex:GLX-201", "Globex Labs", "http://127.0.0.1:47811/globex/job/GLX-201/apply").await.unwrap();
    let mut e = engine(&db, &s, &stop).await;
    e.assist = Some(Arc::new(ScriptedAssist(asked.clone())));
    let r = e.drive(run).await.unwrap();
    // Step 2's open question was answered by AI and the run moved on; on step 3 it answered "Why us?" but left Gender.
    assert_eq!(r.status, "needs_input", "{}", r.attention);
    assert_eq!(r.step_title, "Application Questions");
    assert!(r.attention.contains("1 answer"), "only Gender is left for you: {}", r.attention);
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked, vec!["Why us?".to_string(), "Why us?".to_string()], "one request per page, open questions only; never Gender");
    assert_eq!(s.lock().unwrap().ai_set, 2);
    // You answer Gender; Resume reaches Review, which points at the AI's answers.
    s.lock().unwrap().gender_on.clear();
    let r = engine(&db, &s, &stop).await.drive(r).await.unwrap();
    assert_eq!(r.status, "review", "{}", r.attention);
    assert!(r.attention.contains("2 answers were written by AI"), "{}", r.attention);
}

#[test]
fn optional_blanks_go_to_the_ai_too_but_never_extensions_or_consent() {
    let f = |id: &str, label: &str, kind: &str, status: &str| FillField { id: id.into(), label: label.into(), kind: kind.into(), status: status.into(), ..Default::default() };
    let fields = vec![
        f("a", "Why us?", "text", "needs"),
        f("b", "How Did You Hear About Us?", "listbox", "skipped"),
        f("c", "Phone Extension", "text", "skipped"),
        f("d", "First Name", "text", "filled"),
        f("e", "I agree to the terms", "consent", "skipped"),
        f("g", "", "text", "skipped"),
    ];
    let ids: Vec<String> = ai_fields(&fields).into_iter().map(|x| x.id).collect();
    assert_eq!(ids, vec!["a", "b"]);
}

#[test]
fn sensitive_questions_are_never_offered_to_the_ai() {
    let f = |label: &str, kind: &str| FillField { label: label.into(), kind: kind.into(), status: "needs".into(), ..Default::default() };
    for l in ["Gender", "Race/Ethnicity", "Are you a protected veteran?", "Disability status", "Will you require visa sponsorship?", "Are you authorized to work in the US?", "Desired salary", "Date of birth", "I certify that the information is true", "Signature"] {
        assert!(!ai_may_answer(&f(l, "select")), "{l}");
    }
    for l in ["Why do you want to work at Acme?", "Years of experience with Rust", "How did you hear about us?", "Describe a project you're proud of", "Pronunciation of your name", "Message to the hiring manager"] {
        assert!(ai_may_answer(&f(l, "text")), "{l}");
    }
    assert!(!ai_may_answer(&f("I agree to the privacy policy", "consent")));
}

#[tokio::test]
async fn stop_wins_over_a_slow_page_that_loads_later() {
    let db = db::open_memory().await.unwrap();
    let stop = Arc::new(StopToken::default());
    let s = Arc::new(Mutex::new(Script { steps: wizard(), delay: 1_000_000, ..Default::default() }));
    let run = create_run(&db, "fixture:globex:GLX-201", "Globex Labs", "http://127.0.0.1:47811/globex/job/GLX-201/apply").await.unwrap();
    let mut e = engine(&db, &s, &stop).await;
    e.timing.outcome = Duration::from_secs(30);
    let task = tokio::spawn(async move { e.drive(run).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    stop.stop();
    let r = task.await.unwrap().unwrap();
    assert_eq!(r.status, "stopped");
    // The slow page now arrives. Nothing is running, so nothing fills it.
    {
        let mut g = s.lock().unwrap();
        g.countdown = Some(0);
    }
    let fills_before = s.lock().unwrap().fills;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(s.lock().unwrap().fills, fills_before);
    assert_eq!(s.lock().unwrap().clicks, 1);
}

#[tokio::test]
async fn another_employer_on_the_same_system_is_never_filled() {
    let db = db::open_memory().await.unwrap();
    let stop = Arc::new(StopToken::default());
    let mut other = wizard()[0].clone();
    other.url = "http://127.0.0.1:47811/acme/job/ACME-101/apply/step-1".into();
    other.employer = Some("Acme Robotics".into());
    other.posting_ref = Some("ACME-101".into());
    let s = Arc::new(Mutex::new(Script { steps: wizard(), override_page: Some(other), ..Default::default() }));
    let run = create_run(&db, "fixture:globex:GLX-201", "Globex Labs", "http://127.0.0.1:47811/globex/job/GLX-201/apply").await.unwrap();
    let r = engine(&db, &s, &stop).await.drive(run).await.unwrap();
    assert_eq!(r.status, "blocked");
    assert_eq!(s.lock().unwrap().fills, 0);
    assert_eq!(s.lock().unwrap().clicks, 0);
}

// ---------- end to end: the real page scripts, a real browser, the synthetic portal ----------
//
// Run with: CA_E2E=1 cargo test --lib apply::tests::e2e -- --ignored --nocapture
// Needs node and Python Playwright with Chromium.

struct Bridge {
    _child: std::process::Child,
    stdin: std::process::ChildStdin,
    out: std::io::BufReader<std::process::ChildStdout>,
}

#[derive(Clone)]
struct Pw(Arc<Mutex<Bridge>>);

impl Pw {
    fn start(profile: &str) -> Pw {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/fixture-portal/pw_bridge.py");
        let mut child = std::process::Command::new("python3").arg("-u").arg(root).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().expect("python3");
        let stdin = child.stdin.take().unwrap();
        let out = std::io::BufReader::new(child.stdout.take().unwrap());
        let pw = Pw(Arc::new(Mutex::new(Bridge { _child: child, stdin, out })));
        pw.call(serde_json::json!({"op": "launch", "profile": profile})).unwrap();
        pw
    }
    fn call(&self, req: serde_json::Value) -> std::result::Result<serde_json::Value, String> {
        use std::io::{BufRead, Write};
        let mut b = self.0.lock().unwrap();
        writeln!(b.stdin, "{req}").map_err(|e| e.to_string())?;
        let mut line = String::new();
        b.out.read_line(&mut line).map_err(|e| e.to_string())?;
        let v: serde_json::Value = serde_json::from_str(&line).map_err(|e| format!("{e}: {line}"))?;
        if v["ok"].as_bool() == Some(true) { Ok(v["value"].clone()) } else { Err(v["error"].as_str().unwrap_or("bridge error").to_string()) }
    }
    async fn acall(&self, req: serde_json::Value) -> std::result::Result<serde_json::Value, String> {
        let me = self.clone();
        tokio::task::spawn_blocking(move || me.call(req)).await.unwrap()
    }
}

struct PwPage {
    pw: Pw,
    fill: String,
    crash_on_click: AtomicBool,
}

fn parse_json<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> Option<T> {
    match v {
        serde_json::Value::String(s) => serde_json::from_str(&s).ok(),
        serde_json::Value::Null => None,
        v => serde_json::from_value(v).ok(),
    }
}

impl Page for PwPage {
    async fn observe(&self) -> Result<Obs> {
        let v = self.pw.acall(serde_json::json!({"op": "eval", "js": observe_script()})).await.map_err(msg)?;
        parse_json(v).ok_or_else(|| msg("loading"))
    }
    async fn start_fill(&self) -> Result<String> {
        let v = self.pw.acall(serde_json::json!({"op": "eval", "js": self.fill})).await.map_err(msg)?;
        Ok(v.as_str().unwrap_or("none").to_string())
    }
    async fn fill_state(&self) -> Result<Option<FillState>> {
        Ok(parse_json(self.pw.acall(serde_json::json!({"op": "eval", "js": crate::browser::POLL_JS})).await.map_err(msg)?))
    }
    async fn verify(&self) -> Result<Option<FillState>> {
        Ok(parse_json(self.pw.acall(serde_json::json!({"op": "eval", "js": crate::browser::VERIFY_JS})).await.map_err(msg)?))
    }
    async fn stop_fill(&self) {
        let _ = self.pw.acall(serde_json::json!({"op": "eval", "js": "(function(){if(window.__ca)window.__ca.stop=true;return true})()"})).await;
    }
    async fn click_continue(&self, attempt: &str) -> Result<bool> {
        if self.crash_on_click.load(Ordering::SeqCst) {
            return Err(msg("simulated quit between recording Continue and the click"));
        }
        let v = self.pw.acall(serde_json::json!({"op": "eval", "js": continue_script(attempt)})).await.map_err(msg)?;
        Ok(parse_json::<serde_json::Value>(v).and_then(|x| x["clicked"].as_bool()).unwrap_or(false))
    }
    async fn navigate(&self, url: &str) -> Result<()> {
        self.pw.acall(serde_json::json!({"op": "goto", "url": url})).await.map_err(msg)?;
        Ok(())
    }
    async fn set_field(&self, id: &str, value: &str, by: &str) -> Result<bool> {
        let js = format!("(function(){{if(!window.__caSet)return false;window.__caSet({},{},{});return true}})()", serde_json::to_string(id)?, serde_json::to_string(value)?, serde_json::to_string(by)?);
        let ok = self.pw.acall(serde_json::json!({"op": "eval", "js": js})).await.map_err(msg)?.as_bool().unwrap_or(false);
        tokio::time::sleep(Duration::from_millis(1400)).await;
        Ok(ok)
    }
}

const PORT: u16 = 47812;

fn base() -> String {
    format!("http://127.0.0.1:{PORT}")
}

fn fill_data() -> serde_json::Value {
    use base64::Engine as _;
    serde_json::json!({
        "first": "Alex", "last": "Tester", "full": "Alex Tester", "email": "alex.tester@example.test", "phone": "562 555 0100",
        "location": "Long Beach, CA", "linkedin": "https://www.linkedin.com/in/example-tester", "github": "", "website": "", "company": "",
        "title": "Software Engineer", "school": "California State University, Long Beach", "degree": "Master of Science", "field": "Computer Science", "grad": "Dec 2026",
        "answers": [
            {"key": "work_auth_us", "question": "Are you authorized to work in the US?", "value": "Yes"},
            {"key": "sponsorship", "question": "Will you require sponsorship?", "value": "Yes"}
        ],
        "file": {"name": "Alex_Tester_Resume.pdf", "mime": "application/pdf", "b64": base64::engine::general_purpose::STANDARD.encode(b"%PDF-1.4 synthetic test resume")}
    })
}

async fn get(path: &str) -> serde_json::Value {
    reqwest::get(format!("{}{path}", base())).await.unwrap().json().await.unwrap()
}

async fn wait_status(db: &Db, id: &str, want: &[&str], secs: u64) -> Run {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        let r = get_run(db, id).await.unwrap();
        if want.contains(&r.status.as_str()) {
            return r;
        }
        assert!(Instant::now() < deadline, "run stayed {} ({}), wanted {want:?}", r.status, r.attention);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn e2e_timing() -> Timing {
    Timing { tick: Duration::from_millis(150), settle: Duration::from_secs(10), outcome: Duration::from_secs(15), fill: Duration::from_secs(90), watch: Duration::from_secs(30) }
}

fn mk(db: &Db, pw: &Pw, stop: &Arc<StopToken>, crash: bool) -> Engine<PwPage> {
    Engine {
        db: db.clone(), page: PwPage { pw: pw.clone(), fill: crate::browser::fill_script_from(&fill_data()), crash_on_click: AtomicBool::new(crash) },
        stop: stop.clone(), generation: stop.begin(), notify: Arc::new(|r: &Run| println!("    · {} {}", r.status, r.attention)), timing: e2e_timing(), company_slug: String::new(), assist: None,
    }
}

async fn user(pw: &Pw, op: &str, selector: &str, value: Option<&str>) {
    let mut req = serde_json::json!({"op": op, "selector": selector});
    if let Some(v) = value {
        req["value"] = serde_json::Value::String(v.into());
    }
    pw.acall(req).await.unwrap_or_else(|e| panic!("user {op} {selector}: {e}"));
}

async fn page_eval(pw: &Pw, js: &str) -> serde_json::Value {
    pw.acall(serde_json::json!({"op": "eval", "js": js})).await.unwrap_or(serde_json::Value::Null)
}

async fn sign_in(pw: &Pw, keep: bool) {
    // Generated test credentials for the local synthetic portal only.
    user(pw, "user_fill", "#login_email", Some("tester@example.test")).await;
    user(pw, "user_fill", "#login_pw", Some("fixture-only-pass-7c1")).await;
    if !keep {
        pw.acall(serde_json::json!({"op": "eval", "js": "document.querySelector('input[name=keep]').checked=false"})).await.unwrap();
    }
    user(pw, "user_click", "button[type=submit]", None).await;
    pw.acall(serde_json::json!({"op": "wait_load"})).await.ok();
}

async fn continues_logged(db: &Db, id: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM apply_events WHERE run_id = ? AND kind = 'continue'").bind(id).fetch_one(db).await.unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn e2e() {
    if std::env::var("CA_E2E").is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("ca-e2e-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let server = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/fixture-portal/server.mjs");
    struct Kill(std::process::Child);
    impl Drop for Kill {
        fn drop(&mut self) {
            let _ = self.0.kill();
        }
    }
    let _portal = Kill(std::process::Command::new("node").arg(server).env("FIXTURE_PORT", PORT.to_string()).env("FIXTURE_STATE", dir.join("state.json")).spawn().unwrap());
    tokio::time::sleep(Duration::from_millis(700)).await;
    let pw = Pw::start(dir.join("profile").to_str().unwrap());
    let db = db::open_memory().await.unwrap();
    let stop = Arc::new(StopToken::default());
    let shots = std::env::var("CA_E2E_SHOTS").ok();
    let shot = |name: &str| {
        if let Some(d) = &shots {
            let _ = pw.call(serde_json::json!({"op": "screenshot", "path": format!("{d}/{name}.png")}));
        }
    };

    // 1. A direct single-page form: fills, asks for the one written answer, then stops at its Submit button.
    println!("1. single-page form (Initech)");
    let entry = format!("{}/initech/job/INI-301/apply", base());
    pw.acall(serde_json::json!({"op": "goto", "url": entry})).await.unwrap();
    let run = create_run(&db, "fixture:initech:INI-301", "Initech", &entry).await.unwrap();
    let r = mk(&db, &pw, &stop, false).drive(run).await.unwrap();
    assert_eq!(r.status, "needs_input", "{}", r.attention);
    user(&pw, "user_fill", "#f_why", Some("I like how Initech ships small, careful releases.")).await;
    let r = mk(&db, &pw, &stop, false).drive(r).await.unwrap();
    assert_eq!(r.status, "review", "{}", r.attention);
    shot("1-single-review");

    // 2. Login redirect, full-page steps, a field the portal rejects, the user's own edits, Review.
    println!("2. Acme: posting → sign-in → pages → rejection → Review");
    let posting = format!("{}/acme/job/ACME-101", base());
    pw.acall(serde_json::json!({"op": "goto", "url": posting})).await.unwrap();
    let run = create_run(&db, "fixture:acme:ACME-101", "Acme Robotics", &posting).await.unwrap();
    let id = run.id.clone();
    let e = mk(&db, &pw, &stop, false);
    let task = tokio::spawn(async move { e.drive(run).await });
    wait_status(&db, &id, &["waiting_form"], 15).await;
    user(&pw, "user_click", "text=Apply", None).await;
    wait_status(&db, &id, &["needs_login"], 15).await;
    let before_login: serde_json::Value = get("/__stats").await;
    assert!(before_login["drafts"].get("acme/ACME-101").is_none(), "nothing reached the portal before sign-in");
    shot("2-login");
    sign_in(&pw, true).await;
    let r = task.await.unwrap().unwrap();
    assert_eq!(r.status, "needs_input", "{}", r.attention);
    assert!(r.attention.contains("country code"), "the portal's own message is shown: {}", r.attention);
    shot("2-rejected");
    user(&pw, "user_fill", "#f_phone", Some("+1 562 555 0100")).await;
    user(&pw, "user_fill", "#f_first_name", Some("Alex K")).await;
    let r = mk(&db, &pw, &stop, false).drive(r).await.unwrap();
    assert_eq!(r.status, "needs_input", "{}", r.attention);
    assert_eq!(r.step_title, "Application Questions");
    user(&pw, "user_fill", "#f_why", Some("Acme's robotics platform work is exactly what I want to build.")).await;
    let r = mk(&db, &pw, &stop, false).drive(r).await.unwrap();
    assert_eq!(r.status, "review", "{}", r.attention);
    shot("2-review");
    let s = get("/__stats").await;
    let a = &s["stats"]["acme/ACME-101"];
    println!("   portal: {a}");
    assert_eq!(a["continuePosts"], serde_json::json!({"1": 2, "2": 1, "3": 1}));
    assert_eq!(a["duplicates"], 0);
    assert_eq!(a["submits"], 0);
    let d = &s["drafts"]["acme/ACME-101"]["values"];
    assert_eq!(d["first_name"], "Alex K", "the user's edit survived");
    assert_eq!(d["phone"], "+1 562 555 0100");
    assert_eq!(d["work_auth"], "Yes");
    assert_eq!(d["resume"]["file"], "Alex_Tester_Resume.pdf");
    assert_eq!(continues_logged(&db, &id).await, 4, "every Continue click is accounted for");

    // 3. Stop while a slow Continue is in flight; the next page arrives later and must not be filled.
    println!("3. Acme ACME-102: Stop during a delayed navigation");
    get("/__config?strictPhone=0&delayStep=2&delayMs=4000").await;
    let entry = format!("{}/acme/job/ACME-102/apply", base());
    pw.acall(serde_json::json!({"op": "goto", "url": entry})).await.unwrap();
    let run = create_run(&db, "fixture:acme:ACME-102", "Acme Robotics", &entry).await.unwrap();
    let id3 = run.id.clone();
    let e = mk(&db, &pw, &stop, false);
    let task = tokio::spawn(async move { e.drive(run).await });
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let r = get_run(&db, &id3).await.unwrap();
        if r.status == "continuing" && r.pending().map(|p| p.from_title == "My Experience").unwrap_or(false) {
            break;
        }
        assert!(Instant::now() < deadline, "never reached step 2's Continue: {} {}", r.status, r.attention);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    stop.stop();
    let r = task.await.unwrap().unwrap();
    assert_eq!(r.status, "stopped");
    tokio::time::sleep(Duration::from_millis(5500)).await;
    let o: Obs = parse_json(page_eval(&pw, &observe_script()).await).unwrap();
    assert_eq!(o.heading, "Application Questions", "the slow page did arrive");
    assert_eq!(page_eval(&pw, "typeof window.__ca").await, "undefined", "and nothing filled it");
    let s = get("/__stats").await;
    assert!(s["drafts"]["acme/ACME-102"]["values"].get("work_auth").is_none());
    shot("3-after-stop");
    get("/__config?delayStep=0&delayMs=0").await;
    let r = mk(&db, &pw, &stop, false).drive(get_run(&db, &id3).await.unwrap()).await.unwrap();
    assert_eq!(r.status, "needs_input", "{}", r.attention);
    let s = get("/__stats").await;
    assert_eq!(s["stats"]["acme/ACME-102"]["continuePosts"], serde_json::json!({"1": 1, "2": 1}), "resume saw step 3 and did not press Continue again");

    // 4. A second employer on the same job system: a paused Acme run must not fill Globex, or another Acme posting.
    println!("4. wrong application on the same job system");
    pw.acall(serde_json::json!({"op": "goto", "url": format!("{}/globex/job/GLX-201/apply", base())})).await.unwrap();
    sign_in(&pw, true).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    let globex_before = get("/__stats").await["drafts"]["globex/GLX-201"].clone();
    let r = mk(&db, &pw, &stop, false).drive(get_run(&db, &id3).await.unwrap()).await.unwrap();
    assert_eq!(r.status, "blocked", "{}", r.attention);
    assert_eq!(page_eval(&pw, "typeof window.__ca").await, "undefined");
    assert_eq!(get("/__stats").await["drafts"]["globex/GLX-201"], globex_before);
    shot("4-blocked-globex");
    pw.acall(serde_json::json!({"op": "goto", "url": format!("{}/acme/job/ACME-101/apply", base())})).await.unwrap();
    let acme101_before = get("/__stats").await["drafts"]["acme/ACME-101"].clone();
    let r = mk(&db, &pw, &stop, false).drive(r).await.unwrap();
    assert_eq!(r.status, "blocked", "another Acme posting: {}", r.attention);
    assert_eq!(page_eval(&pw, "typeof window.__ca").await, "undefined");
    assert_eq!(get("/__stats").await["drafts"]["acme/ACME-101"], acme101_before);
    pw.acall(serde_json::json!({"op": "goto", "url": entry})).await.unwrap();
    user(&pw, "user_fill", "#f_why", Some("Fleet services at scale.")).await;
    let r = mk(&db, &pw, &stop, false).drive(r).await.unwrap();
    assert_eq!(r.status, "review", "{}", r.attention);

    // 5. Same-URL wizard; quit right after Continue; the employer saved the next page; reopen; no second click.
    println!("5. Globex wizard: quit right after Continue, reopen, resume");
    get("/__config?delayStep=2&delayMs=2500").await;
    let entry5 = format!("{}/globex/job/GLX-201/apply", base());
    pw.acall(serde_json::json!({"op": "goto", "url": entry5})).await.unwrap();
    let run = create_run(&db, "fixture:globex:GLX-201", "Globex Labs", &entry5).await.unwrap();
    let id5 = run.id.clone();
    let e = mk(&db, &pw, &stop, false);
    let task = tokio::spawn(async move { e.drive(run).await });
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let r = get_run(&db, &id5).await.unwrap();
        if r.pending().map(|p| p.from_title == "My Experience").unwrap_or(false) {
            break;
        }
        assert!(Instant::now() < deadline, "never reached step 2's Continue: {} {}", r.status, r.attention);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await; // the click is out; the portal is saving
    task.abort(); // the app quits: no cleanup runs
    pw.acall(serde_json::json!({"op": "restart", "reopen": false})).await.unwrap();
    tokio::time::sleep(Duration::from_millis(3000)).await; // the portal finishes saving step 2
    let quit = get_run(&db, &id5).await.unwrap();
    assert!(quit.pending.is_some(), "the pending transition survived the quit");
    pw.acall(serde_json::json!({"op": "goto", "url": quit.last_url})).await.unwrap();
    let r = mk(&db, &pw, &stop, false).drive(quit).await.unwrap();
    assert_eq!(r.status, "needs_input", "{}", r.attention);
    assert_eq!(r.step_title, "Application Questions");
    let s = get("/__stats").await;
    assert_eq!(s["stats"]["globex/GLX-201"]["continuePosts"], serde_json::json!({"1": 1, "2": 1}));
    assert_eq!(s["stats"]["globex/GLX-201"]["duplicates"], 0);
    user(&pw, "user_fill", "#w_why", Some("Globex Labs builds the data tools I use.")).await;
    let r = mk(&db, &pw, &stop, false).drive(r).await.unwrap();
    assert_eq!(r.status, "review", "{}", r.attention);
    shot("5-wizard-review");
    get("/__config?delayStep=0&delayMs=0").await;

    // 6. Quit between recording Continue and the click reaching the portal: reopen asks, never re-clicks on its own.
    println!("6. Globex GLX-202: quit before the click reached the portal");
    let entry6 = format!("{}/globex/job/GLX-202/apply", base());
    pw.acall(serde_json::json!({"op": "goto", "url": entry6})).await.unwrap();
    let run = create_run(&db, "fixture:globex:GLX-202", "Globex Labs", &entry6).await.unwrap();
    let r = mk(&db, &pw, &stop, true).drive(run).await.unwrap();
    assert_eq!(r.status, "attention");
    assert!(r.pending.is_some());
    pw.acall(serde_json::json!({"op": "restart"})).await.unwrap();
    let r = mk(&db, &pw, &stop, false).drive(get_run(&db, &r.id).await.unwrap()).await.unwrap();
    assert_eq!(r.status, "attention", "still on step 1: it asks: {}", r.attention);
    assert!(get("/__stats").await["stats"].get("globex/GLX-202").is_none(), "the portal never got a Continue");
    // The user chooses "Continue from here".
    let mut r = r;
    r.pending = None;
    save(&db, &mut r).await.unwrap();
    let r = mk(&db, &pw, &stop, false).drive(r).await.unwrap();
    assert_eq!(r.status, "needs_input", "{}", r.attention);
    assert_eq!(get("/__stats").await["stats"]["globex/GLX-202"]["continuePosts"], serde_json::json!({"1": 1, "2": 1}));

    // 7. Sign-in persistence in the browser profile: a "keep me signed in" cookie survives a restart; a session
    //    cookie doesn't, and the run pauses for sign-in instead of filling the sign-in page.
    println!("7. sign-in persistence across a browser restart");
    pw.acall(serde_json::json!({"op": "restart"})).await.unwrap();
    let still: Obs = parse_json(page_eval(&pw, &observe_script()).await).unwrap();
    assert_ne!(still.kind, "login", "persistent cookie kept the Globex sign-in");
    pw.acall(serde_json::json!({"op": "goto", "url": format!("{}/acme/logout", base())})).await.unwrap();
    pw.acall(serde_json::json!({"op": "goto", "url": format!("{}/acme/job/ACME-101/apply", base())})).await.unwrap();
    sign_in(&pw, false).await;
    pw.acall(serde_json::json!({"op": "restart"})).await.unwrap();
    pw.acall(serde_json::json!({"op": "goto", "url": format!("{}/acme/job/ACME-101/apply", base())})).await.unwrap();
    let mut e = mk(&db, &pw, &stop, false);
    e.timing.watch = Duration::from_secs(2);
    let r = e.drive(get_run(&db, &id).await.unwrap()).await.unwrap();
    assert_eq!(r.status, "needs_login", "session cookie gone: pause for sign-in");
    sign_in(&pw, true).await;
    let r = mk(&db, &pw, &stop, false).drive(r).await.unwrap();
    assert_eq!(r.status, "review", "back at Review with nothing lost: {}", r.attention);

    // Acceptance across every application.
    let s = get("/__stats").await;
    let mut dup = 0;
    let mut sub = 0;
    for (_, v) in s["stats"].as_object().unwrap() {
        dup += v["duplicates"].as_i64().unwrap();
        sub += v["submits"].as_i64().unwrap();
    }
    let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM applications").fetch_one(&db).await.unwrap();
    let events: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_events").fetch_one(&db).await.unwrap();
    println!("ACCEPTANCE duplicates={dup} submits={sub} applications={applied} app_events={events}");
    println!("FINAL {}", serde_json::to_string_pretty(&s["stats"]).unwrap());
    assert_eq!((dup, sub, applied, events), (0, 0, 0, 0));
    let _ = pw.call(serde_json::json!({"op": "close"}));
}


#[test]
fn follows_apply_to_the_employers_job_system() {
    let b = binding_for("Red Hawk Technologies", "https://www.redhawk-tech.com/careers/ai-engineer");
    let obs = |url: &str, employer: Option<&str>| Obs { url: url.into(), kind: "form".into(), employer: employer.map(Into::into), ..Default::default() };
    // The job system's page names the employer in its address.
    assert!(same_application(&b, "", &obs("https://redhawktechnologies.applytojob.com/apply/uZB7hQfY5F/AI-Engineer", None)));
    // Another of the employer's own sites.
    assert!(same_application(&b, "", &obs("https://jobs.redhawk-tech.com/apply/1", None)));
    // A job system page that says on the page whose it is.
    assert!(same_application(&b, "", &obs("https://wd5.myworkdaysite.com/recruiting/x/External/job/1", Some("Red Hawk Technologies"))));
    // Someone else's application on the same job system, or an unrelated site: not followed.
    assert!(!same_application(&b, "", &obs("https://acme.applytojob.com/apply/1/Engineer", None)));
    assert!(!same_application(&b, "", &obs("https://example.com/form", None)));
    assert!(!same_application(&b, "", &obs("https://acme.wd1.myworkdayjobs.com/External/job/1", Some("Workday"))));
}

#[test]
fn a_job_systems_own_name_is_not_an_employer() {
    let b = binding_for("Intel", "https://intel.wd1.myworkdayjobs.com/External/job/Santa-Clara/SWE_JR1");
    let o = Obs { url: "https://intel.wd1.myworkdayjobs.com/External/job/Santa-Clara/SWE_JR1/apply".into(), kind: "form".into(), employer: Some("Workday".into()), ..Default::default() };
    assert_eq!(check(&b, &o), Verdict::Ok);
    assert_eq!(site_of("https://careers.acme.co.uk/x"), "acme.co.uk");
    assert_eq!(site_of("https://jobs.acme.com"), "acme.com");
}
