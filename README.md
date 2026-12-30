<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="96" alt="Career Agent icon" />

# Career Agent

**A local-first desktop app that finds jobs that fit you, fills in applications, and tracks what comes back.**
No account, no server: everything stays on your computer, and the AI runs on your own key.

[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-orange.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows-lightgrey.svg)
![Built with Tauri](https://img.shields.io/badge/built%20with-Tauri%202%20%2B%20React%2019-blue.svg)

<img src="docs/screenshots/today.png" alt="Today: what needs you, best new matches and how your applications are going" width="900" />

</div>

## Why

Job searching means the same work every day: finding roles that actually fit, retyping the same details into every
application form, and keeping track of who replied. Career Agent does that work on your own machine. It never sends
your data to a server of its own, and it never presses Submit for you.

## Features

**Find jobs that fit**
- Searches public job boards: Greenhouse, Lever, Ashby, Workable, SmartRecruiters, Recruitee, Breezy and Workday, plus
  Hacker News "Who is hiring" posts and community new-grad lists. Add any company by pasting its careers link.
- Ranks every job in two stages: fast local rules for title, skills, level, years, location, pay, visa sponsorship and
  security clearance, then an AI check on the shortlist only. Duplicate postings are folded into one.
- Runs only when you ask, with filters for recency, locations, remote work and visa needs.

**Apply faster, safely**
- Opens postings in a built-in browser and fills multi-page application forms (Greenhouse, Ashby, Lever, Workday,
  SmartRecruiters, Workable and more) from your profile and saved answers.
- Pauses for anything it shouldn't guess (legal questions, consents, sponsorship) and remembers your answers for next
  time.
- **Never presses Submit.** You review the page and submit it yourself.

**Resumes**
- Imports PDF, DOCX, TXT or Markdown into an editable profile.
- Runs an ATS check with local rules, no AI needed.
- Tailors truthfully: it rewords your real bullets for one job and flags anything that isn't on your profile.
- Keeps a resume per target role (for example, one for AI Engineer roles) and exports ATS-safe Word files in several
  templates.

**Track everything**
- Applications board and list: Applied, Assessment, Interviewing, Offer, Not moving forward.
- Optional read-only Gmail sync that files replies under the right application and holds unclear emails for you to
  decide.
- A Today dashboard with your streak, reply rate, what needs you and your best new matches.
- A floating quick-add button: drop any job link onto it from anywhere.

**Your AI, your key**
- Works with NVIDIA NIM, OpenAI, Anthropic, Google Gemini, OpenRouter, Groq, xAI, DeepSeek, Mistral, Together AI,
  Fireworks, Cerebras, Hugging Face and Perplexity, or any OpenAI-compatible endpoint.
- The key is stored in your system keychain, with a monthly token limit and usage tracking.

## Screenshots

| Jobs, with why each one fits | Auto-apply pauses for what only you can answer |
|---|---|
| ![Jobs](docs/screenshots/jobs.png) | ![Auto-apply](docs/screenshots/auto-apply.png) |

| Applications board | Profile and resumes |
|---|---|
| ![Applications](docs/screenshots/applications.png) | ![Profile](docs/screenshots/profile.png) |

| Dark mode | Guided setup |
|---|---|
| ![Jobs in dark mode](docs/screenshots/jobs-dark.png) | ![Setup](docs/screenshots/setup.png) |

<sub>Screenshots use the built-in demo data (a fictional candidate and companies).</sub>

## Privacy

- Your profile, resumes, jobs and applications live in one SQLite file in the app's data folder.
- Your AI key lives only in the system keychain (macOS Keychain, Windows Credential Manager).
- Network calls go only to public job-board APIs, to the AI provider you choose, to the job sites you open, and to Gmail
  if you connect it (read-only, with a Google client you create yourself; see [docs/google-oauth.md](docs/google-oauth.md)).
- The AI receives only what each task needs, such as one job and a short profile summary when ranking.

## Get started

You need [Node.js](https://nodejs.org) 22+ and [Rust](https://rustup.rs) (stable). On Linux you also need the Tauri
system libraries (see [.github/workflows/ci.yml](.github/workflows/ci.yml)).

```bash
git clone https://github.com/rahulkavati/career-agent.git
cd career-agent
npm install
npm run tauri dev      # run the desktop app with hot reload
npm run tauri build    # build an installer for your OS
```

**Try the interface without installing anything native:** `npm run dev` opens the UI in a browser with demo data. Add
`?demo=app` to the URL to jump into the app, `?demo=setup&step=prefs` for a setup step, or `&big=1` for a large data set.

On first launch, setup walks you through your resume, what you're looking for, and an AI key. Gmail is optional and can
be connected later from Applications.

## Tests

```bash
npm test                                         # frontend unit tests (Vitest)
npm run typecheck                                # TypeScript
cargo test --manifest-path src-tauri/Cargo.toml  # Rust: parsing, matching, ranking, Gmail matching, apply flows, search
python3 tools/layout-audit/flows.py http://localhost:1420 /tmp/flows   # UI regression checks (Playwright), with npm run dev
```

The layout and accessibility work is documented in [docs/qa/LAYOUT_QA_REMEDIATION.md](docs/qa/LAYOUT_QA_REMEDIATION.md).

## Project layout

```
src/                     React + TypeScript interface
  screens/               Today, Jobs, Applications, Profile, Preferences, Companies, Settings, Setup, Browser
  components/            shared UI (sheets, folding sections, answers, appearance)
  lib/api.ts             typed commands (browser demo data in lib/mock.ts)
src-tauri/src/           Rust core
  sources.rs, hn.rs      job-board fetchers and link detection
  matching.rs, rank.rs   local scoring, deduplication and final ranking
  scan.rs                the search pipeline
  apply.rs, autofill.js  the auto-apply coordinator and in-page form filler
  resume.rs, tailor.rs   import, ATS check, Word export, truthful tailoring
  gmail.rs, mailclass.rs Gmail sync and reply classification
  ai.rs, providers.rs    AI providers, usage limits, structured answers
  db.rs, migrations/     SQLite (WAL) with versioned migrations
tools/                   test portal for multi-page forms, layout audit scripts
```

## Releases

Pushing a tag such as `v0.1.0` runs [.github/workflows/release.yml](.github/workflows/release.yml), which builds draft
releases for macOS (Apple Silicon and Intel) and Windows. Add Apple signing secrets to sign and notarize macOS builds.

## Contributing

Issues and pull requests are welcome. Please run the tests above before opening a pull request, and keep the two rules
that make the app trustworthy: data stays on the user's machine, and Career Agent never submits an application by
itself.

## License and attribution

Career Agent is created by **[Rahul Kavati](https://github.com/rahulkavati)** and released under the
[Apache License 2.0](LICENSE).

You may use, change and share it, including commercially. If you redistribute it or build on it, keep the
[LICENSE](LICENSE) and [NOTICE](NOTICE) files, which credit Rahul Kavati as the original author, and say what you
changed. Third-party code is listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
