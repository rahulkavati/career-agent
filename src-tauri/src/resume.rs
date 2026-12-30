//! Resume text extraction, AI parsing into a profile, a local ATS check, and DOCX export.
use crate::ai::Ai;
use crate::error::{Result, msg};
use crate::model::{AtsIssue, AtsReport, Profile};
use regex::Regex;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::LazyLock;

pub struct Extracted {
    pub text: String,
    pub pages: Option<usize>,
}

/// Reads PDF, DOCX, TXT or MD. Runs on a blocking thread; a malformed PDF must not crash the app.
pub async fn extract_text(path: &Path) -> Result<Extracted> {
    let path = path.to_path_buf();
    let task = tokio::task::spawn_blocking(move || extract_text_sync(&path));
    match tokio::time::timeout(std::time::Duration::from_secs(25), task).await {
        Ok(joined) => joined.map_err(|_| msg("Reading the file failed."))?,
        Err(_) => Err(msg("This PDF is taking too long to read. Upload a DOCX or a text version instead.")),
    }
}

fn extract_text_sync(path: &Path) -> Result<Extracted> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let bytes = std::fs::read(path)?;
    match ext.as_str() {
        "pdf" => {
            let pages = count_pdf_pages(&bytes);
            let text = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(&bytes))
                .map_err(|_| msg("This PDF could not be read. Try a DOCX or paste the text."))?
                .map_err(|e| {
                    let s = e.to_string();
                    if s.to_lowercase().contains("encrypt") {
                        msg("This PDF is password-protected. Remove the password or upload a DOCX.")
                    } else {
                        msg("This PDF could not be read. Try a DOCX or paste the text.")
                    }
                })?;
            let text = normalize(&text);
            if text.split_whitespace().count() < 40 {
                return Err(msg("This PDF has almost no text. It may be a scanned image. Upload a DOCX or paste the text."));
            }
            Ok(Extracted { text, pages })
        }
        "docx" => Ok(Extracted { text: normalize(&docx_text(&bytes)?), pages: None }),
        "txt" | "md" => Ok(Extracted { text: normalize(&String::from_utf8_lossy(&bytes)), pages: None }),
        _ => Err(msg("Use a PDF or DOCX file.")),
    }
}

fn count_pdf_pages(bytes: &[u8]) -> Option<usize> {
    static RE: LazyLock<regex::bytes::Regex> = LazyLock::new(|| regex::bytes::Regex::new(r"/Type\s*/Page[^s]").unwrap());
    let n = RE.find_iter(bytes).count();
    (n > 0).then_some(n)
}

pub fn docx_text(bytes: &[u8]) -> Result<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| msg("This DOCX file could not be opened."))?;
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(|_| msg("This DOCX file has no document body."))?
        .read_to_string(&mut xml)?;
    static PARA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"</w:p>|<w:br/>|<w:tab/>").unwrap());
    static TEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<w:t(?:\s[^>]*)?>([^<]*)</w:t>|(\n)").unwrap());
    let marked = PARA.replace_all(&xml, "\n");
    let mut out = String::new();
    for c in TEXT.captures_iter(&marked) {
        if let Some(t) = c.get(1) {
            out.push_str(&unescape(t.as_str()));
        } else {
            out.push('\n');
        }
    }
    Ok(out)
}

pub fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'").replace("&nbsp;", " ").replace("&amp;", "&")
}

fn normalize(s: &str) -> String {
    let lines: Vec<String> = s.lines().map(|l| l.trim_end().to_string()).collect();
    let mut out = lines.join("\n");
    while out.contains("\n\n\n") {
        out = out.replace("\n\n\n", "\n\n");
    }
    out.trim().to_string()
}

const PARSE_SYSTEM: &str = "You turn resume text into structured data. Use only facts written in the resume. Never invent employers, dates, skills or numbers. Keep bullet wording as written.";

#[derive(serde::Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ParsedBasics {
    name: String,
    email: String,
    phone: String,
    location: String,
    links: Vec<String>,
    headline: String,
    summary: String,
    years_experience: f32,
    skills: Vec<String>,
    skill_groups: Vec<crate::model::SkillGroup>,
    education: Vec<crate::model::Education>,
    publications: Vec<crate::model::Publication>,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct ParsedExperience {
    experience: Vec<crate::model::Experience>,
    projects: Vec<crate::model::Project>,
}

/// Two smaller AI calls run side by side: contact/skills/education, and work history.
/// This roughly halves the wait compared with one large answer.
pub async fn parse_profile(ai: &Ai<'_>, text: &str, on_progress: &(dyn Fn(usize) + Send + Sync)) -> Result<Profile> {
    let clipped: String = text.chars().take(16_000).collect();
    let a_chars = std::sync::atomic::AtomicUsize::new(0);
    let b_chars = std::sync::atomic::AtomicUsize::new(0);
    use std::sync::atomic::Ordering::Relaxed;
    let report = || on_progress(a_chars.load(Relaxed) + b_chars.load(Relaxed));
    let on_a = |n: usize| { a_chars.store(n, Relaxed); report() };
    let on_b = |n: usize| { b_chars.store(n, Relaxed); report() };
    let basics_prompt = format!(
        "Return JSON with keys: name, email, phone, location, links (array of URLs), headline (most recent job title), summary (the resume's own summary, or empty), yearsExperience (number), skills (array of short skill names, max 40), skillGroups (array of {{name, items}} when the resume groups its skills under headings such as Languages or Frameworks, else empty), education (array of {{school, degree, field, start, end, gpa, coursework}}, most recent first; start and end as Mon YYYY or YYYY; coursework as the resume lists it), publications (array of {{title, venue, note, link}}: venue with year, note such as First author). Empty strings for unknown values.\n\nResume:\n{clipped}"
    );
    let exp_prompt = format!(
        "Return JSON: {{\"experience\": [{{title, company, location, start, end, bullets}}]}} for every job in the resume, newest first, plus \"projects\": [{{name, subtitle, link, tech, bullets}}] for every project the resume lists (subtitle is the short description after the name, tech the technology line). Dates as 'Mon YYYY' or 'YYYY'; 'Present' for a current role. Copy bullet text as written.\n\nResume:\n{clipped}"
    );
    let (basics, exp) = tokio::join!(
        ai.chat_json_progress::<ParsedBasics>("resume_parse_basics", PARSE_SYSTEM, &basics_prompt, 4000, &on_a),
        ai.chat_json_progress::<ParsedExperience>("resume_parse_experience", PARSE_SYSTEM, &exp_prompt, 8000, &on_b),
    );
    let basics = basics?;
    let exp = exp?;
    let mut skills: Vec<String> = vec![];
    for s in basics.skills {
        if !skills.iter().any(|x| x.eq_ignore_ascii_case(&s)) {
            skills.push(s);
        }
    }
    Ok(Profile {
        name: basics.name,
        email: basics.email,
        phone: basics.phone,
        location: basics.location,
        links: basics.links,
        headline: basics.headline,
        summary: basics.summary,
        years_experience: basics.years_experience,
        skills,
        skill_groups: basics.skill_groups,
        experience: exp.experience,
        education: basics.education,
        projects: exp.projects,
        publications: basics.publications,
        ..Default::default()
    })
}

/// A rules-only profile used when the AI is unavailable, so setup is never blocked.
/// The user fills in the rest on the profile screen.
pub fn basic_profile(text: &str) -> Profile {
    static EMAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w.+-]+@[\w-]+\.[\w.-]+").unwrap());
    static PHONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\+?\d[\d\s().-]{8,}\d").unwrap());
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:https?://)?(?:www\.)?(?:linkedin\.com/in/[\w-]+|github\.com/[\w-]+)").unwrap());
    const KNOWN: &[&str] = &[
        "JavaScript", "TypeScript", "Python", "Java", "Kotlin", "Swift", "Go", "Rust", "C++", "C#", "Ruby", "PHP", "Scala", "SQL",
        "React", "Next.js", "Vue", "Angular", "Svelte", "Node.js", "Express", "Django", "Flask", "FastAPI", "Spring", "Rails",
        "GraphQL", "REST", "HTML", "CSS", "Tailwind", "Redux", "React Native", "Flutter", "iOS", "Android",
        "AWS", "GCP", "Azure", "Docker", "Kubernetes", "Terraform", "Linux", "Git", "CI/CD", "PostgreSQL", "MySQL", "MongoDB", "Redis",
        "Kafka", "Spark", "Airflow", "Pandas", "NumPy", "PyTorch", "TensorFlow", "Machine Learning", "LLM", "Figma", "Jest", "Playwright",
        "Accessibility", "Design systems", "Agile", "Scrum", "Product management", "Excel", "Tableau", "Power BI", "Salesforce",
    ];
    let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let name = if first.split_whitespace().count() <= 5 && !first.contains('@') { first.to_string() } else { String::new() };
    let skills = KNOWN
        .iter()
        .filter(|k| Regex::new(&format!(r"(?i)(^|[^\w+#.]){}($|[^\w+#])", regex::escape(k))).map(|r| r.is_match(text)).unwrap_or(false))
        .map(|k| k.to_string())
        .collect();
    Profile {
        name,
        email: EMAIL.find(text).map(|m| m.as_str().to_string()).unwrap_or_default(),
        phone: PHONE.find(text).map(|m| m.as_str().trim().to_string()).unwrap_or_default(),
        links: LINK.find_iter(text).map(|m| m.as_str().to_string()).collect(),
        skills,
        ..Default::default()
    }
}

/// Rules-only ATS check. Runs offline; the AI is not needed.
pub fn ats_check(text: &str, profile: Option<&Profile>) -> AtsReport {
    let mut issues = vec![];
    let mut score: i32 = 100;
    let lower = text.to_lowercase();
    let words = text.split_whitespace().count();
    let mut add = |sev: &str, pts: i32, title: &str, detail: &str| {
        score -= pts;
        issues.push(AtsIssue { severity: sev.into(), title: title.into(), detail: detail.into() });
    };

    static EMAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\w.+-]+@[\w-]+\.[\w.-]+").unwrap());
    static PHONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\+?\d[\d\s().-]{8,}\d)").unwrap());
    if !EMAIL.is_match(text) {
        add("fix", 15, "No email address found", "Put your email near the top as plain text.");
    }
    if !PHONE.is_match(text) {
        add("improve", 5, "No phone number found", "Add a phone number recruiters can call.");
    }

    // Wide gaps inside many lines usually mean a multi-column layout that parsers read out of order.
    static GAP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\S {4,}\S").unwrap());
    let lines: Vec<&str> = text.lines().filter(|l| l.trim().len() > 20).collect();
    let gapped = lines.iter().filter(|l| GAP.is_match(l)).count();
    if !lines.is_empty() && gapped * 100 / lines.len() > 18 {
        add("fix", 15, "Looks like a multi-column layout", "Many parsers read columns out of order. Use a single-column template.");
    }

    for (section, aliases) in [
        ("Experience", &["experience", "employment", "work history"][..]),
        ("Education", &["education"][..]),
        ("Skills", &["skills", "technologies", "tech stack"][..]),
    ] {
        if !aliases.iter().any(|a| lower.contains(a)) {
            add("fix", 8, &format!("No {section} section heading"), &format!("Add a plain heading named \"{section}\" so parsers find it."));
        }
    }

    static MONTH_YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\.? \d{4}\b").unwrap());
    static NUMERIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d{1,2}/\d{4}\b").unwrap());
    static NUMERIC_DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d{4}-\d{2}\b").unwrap());
    let formats = [MONTH_YEAR.is_match(text), NUMERIC.is_match(text), NUMERIC_DASH.is_match(text)].iter().filter(|b| **b).count();
    if formats > 1 {
        add("improve", 6, "Mixed date formats", "Use one format everywhere, such as Mar 2023 – Present.");
    }

    if words < 250 {
        add("improve", 8, "Resume looks short", "Add 3–5 results-focused bullets for recent roles.");
    } else if words > 1100 {
        add("improve", 6, "Resume looks long", "Aim for 1–2 pages. Cut older or less relevant bullets.");
    }

    if let Some(p) = profile {
        let bullets: Vec<&String> = p.experience.iter().flat_map(|e| e.bullets.iter()).collect();
        if !bullets.is_empty() {
            let with_numbers = bullets.iter().filter(|b| b.chars().any(|c| c.is_ascii_digit())).count();
            if with_numbers * 100 / bullets.len() < 30 {
                add("improve", 6, "Few measurable results", "Add numbers to bullets: users, %, time saved, revenue.");
            }
        }
        if p.summary.trim().is_empty() {
            add("optional", 3, "No summary at the top", "A two-line summary helps recruiters and keyword matching.");
        }
        if p.skills.len() < 6 {
            add("improve", 5, "Few skills listed", "List the tools and skills you use, as plain text.");
        }
    }

    issues.sort_by_key(|i| match i.severity.as_str() { "fix" => 0, "improve" => 1, _ => 2 });
    AtsReport { score: score.clamp(0, 100) as u8, issues, word_count: words }
}

/// Plain-text rendering of a profile. Used for re-checking tailored versions.
pub fn profile_text(p: &Profile) -> String {
    let mut s = format!("{}\n{} | {} | {}\n{}\n\nSummary\n{}\n\nExperience\n", p.name, p.email, p.phone, p.location, p.links.join(" | "), p.summary);
    for e in &p.experience {
        s += &format!("{} — {}, {} – {}\n", e.title, e.company, e.start, e.end);
        for b in &e.bullets {
            s += &format!("• {b}\n");
        }
        s.push('\n');
    }
    s += "Education\n";
    for e in &p.education {
        s += &format!("{} {} {}, {}{}\n", e.degree, e.field, e.school, e.end, if e.coursework.is_empty() { String::new() } else { format!("\nCoursework: {}", e.coursework) });
    }
    if !p.projects.is_empty() {
        s += "\nProjects\n";
        for pr in &p.projects {
            s += &format!("{} — {} ({})\n", pr.name, pr.subtitle, pr.tech);
            for b in &pr.bullets {
                s += &format!("• {b}\n");
            }
        }
    }
    s += &format!("\nSkills\n{}\n", p.skills.join(", "));
    for g in &p.skill_groups {
        s += &format!("{}: {}\n", g.name, g.items.join(", "));
    }
    if !p.publications.is_empty() {
        s += "\nPublications\n";
        for pb in &p.publications {
            s += &format!("{} — {} {}\n", pb.title, pb.venue, pb.note);
        }
    }
    s
}

fn x(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Writes a single-column, ATS-safe DOCX. Templates differ only in type, size and alignment.
/// Word files can't carry the HTML templates, so each template maps to the closest of three Word styles.
pub fn docx_style(template: &str) -> &'static str {
    let t = template.to_ascii_lowercase();
    if t == "classic" || ["jake", "sb2nov", "harvard", "engineering", "ink", "scholar", "counsel", "elegant", "academic"].iter().any(|k| t.contains(k)) {
        "classic"
    } else if t == "compact" || ["deedy", "compact", "ledger", "quiet", "minimal"].iter().any(|k| t.contains(k)) {
        "compact"
    } else {
        "modern"
    }
}

pub fn export_docx(p: &Profile, template: &str, out: &Path) -> Result<()> {
    // "original" (your own file's layout) and the compact styles use the dense one-page layout most engineering
    // resumes follow: centred name and contact line, ruled section headings, dates on the right.
    if template == "original" || template.is_empty() || docx_style(template) == "compact" {
        return export_docx_standard(p, out);
    }
    let (font, name_pt, body_pt, center) = match docx_style(template) {
        "classic" => ("Georgia", 22, 11, true),
        "compact" => ("Arial", 18, 10, false),
        _ => ("Calibri", 24, 11, false),
    };
    let jc = if center { r#"<w:jc w:val="center"/>"# } else { "" };
    let run = |text: &str, pt: u32, bold: bool| {
        format!(
            r#"<w:r><w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}"/>{}<w:sz w:val="{}"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r>"#,
            if bold { "<w:b/>" } else { "" },
            pt * 2,
            x(text)
        )
    };
    let para = |inner: String, extra: &str, after: u32| format!(r#"<w:p><w:pPr>{extra}<w:spacing w:after="{after}"/></w:pPr>{inner}</w:p>"#);
    let heading = |t: &str| para(run(&t.to_uppercase(), body_pt + 1, true), r#"<w:pBdr><w:bottom w:val="single" w:sz="4" w:space="1" w:color="999999"/></w:pBdr><w:spacing w:before="200"/>"#, 80);
    let bullet = |t: &str| para(run(&format!("• {t}"), body_pt, false), r#"<w:ind w:left="284" w:hanging="200"/>"#, 40);

    let mut body = String::new();
    body += &para(run(&p.name, name_pt, true), jc, 40);
    let contact: Vec<&str> = [p.email.as_str(), p.phone.as_str(), p.location.as_str()].into_iter().chain(p.links.iter().map(|s| s.as_str())).filter(|s| !s.is_empty()).collect();
    body += &para(run(&contact.join("  |  "), body_pt, false), jc, 160);
    if !p.summary.is_empty() {
        body += &heading("Summary");
        body += &para(run(&p.summary, body_pt, false), "", 80);
    }
    body += &heading("Experience");
    for e in &p.experience {
        body += &para(format!("{}{}", run(&format!("{} — {}", e.title, e.company), body_pt, true), run(&format!("   {} – {}", e.start, e.end), body_pt, false)), "", 40);
        for b in &e.bullets {
            body += &bullet(b);
        }
    }
    if !p.projects.is_empty() {
        body += &heading("Projects");
        for pr in &p.projects {
            let head = [pr.name.as_str(), pr.subtitle.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" – ");
            let tail = [pr.tech.as_str(), pr.link.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("  |  ");
            let tail = if tail.is_empty() { String::new() } else { format!("   {tail}") };
            body += &para(format!("{}{}", run(&head, body_pt, true), run(&tail, body_pt, false)), "", 40);
            for b in &pr.bullets {
                body += &bullet(b);
            }
        }
    }
    if !p.education.is_empty() {
        body += &heading("Education");
        for e in &p.education {
            let line = [e.degree.as_str(), e.field.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ");
            body += &para(run(&format!("{} — {} {}", e.school, line, e.end), body_pt, false), "", 40);
        }
    }
    if !p.skills.is_empty() {
        body += &heading("Skills");
        if p.skill_groups.is_empty() {
            body += &para(run(&p.skills.join(", "), body_pt, false), "", 40);
        } else {
            for g in &p.skill_groups {
                body += &para(format!("{}{}", run(&format!("{}: ", g.name), body_pt, true), run(&g.items.join(", "), body_pt, false)), "", 40);
            }
        }
    }
    if !p.publications.is_empty() {
        body += &heading("Publications");
        for pb in &p.publications {
            let line = [pb.title.as_str(), pb.venue.as_str(), pb.note.as_str(), pb.link.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
            body += &bullet(&line);
        }
    }
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="900" w:right="1000" w:bottom="900" w:left="1000"/></w:sectPr></w:body></w:document>"#
    );
    let file = std::fs::File::create(out)?;
    let mut zip = zip::ZipWriter::new(file);
    let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default();
    let parts: [(&str, String); 3] = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.into()),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.into()),
        ("word/document.xml", document),
    ];
    for (name, content) in parts {
        zip.start_file(name, opts).map_err(|e| msg(e.to_string()))?;
        zip.write_all(content.as_bytes())?;
    }
    zip.finish().map_err(|e| msg(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Experience;

    fn sample() -> Profile {
        Profile {
            name: "Maya Chen".into(),
            email: "maya@example.com".into(),
            summary: "Frontend engineer.".into(),
            skills: vec!["React".into(), "TypeScript".into()],
            experience: vec![Experience { title: "Engineer".into(), company: "Acme & Co".into(), start: "2020".into(), end: "Present".into(), bullets: vec!["Cut load time by 40%".into()], ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn ats_flags_missing_sections_and_contact() {
        let r = ats_check("Just some words about me", None);
        assert!(r.score < 70);
        assert!(r.issues.iter().any(|i| i.title.contains("email")));
        assert!(r.issues.iter().any(|i| i.title.contains("Experience")));
    }

    #[test]
    fn ats_good_resume_scores_well() {
        let mut t = profile_text(&sample());
        t += &"Built and shipped features for millions of users across the web app. ".repeat(30);
        t += "\n+1 (555) 123-4567";
        let r = ats_check(&t, Some(&sample()));
        assert!(r.score >= 80, "score {} issues {:?}", r.score, r.issues);
    }

    #[test]
    fn basic_profile_without_ai() {
        let p = basic_profile("Maya Chen\nmaya@example.com | +1 (555) 123-4567 | linkedin.com/in/maya\nSkills: React, TypeScript, C#, Node.js");
        assert_eq!(p.name, "Maya Chen");
        assert_eq!(p.email, "maya@example.com");
        assert!(p.skills.contains(&"React".to_string()) && p.skills.contains(&"C#".to_string()) && p.skills.contains(&"Node.js".to_string()));
        assert!(!p.skills.contains(&"Java".to_string()));
        assert_eq!(p.links.len(), 1);
    }

    #[test]
    fn docx_roundtrip_keeps_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r.docx");
        export_docx(&sample(), "modern", &path).unwrap();
        let text = docx_text(&std::fs::read(&path).unwrap()).unwrap();
        assert!(text.contains("Maya Chen"));
        assert!(text.contains("Acme & Co"));
        assert!(text.contains("Cut load time by 40%"));
    }

    #[test]
    fn styled_docx_keeps_projects_and_publications() {
        let mut p = sample();
        p.projects = vec![crate::model::Project { name: "Sprig".into(), bullets: vec!["Runs on-device".into()], ..Default::default() }];
        p.publications = vec![crate::model::Publication { title: "Secure FL".into(), venue: "IEEE".into(), ..Default::default() }];
        for t in ["jake", "modern"] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("r.docx");
            export_docx(&p, t, &path).unwrap();
            let text = docx_text(&std::fs::read(&path).unwrap()).unwrap();
            assert!(text.contains("Sprig") && text.contains("Runs on-device") && text.contains("Secure FL"), "{t}: {text}");
        }
    }
}


/// The one-page layout: name and contact centred; Summary, Education, Experience, Projects, Technical Skills,
/// Publications; bold entry lines with dates on the right; small sans type and narrow margins. Every part of the
/// profile is kept (coursework, GPA, projects, grouped skills, publications), so nothing on your resume is lost.
pub fn export_docx_standard(p: &Profile, out: &Path) -> Result<()> {
    let font = "Calibri";
    let body: u32 = 20; // half-points: 10 pt
    let run = |text: &str, sz: u32, bold: bool, italic: bool| {
        format!(
            r#"<w:r><w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}" w:cs="{font}"/>{}{}<w:sz w:val="{sz}"/><w:szCs w:val="{sz}"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r>"#,
            if bold { "<w:b/>" } else { "" },
            if italic { "<w:i/>" } else { "" },
            x(text)
        )
    };
    let tab = || r#"<w:r><w:tab/></w:r>"#.to_string();
    // The right margin is at 12240 - 2 * 720 twips; a right tab there puts dates and links flush right.
    // One <w:spacing> per paragraph, after borders and tabs and before indentation and alignment, as Word expects.
    let parab = |inner: String, before_spacing: &str, after_spacing: &str, before: u32, after: u32| format!(r#"<w:p><w:pPr>{before_spacing}<w:spacing w:before="{before}" w:after="{after}" w:line="240" w:lineRule="auto"/>{after_spacing}</w:pPr>{inner}</w:p>"#);
    let para = |inner: String, after_spacing: &str, after: u32| parab(inner, "", after_spacing, 0, after);
    let heading = |t: &str| parab(run(&t.to_uppercase(), body + 1, true, false), r#"<w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="000000"/></w:pBdr>"#, "", 120, 60);
    let bullet = |t: &str| para(run(&format!("•\u{a0}{t}"), body, false, false), r#"<w:ind w:left="300" w:hanging="160"/>"#, 10);
    let line_with_right = |left: String, right: &str| parab(format!("{left}{}{}", tab(), run(right, body, false, false)), r#"<w:tabs><w:tab w:val="right" w:pos="10800"/></w:tabs>"#, "", 50, 10);

    let mut b = String::new();
    b += &para(run(&p.name, 32, true, false), r#"<w:jc w:val="center"/>"#, 20);
    let contact: Vec<&str> = [p.location.as_str(), p.phone.as_str(), p.email.as_str()].into_iter().chain(p.links.iter().map(|s| s.as_str()).filter(|l| !l.starts_with("doi.org")).take(2)).filter(|s| !s.is_empty()).collect();
    b += &para(run(&contact.join("  |  "), body - 2, false, false), r#"<w:jc w:val="center"/>"#, 60);
    if !p.summary.is_empty() {
        b += &heading("Summary");
        b += &para(run(&p.summary, body, false, false), "", 20);
    }
    if !p.education.is_empty() {
        b += &heading("Education");
        for e in &p.education {
            let mut what = [e.degree.as_str(), e.field.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
            if !e.gpa.is_empty() {
                what = format!("{what} (GPA {})", e.gpa.trim_start_matches("GPA").trim());
            }
            b += &line_with_right(run(&format!("{what}, {}", e.school), body, true, false), &e.end);
            if !e.coursework.is_empty() {
                b += &para(format!("{}{}", run("Relevant coursework: ", body, true, false), run(&e.coursework, body, false, false)), "", 20);
            }
        }
    }
    if !p.experience.is_empty() {
        b += &heading("Experience");
        for e in &p.experience {
            let who = [e.company.as_str(), e.location.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ");
            b += &line_with_right(run(&format!("{}, {who}", e.title), body, true, false), &format!("{} – {}", e.start, e.end));
            for t in &e.bullets {
                b += &bullet(t);
            }
        }
    }
    if !p.projects.is_empty() {
        b += &heading("Projects");
        for pr in &p.projects {
            let name = if pr.subtitle.is_empty() { pr.name.clone() } else { format!("{} – {}", pr.name, pr.subtitle) };
            b += &line_with_right(run(&name, body, true, false), &pr.link);
            if !pr.tech.is_empty() {
                b += &para(run(&pr.tech, body, false, true), "", 10);
            }
            for t in &pr.bullets {
                b += &bullet(t);
            }
        }
    }
    if !p.skill_groups.is_empty() || !p.skills.is_empty() {
        b += &heading("Technical Skills");
        if p.skill_groups.is_empty() {
            b += &para(run(&p.skills.join(", "), body, false, false), "", 10);
        }
        for g in &p.skill_groups {
            b += &para(format!("{}{}", run(&format!("{}: ", g.name), body, true, false), run(&g.items.join(", "), body, false, false)), "", 10);
        }
    }
    if !p.publications.is_empty() {
        b += &heading("Publications & Achievements");
        for pb in &p.publications {
            let tail = [pb.venue.as_str(), pb.note.as_str(), pb.link.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
            b += &para(format!("{}{}", run(&pb.title, body, true, false), run(&format!(" — {tail}"), body, false, false)), "", 20);
        }
    }
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{b}<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="620" w:right="720" w:bottom="620" w:left="720" w:header="0" w:footer="0" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let file = std::fs::File::create(out)?;
    let mut zip = zip::ZipWriter::new(file);
    let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default();
    let parts: [(&str, String); 3] = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.into()),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.into()),
        ("word/document.xml", document),
    ];
    for (name, content) in parts {
        zip.start_file(name, opts).map_err(|e| msg(e.to_string()))?;
        zip.write_all(content.as_bytes())?;
    }
    zip.finish().map_err(|e| msg(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod standard_layout {
    /// Renders a profile JSON (CA_PROFILE_JSON) to a Word file (CA_OUT) for visual checks.
    #[test]
    #[ignore]
    fn render_from_env() {
        let p: crate::model::Profile = serde_json::from_str(&std::fs::read_to_string(std::env::var("CA_PROFILE_JSON").unwrap()).unwrap()).unwrap();
        super::export_docx_standard(&p, std::path::Path::new(&std::env::var("CA_OUT").unwrap())).unwrap();
    }
}
