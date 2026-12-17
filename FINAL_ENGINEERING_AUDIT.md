# Career Agent — Final Engineering Audit

Validation date: 2026-12-14

Scope: static re-validation of the current checkout against the prior audit and the requested MVP. No source code was changed. Tests, builds, installers, real websites, and real applications were not executed.

## Final verdict

**Ready for internal testing only.**

The repository contains a credible local-first Tauri prototype, but it is not ready for beta distribution. The highest-risk area is application autofill and submission: the implementation uses heuristic DOM matching, has no sensitive-field policy, and treats a clicked button as a successful application submission.

The previous audit findings were rechecked against the current files. The critical findings below remain valid.

## Re-validation summary

Confirmed in the current checkout:

- No browser extension, Manifest V3 package, or Native Messaging host exists.
- The browser implementation is an embedded Tauri webview.
- Autofill scans only the current document's basic form controls.
- Submission chooses a button using broad text matching and records success immediately.
- External web content is loaded while the custom resume protocol permits wildcard CORS.
- A malformed or empty successful source response can close previously known jobs.
- Cancellation is cooperative and does not cancel the in-flight AI request.
- Export is partial and full data deletion is absent.
- CI tests Ubuntu only; release configuration does not prove signed, tested macOS and Windows artifacts.
- The supplied directory is not a Git worktree.

## P0 — Critical findings

### CA-P0-001 — Unsafe heuristic application submission

- **Category:** Autofill, data integrity
- **Evidence:** [src-tauri/src/browser.rs:247](/Users/rahulkavati/github/career-agent-source/src-tauri/src/browser.rs:247)
- **Finding:** `autofill_submit` searches visible buttons and submit inputs for broad labels such as `submit`, `apply`, and `send application`, clicks the first match, then marks the application as applied.
- **Impact:** The wrong button may be clicked, a non-application form may be submitted, or a failed submission may be recorded as successful.
- **Remediation:** Disable automated submission until there are site-specific targets, explicit page identity checks, post-submit confirmation checks, and separate `attempted`, `confirmed`, and `unknown` states.
- **Complexity:** High.
- **Status:** Verified statically; browser fixtures are still required.

### CA-P0-002 — Sensitive and legal fields can be filled by weak matching

- **Category:** Privacy, legal safety
- **Evidence:** [src-tauri/src/autofill.js:51](/Users/rahulkavati/github/career-agent-source/src-tauri/src/autofill.js:51), [src-tauri/src/autofill.js:136](/Users/rahulkavati/github/career-agent-source/src-tauri/src/autofill.js:136)
- **Finding:** Saved answers are selected by token overlap and radio/checkbox options by loose prefix matching. There is no protected handling for work authorization, sponsorship, demographic data, legal declarations, salary, veteran status, or disability questions.
- **Impact:** Incorrect legally meaningful information may be entered under the user's identity.
- **Remediation:** Classify sensitive fields, never autofill them by default, require per-field confirmation, and keep an audit trail.
- **Complexity:** High.
- **Status:** Verified statically.

## P1 — High findings

### CA-P1-001 — Required browser-extension architecture is absent

- **Category:** Product completeness
- **Evidence:** [src-tauri/src/browser.rs:1](/Users/rahulkavati/github/career-agent-source/src-tauri/src/browser.rs:1)
- **Finding:** The product uses an embedded Tauri webview. No extension manifest, content script package, Native Messaging host, browser registration, or Chrome/Edge integration exists.
- **Impact:** The documented extension requirement is not implemented.
- **Remediation:** Choose one supported architecture. If Chrome/Edge extension support remains required, implement authenticated messaging and separate browser packages before beta.
- **Complexity:** High.
- **Status:** Verified statically.

### CA-P1-002 — No persistent autonomous-agent runtime

- **Category:** Agent autonomy
- **Evidence:** [src-tauri/src/lib.rs:91](/Users/rahulkavati/github/career-agent-source/src-tauri/src/lib.rs:91)
- **Finding:** The scheduler checks whether a scan is due and starts a scan. There is no durable task queue, goal model, tool registry, checkpointing, task lease, crash recovery, or persistent execution state.
- **Impact:** The implementation is a scheduled scanner, not a persistent agent. Work is lost across crashes and partial failures.
- **Remediation:** Implement a narrow deterministic workflow engine with durable task states, retries, checkpoints, cancellation, and approval gates.
- **Complexity:** High.
- **Status:** Verified statically.

### CA-P1-003 — Empty source responses can close all jobs for a company

- **Category:** Discovery reliability
- **Evidence:** [src-tauri/src/scan.rs:188](/Users/rahulkavati/github/career-agent-source/src-tauri/src/scan.rs:188), [src-tauri/src/scan.rs:193](/Users/rahulkavati/github/career-agent-source/src-tauri/src/scan.rs:193)
- **Finding:** Any successful fetch is followed by a closure update for jobs not seen in the response. Parsers can return an empty vector when an upstream schema changes.
- **Impact:** A transient or malformed response can make an entire company's active jobs disappear.
- **Remediation:** Add schema/completeness checks, minimum-result thresholds, response fingerprints, and delayed closure after repeated confirmed misses.
- **Complexity:** Medium.
- **Status:** Verified statically.

### CA-P1-004 — Resume custom protocol exposes a privacy-sensitive surface

- **Category:** Security, privacy
- **Evidence:** [src-tauri/src/lib.rs:126](/Users/rahulkavati/github/career-agent-source/src-tauri/src/lib.rs:126), [src-tauri/src/lib.rs:135](/Users/rahulkavati/github/career-agent-source/src-tauri/src/lib.rs:135)
- **Finding:** The custom protocol serves the original resume and sets `Access-Control-Allow-Origin: *`, while arbitrary HTTP(S) websites are loaded in an application webview: [browser.rs:85](/Users/rahulkavati/github/career-agent-source/src-tauri/src/browser.rs:85).
- **Impact:** Depending on platform WebView behavior, external content may be able to request local resume content.
- **Remediation:** Remove wildcard CORS, use one-time authenticated tokens, isolate resume rendering from external browsing, and validate on WebKit and WebView2.
- **Complexity:** Medium.
- **Status:** Exposure verified statically; exploitability requires runtime validation.

### CA-P1-005 — Full data deletion is missing

- **Category:** Privacy
- **Evidence:** [src-tauri/src/commands.rs:76](/Users/rahulkavati/github/career-agent-source/src-tauri/src/commands.rs:76), [src-tauri/src/commands.rs:699](/Users/rahulkavati/github/career-agent-source/src-tauri/src/commands.rs:699)
- **Finding:** The application can remove the AI key and some resume rows, but has no complete deletion workflow for profile, answers, jobs, applications, activity, scans, AI usage, logs, original files, and the database.
- **Impact:** The local-first privacy promise is incomplete.
- **Remediation:** Add a transactional “delete all data” flow with keychain removal, file cleanup, log cleanup, confirmation, and verification.
- **Complexity:** Medium.
- **Status:** Verified statically.

### CA-P1-006 — Data export is incomplete

- **Category:** Privacy, portability
- **Evidence:** [src-tauri/src/commands.rs:609](/Users/rahulkavati/github/career-agent-source/src-tauri/src/commands.rs:609)
- **Finding:** Export includes profile, settings, resumes, applications, answers, and saved jobs, but omits companies, discovered sources, hidden/closed jobs, scans, activity, AI usage, original resume metadata/file, and database state.
- **Impact:** Users cannot fully migrate or reproduce their data.
- **Remediation:** Define and version a complete export schema; optionally package original files.
- **Complexity:** Medium.
- **Status:** Verified statically.

### CA-P1-007 — Cross-platform release readiness is unverified

- **Category:** Release engineering
- **Evidence:** [ci.yml:8](/Users/rahulkavati/github/career-agent-source/.github/workflows/ci.yml:8), [release.yml:15](/Users/rahulkavati/github/career-agent-source/.github/workflows/release.yml:15)
- **Finding:** CI runs Ubuntu only. The release matrix declares macOS and Windows builds but does not establish platform smoke tests, signing gates, clean-machine installation tests, or runtime validation.
- **Impact:** Windows WebView2, keychain, tray, printing, custom protocols, signing, and installer behavior remain unknown.
- **Remediation:** Add macOS Intel/Apple Silicon and Windows CI, signed artifact checks, installer smoke tests, and clean-machine validation.
- **Complexity:** High.
- **Status:** Verified statically.

### CA-P1-008 — Import cancellation does not cancel AI work

- **Category:** AI reliability and cost
- **Evidence:** [src-tauri/src/commands.rs:161](/Users/rahulkavati/github/career-agent-source/src-tauri/src/commands.rs:161), [src-tauri/src/commands.rs:197](/Users/rahulkavati/github/career-agent-source/src-tauri/src/commands.rs:197)
- **Finding:** Cancellation increments a generation counter, but the in-flight request continues until it finishes.
- **Impact:** Cancellation does not stop latency, provider usage, or memory consumption.
- **Remediation:** Propagate cancellation tokens to all HTTP and AI operations.
- **Complexity:** Medium.
- **Status:** Verified statically.

### CA-P1-009 — No backup, restore, or corruption recovery workflow

- **Category:** Persistence
- **Evidence:** [src-tauri/src/db.rs:12](/Users/rahulkavati/github/career-agent-source/src-tauri/src/db.rs:12)
- **Finding:** SQLite is opened and migrated, but there is no backup rotation, restore validation, integrity check, or migration recovery path.
- **Impact:** A damaged database or failed upgrade can permanently lose career data.
- **Remediation:** Add atomic versioned backups, restore validation, integrity checks, and migration recovery.
- **Complexity:** Medium.
- **Status:** Verified statically.

### CA-P1-010 — Referential integrity is incomplete

- **Category:** Database
- **Evidence:** [src-tauri/migrations/0001_init.sql:22](/Users/rahulkavati/github/career-agent-source/src-tauri/migrations/0001_init.sql:22)
- **Finding:** `company_id`, `job_id`, and `resume_id` columns exist without foreign-key constraints or explicit cascade policy.
- **Impact:** Orphaned applications and resume references can accumulate.
- **Remediation:** Add foreign keys through a migration and test cleanup/cascade behavior.
- **Complexity:** Medium.
- **Status:** Verified statically.

### CA-P1-011 — Job-source requests lack robust retry and rate-limit policy

- **Category:** Discovery reliability
- **Evidence:** [src-tauri/src/sources.rs:43](/Users/rahulkavati/github/career-agent-source/src-tauri/src/sources.rs:43)
- **Finding:** Source requests make one HTTP attempt. The AI client has retry logic, but ATS-source fetching does not have equivalent retry-after handling, backoff, pagination, or source health state.
- **Impact:** Temporary errors cause missing jobs and repeated load on public APIs.
- **Remediation:** Add per-source retry/backoff, rate limits, pagination, response validation, and health tracking.
- **Complexity:** Medium.
- **Status:** Verified statically.

## P2 — Medium findings

1. **Prompt-based JSON rather than provider schema enforcement.** [ai.rs:200](/Users/rahulkavati/github/career-agent-source/src-tauri/src/ai.rs:200)
2. **Sensitive AI response fragments can enter logs.** [ai.rs:210](/Users/rahulkavati/github/career-agent-source/src-tauri/src/ai.rs:210)
3. **Autofill has no iframe, shadow DOM, or robust dynamic-form support.** [autofill.js:82](/Users/rahulkavati/github/career-agent-source/src-tauri/src/autofill.js:82)
4. **Autofill performs no post-fill validation.** [autofill.js:61](/Users/rahulkavati/github/career-agent-source/src-tauri/src/autofill.js:61)
5. **Full rescoring reads and updates every open job.** [scan.rs:74](/Users/rahulkavati/github/career-agent-source/src-tauri/src/scan.rs:74)
6. **Activity, AI usage, scans, closed jobs, and FTS data have no retention policy.** [0001_init.sql:60](/Users/rahulkavati/github/career-agent-source/src-tauri/migrations/0001_init.sql:60)
7. **Resume import and file commands have no explicit size/path policy.** [commands.rs:168](/Users/rahulkavati/github/career-agent-source/src-tauri/src/commands.rs:168)
8. **No end-to-end, browser-fixture, security, or cross-platform test suite exists.**

## P3 — Low findings

1. `commands.rs` is a large application-service boundary and should be split as the product grows.
2. `AppError` exposes low-level provider/database messages directly to the UI. [error.rs:4](/Users/rahulkavati/github/career-agent-source/src-tauri/src/error.rs:4)
3. Preview HTML has a global in-memory map with only a total-entry threshold. [commands.rs:758](/Users/rahulkavati/github/career-agent-source/src-tauri/src/commands.rs:758)
4. The checkout contains generated artifacts, logs, archives, `dist`, and `node_modules`, making clean auditing harder.
5. The supplied directory is not a Git worktree, so history and tracked-file provenance could not be validated.

## Product status matrix

| Area | Status |
|---|---|
| Tauri desktop shell | Implemented prototype |
| React/TypeScript UI | Implemented prototype |
| SQLite/WAL/FTS5 | Implemented, incomplete integrity/recovery |
| NVIDIA/OpenAI-compatible AI | Implemented, incomplete safety controls |
| Resume import and ATS scoring | Implemented |
| ATS job ingestion | Partial and vulnerable to source failure modes |
| Local matching and AI reranking | Partial |
| Scheduled scanning | Partial |
| Persistent autonomous agent | Missing |
| Browser extension/Native Messaging | Missing |
| In-app autofill | Prototype only |
| Safe application submission | Not production-safe |
| Application tracking | Basic implementation |
| Complete export/deletion | Missing |
| Cross-platform release validation | Unverified |

## Recommended release sequence

### Before any beta

1. Remove or disable automated submit.
2. Protect sensitive/legal fields.
3. Fix custom-protocol isolation.
4. Prevent empty source responses from closing jobs.
5. Add complete export and deletion.
6. Add browser fixtures and failure-injection tests.

### Before public release

1. Add durable workflow state if “agent” remains a product claim.
2. Validate macOS and Windows installers on clean machines.
3. Implement signing/notarization gates.
4. Add backup/restore and database integrity workflows.
5. Measure idle memory, CPU, installer size, and 100,000-job behavior.
6. Complete the extension architecture or remove that requirement from the product scope.

## Review limitations

- No files other than this report were changed.
- No build, test, installer, browser, or network workflow was executed.
- No real application was opened or submitted.
- Runtime custom-protocol behavior requires macOS WebKit and Windows WebView2 testing.
- Performance targets were not claimed because no measurements were taken.
- No credentials, API keys, or personal data were printed.
