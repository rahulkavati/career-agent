# Career Agent

A local-first desktop app for macOS and Windows that finds jobs that fit you, ranks them, checks and tailors your resume, and tracks your applications. There is no account and no server: everything lives on your computer, and AI runs on your own key.

## What works in this build

- **First run:** splash, 3 onboarding screens, and a 9-step setup that saves as you go and resumes where you left off.
- **AI provider (bring your own key):** NVIDIA NIM by default, or any OpenAI-compatible API. The key is stored in the system keychain (macOS Keychain, Windows Credential Manager). It has a connection test, a model choice, and a monthly token limit with usage tracking.
- **Resume import:** PDF, DOCX, TXT or MD, with live progress. The AI turns the resume into an editable profile.
- **ATS check:** local rules, so no AI is needed. It checks contact details, multi-column layouts, section headings, date formats, length and measurable results.
- **Job discovery:** public job-board APIs of Greenhouse, Lever and Ashby. You can add any company by pasting its careers link, and 39 starter companies are included. Boards that no longer exist turn off automatically. Postings that disappear are marked closed.
- **Matching in two stages:**
  - Local rules score every job: title, skills, level, location, pay and exclusions.
  - The AI re-ranks only the top 25 candidates and explains each match with reasons and gaps. Results are cached per profile.
- **Scheduling:** background scans every 1, 3, 6, 12 or 24 hours, or only when asked. Quiet hours are respected, start times are spread a little, and a sleeping laptop gets one catch-up scan on wake. Closing the window keeps the agent running in the menu bar / system tray.
- **Today:** strong matches, a pipeline summary, and resume versions waiting for approval.
- **Jobs:** full-text search (SQLite FTS5) and New / Saved / Applied / Hidden lists. Keyboard: `J`/`K` move, `S` save, `H` hide, `Enter` opens the posting.
- **Resume tailoring:** the AI rewords existing bullets for one job. Edits that don't match a real bullet are dropped, and new terms that aren't in your profile are flagged for you to check. Nothing is used until you approve it.
- **Export:** ATS-safe Word files (.docx) in three templates: Classic, Compact and Modern.
- **Applications tracker:** Applied, Interviewing, Offer, Rejected, Withdrawn.
- **Notifications:** a daily digest or one per scan.
- **Data:** export all data as JSON, an activity log, and a link to open the data folder.
- **Native feel:**
  - macOS: overlay title bar.
  - Both platforms: native scrolling, light and dark mode that follow the system, keyboard shortcuts (`⌘/Ctrl 1–5`, `⌘/Ctrl K`, `⌘/Ctrl ,`), reduced-motion support, and fonts bundled for offline use.

**Not in this build yet:** Gmail, LinkedIn sign-in, the in-app agent browser with autofill, and the assistant chat. The design canvas and design brief cover them.

## Run it

You need Node 22+ and Rust (stable). On Linux you also need the Tauri system libraries (see `.github/workflows/ci.yml`).

```bash
npm install
npm run tauri dev      # desktop app with hot reload
npm run tauri build    # installers for the current OS
```

`npm run dev` alone opens the UI in a browser with sample data, which is handy for design review. Add `?demo=app` or `?demo=setup&step=prefs` to the URL to jump to a screen.

## Tests

```bash
cargo test --manifest-path src-tauri/Cargo.toml   # 16 Rust tests: parsing, matching, ATS, DOCX, scheduling, storage
npm test                                          # frontend utilities
npm run typecheck
```

## Releases

Push a tag like `v0.1.0` and `.github/workflows/release.yml` builds draft releases for macOS (Apple Silicon and Intel) and Windows. Add the Apple signing secrets to sign and notarize macOS builds. Windows builds are unsigned until you add a code-signing certificate.

## Layout

```
src/                 React + TypeScript UI
  lib/api.ts         typed commands (browser mock in lib/mock.ts)
  screens/           Onboarding, Setup, Today, Jobs, Resumes, Applications, Settings
src-tauri/src/
  commands.rs        everything the UI can call
  ai.rs              OpenAI-compatible client, usage tracking, JSON validation
  resume.rs          text extraction, AI parsing, ATS rules, DOCX export
  sources.rs         Greenhouse / Lever / Ashby fetchers, link detection, salary parsing
  matching.rs        local scoring and AI re-ranking
  scan.rs            scan pipeline and schedule rules
  tailor.rs          truthful tailoring with fact checks
  secrets.rs         OS keychain
  db.rs, migrations/ SQLite (WAL) with versioned migrations
```

## Privacy

- Your profile, resumes, jobs and applications live in one SQLite file in the app data folder.
- The AI key lives only in the OS keychain.
- The only network calls go to public job-board APIs and to the AI provider you configured.
- The AI is sent only what each task needs: resume text when importing, a short profile summary plus one job when ranking or tailoring.
