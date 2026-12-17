# Career Agent — Web Scraping and Job Ingestion Review

Review type: senior/principal engineering review  
Validation date: 2026-12-14  
Scope: `src-tauri/src/sources.rs`, `scan.rs`, `hn.rs`, job persistence, and related tests.

## Executive conclusion

The current subsystem is primarily an **API-based job ingestion pipeline**, not a general-purpose web scraper. That is the correct direction for a local-first MVP: official ATS APIs are generally more stable, cheaper, and safer than scraping rendered career pages.

Current assessment:

- **Internal prototype:** acceptable
- **Closed beta:** not ready
- **Public production:** not ready
- **Overall ingestion maturity:** 5/10

The biggest risk is not extraction quality. It is **data correctness**. A malformed or unexpectedly empty provider response can be treated as authoritative and cause existing jobs to be marked closed.

## Current architecture

```text
Company / HN source
        ↓
Provider URL construction
        ↓
One HTTP request
        ↓
Provider-specific JSON parser
        ↓
RawJob normalization
        ↓
SQLite upsert + FTS update
        ↓
Close jobs not seen in this scan
        ↓
Local matching and optional AI reranking
```

Relevant implementation:

- Provider endpoints and dispatch: [sources.rs:30](/Users/rahulkavati/github/career-agent-source/src-tauri/src/sources.rs:30)
- Provider parsing: [sources.rs:71](/Users/rahulkavati/github/career-agent-source/src-tauri/src/sources.rs:71)
- Job upsert and identity: [scan.rs:37](/Users/rahulkavati/github/career-agent-source/src-tauri/src/scan.rs:37)
- Concurrent scan execution: [scan.rs:173](/Users/rahulkavati/github/career-agent-source/src-tauri/src/scan.rs:173)
- HN discovery: [scan.rs:141](/Users/rahulkavati/github/career-agent-source/src-tauri/src/scan.rs:141)
- HN parsing: [hn.rs:29](/Users/rahulkavati/github/career-agent-source/src-tauri/src/hn.rs:29)

## Strengths

1. Uses public ATS APIs instead of trying to automate arbitrary career pages.
2. Has adapters for Greenhouse, Lever, Ashby, Workable, SmartRecruiters, Recruitee, Breezy, and Hacker News.
3. Uses transactions when inserting/updating jobs.
4. Maintains a stable external-source identity using `source`, `company_id`, and external job ID.
5. Tracks `first_seen`, `last_seen`, `closed`, and `content_hash`.
6. Updates FTS records when job content changes.
7. Limits normal company fetch concurrency to six concurrent tasks.
8. Separates deterministic local scoring from optional AI reranking.
9. Includes parser unit tests for several providers and salary/HTML cases.

## Verified findings

### P0 — CA-SCRAPE-P0-001: Empty successful responses can close all jobs

Evidence:

- Fetching a successful HTTP response produces a vector of parsed jobs: [sources.rs:43](/Users/rahulkavati/github/career-agent-source/src-tauri/src/sources.rs:43)
- A parser can return an empty vector when expected fields are missing or the provider schema changes.
- The scan closes jobs not seen in the response: [scan.rs:188](/Users/rahulkavati/github/career-agent-source/src-tauri/src/scan.rs:188), [scan.rs:193](/Users/rahulkavati/github/career-agent-source/src-tauri/src/scan.rs:193)

Impact:

- A provider schema change, partial outage, or parser bug can make every existing job for a company appear expired.
- This is a data-integrity failure, not merely a stale-result issue.

Required fix:

- Treat HTTP success and source completeness as separate states.
- Reject empty or suspiciously small responses unless the provider explicitly confirms an empty board.
- Close jobs only after repeated confirmed misses.
- Preserve the last known good snapshot.

Complexity: Medium.  
Status: Verified statically.

### P1 — CA-SCRAPE-P1-001: No source retry, backoff, or rate-limit policy

Evidence: [sources.rs:43](/Users/rahulkavati/github/career-agent-source/src-tauri/src/sources.rs:43) performs one request per source. The AI client has retry logic, but source adapters do not.

Missing behavior:

- `Retry-After` handling.
- Exponential backoff with jitter.
- Per-provider request budgets.
- Circuit breakers.
- Retry classification.
- Source health state.

Impact: temporary 429, 500, timeout, or network errors cause missing jobs and unreliable scan results.

Complexity: Medium.  
Status: Verified statically.

### P1 — CA-SCRAPE-P1-002: Pagination is not implemented as a provider capability

Evidence: SmartRecruiters is configured with a fixed `limit=100`: [sources.rs:36](/Users/rahulkavati/github/career-agent-source/src-tauri/src/sources.rs:36).

Impact: companies with more than 100 postings may be silently truncated. The current architecture has no general cursor/page abstraction.

Required fix: each adapter should return a page plus continuation metadata, and the scanner should continue until the provider reports completion or a configured safety budget is reached.

Complexity: Medium.  
Status: Verified statically.

### P1 — CA-SCRAPE-P1-003: Provider response schemas are not validated

Evidence: parsers directly read untyped `serde_json::Value` fields, for example Greenhouse: [sources.rs:71](/Users/rahulkavati/github/career-agent-source/src-tauri/src/sources.rs:71).

Impact: upstream schema changes degrade into empty strings or empty job lists rather than explicit adapter failures.

Required fix:

- Use typed provider response structures.
- Validate required response fields.
- Reject missing IDs, titles, and application URLs.
- Record parser/version failures separately from source outages.

Complexity: Medium.  
Status: Verified statically.

### P1 — CA-SCRAPE-P1-004: Normalized job data is incomplete and inconsistent

Evidence:

- The shared model contains only basic fields: [sources.rs:9](/Users/rahulkavati/github/career-agent-source/src-tauri/src/sources.rs:9)
- SmartRecruiters stores an empty description: [sources.rs:175](/Users/rahulkavati/github/career-agent-source/src-tauri/src/sources.rs:175)

Missing or weakly normalized fields:

- Employment type.
- Department/team.
- Seniority.
- Country and normalized region.
- Work authorization and sponsorship evidence.
- Compensation period and confidence.
- Canonical apply URL.
- Source update timestamp.
- Provenance and parser version.

Impact: inconsistent recommendation quality and weaker filtering across ATS providers.

Complexity: Medium/High.  
Status: Verified statically.

### P1 — CA-SCRAPE-P1-005: Cross-source duplicate detection is limited

Evidence: primary job identity is `source:company_id:external_id`: [scan.rs:45](/Users/rahulkavati/github/career-agent-source/src-tauri/src/scan.rs:45).

This does not merge:

- Hacker News posts with the corresponding ATS job.
- Jobs duplicated across two configured company records.
- Reposted roles with a new provider ID.
- Jobs moved between ATS providers.

Required fix: retain the provider identity, but add a canonical fingerprint using normalized company, title, location, and canonical application URL.

Complexity: Medium.  
Status: Verified statically.

### P1 — CA-SCRAPE-P1-006: HN ingestion is heuristic and partially lossy

Evidence:

- The current HN thread search uses `hitsPerPage=10`: [hn.rs:29](/Users/rahulkavati/github/career-agent-source/src-tauri/src/hn.rs:29)
- HN job stories are capped at 80 and individual failed fetches are ignored: [hn.rs:81](/Users/rahulkavati/github/career-agent-source/src-tauri/src/hn.rs:81)
- Company, title, and location are inferred with regular expressions and title conventions: [hn.rs:40](/Users/rahulkavati/github/career-agent-source/src-tauri/src/hn.rs:40)

Impact: useful discovery signal, but lower precision and completeness than ATS-originated data.

Required fix: label HN data as lower-confidence, preserve the original HN URL, record partial-fetch counts, and avoid treating HN absence as authoritative job closure.

Complexity: Low/Medium.  
Status: Verified statically.

### P2 — CA-SCRAPE-P2-001: HTML parsing uses regular expressions

Evidence: [sources.rs:226](/Users/rahulkavati/github/career-agent-source/src-tauri/src/sources.rs:226).

Impact: malformed HTML, nested markup, tables, hidden elements, scripts, and provider-specific formatting can be normalized incorrectly.

Recommendation: use a real HTML parser, remove scripts/styles/hidden content, and preserve semantic block boundaries.

Complexity: Low/Medium.  
Status: Verified statically.

### P2 — CA-SCRAPE-P2-002: Salary extraction is narrow and lacks confidence

Evidence: [sources.rs:240](/Users/rahulkavati/github/career-agent-source/src-tauri/src/sources.rs:240).

The parser primarily handles explicit ranges such as `$185k–$230k` and does not model hourly/monthly/annual periods or uncertainty.

Recommendation: store `min`, `max`, `currency`, `period`, `raw_text`, and `confidence`. Do not turn uncertain compensation into a hard eligibility decision.

Complexity: Medium.  
Status: Verified statically.

### P2 — CA-SCRAPE-P2-003: Source provenance and observation history are insufficient

The jobs table records source and timestamps, but not:

- HTTP status.
- Response hash.
- Result count.
- Fetch duration.
- Retry count.
- Parser version.
- Completeness status.
- Error class.

Impact: engineers cannot reliably explain why a source changed, failed, or closed jobs.

Complexity: Medium.  
Status: Verified statically.

### P2 — CA-SCRAPE-P2-004: The scanner has no source-specific concurrency or politeness model

Evidence: normal sources share a global semaphore of six: [scan.rs:180](/Users/rahulkavati/github/career-agent-source/src-tauri/src/scan.rs:180). HN job-story fetching launches up to 80 tasks: [hn.rs:84](/Users/rahulkavati/github/career-agent-source/src-tauri/src/hn.rs:84).

Impact: concurrency may be acceptable for some APIs but excessive for others, and there is no host-level rate control or adaptive behavior.

Complexity: Medium.  
Status: Verified statically.

## Recommended target architecture

### Provider adapter contract

Each provider should implement:

```text
validate_configuration()
fetch_page(cursor)
parse_page(response)
normalize_job(raw)
validate_completeness(page)
canonicalize_url(url)
classify_failure(error)
```

The scan coordinator should not contain provider-specific assumptions.

### Staged ingestion

```text
fetch
  ↓
HTTP validation
  ↓
typed schema validation
  ↓
provider parsing
  ↓
normalization
  ↓
quality/completeness gate
  ↓
identity and deduplication
  ↓
transactional upsert
  ↓
delayed closure evaluation
  ↓
matching and ranking
```

The current system combines upsert and closure decisions too closely. Closure must be based on a validated, complete source snapshot.

### Source observation table

Add a durable source-observation record containing:

```text
source_id
fetched_at
http_status
response_hash
result_count
duration_ms
retry_count
parser_version
completeness
failure_class
```

This enables diagnostics, safe closure, and source-health reporting.

### Deterministic first, AI second

Do not use an LLM for ordinary ingestion. Use deterministic code for IDs, URLs, dates, salary parsing, location normalization, remote status, pagination, and deduplication.

Use AI only for ambiguous tasks such as:

- Seniority classification.
- Skill extraction.
- Sponsorship interpretation.
- Explanation generation.

AI-derived fields should retain evidence text and confidence rather than becoming unexplained database facts.

## Implementation roadmap

### Immediate release blockers

1. Prevent empty/malformed responses from closing jobs.
2. Add source retries, backoff, and 429 handling.
3. Add response-shape and completeness validation.
4. Implement SmartRecruiters pagination.
5. Record source health and last-known-good snapshots.

### Required before beta

1. Introduce typed adapters.
2. Add canonical URL normalization and cross-source deduplication.
3. Normalize employment type, seniority, sponsorship, and compensation period.
4. Replace regex HTML stripping with an HTML parser.
5. Add fixture tests for normal, empty, malformed, paginated, rate-limited, and changed-schema responses.
6. Add per-provider request budgets and host-level rate limiting.

### Required before public release

1. Measure freshness, duplicate rate, false-closure rate, and parser failure rate.
2. Expose provenance and confidence in the UI.
3. Add parser-version migrations for stored data.
4. Add local diagnostics showing source health.
5. Establish documented access-policy and rate-limit compliance for every provider.

## Acceptance criteria

The subsystem should not be considered production-ready until it can demonstrate:

- Zero job closures from malformed or incomplete fixtures.
- Correct pagination for every paginated provider.
- Retry and backoff behavior for 429, 5xx, and timeout fixtures.
- Stable deduplication across ATS and HN representations.
- Explicit source-health states.
- Preserved last-known-good data during outages.
- Parser tests for every supported ATS.
- Measured scan behavior at 100,000 jobs.
- Explainable provenance for every normalized job.

## Final assessment

The current design is a sound **starting point for API-based job collection**, and avoiding unrestricted browser scraping is the right decision. The system is not yet reliable enough to be the source of truth for job freshness or availability.

The first engineering priority should be **data safety**: validate source completeness, preserve last-known-good snapshots, and delay closure. After that, improve pagination, retries, normalization, provenance, and cross-source deduplication.
