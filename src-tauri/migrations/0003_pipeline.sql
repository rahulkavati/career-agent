-- Pipeline v2: structured job facts, duplicate clustering, the top-100 shortlist, and safer, cheaper fetching.
ALTER TABLE companies ADD COLUMN etag TEXT;
ALTER TABLE companies ADD COLUMN last_modified TEXT;
ALTER TABLE companies ADD COLUMN last_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE companies ADD COLUMN fail_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE companies ADD COLUMN empty_streak INTEGER NOT NULL DEFAULT 0;
ALTER TABLE companies ADD COLUMN sponsors INTEGER;

ALTER TABLE jobs ADD COLUMN countries TEXT NOT NULL DEFAULT '';
ALTER TABLE jobs ADD COLUMN level TEXT;
ALTER TABLE jobs ADD COLUMN years_min REAL;
ALTER TABLE jobs ADD COLUMN sponsor INTEGER;
ALTER TABLE jobs ADD COLUMN dedup_key TEXT NOT NULL DEFAULT '';
ALTER TABLE jobs ADD COLUMN dup_of TEXT;
ALTER TABLE jobs ADD COLUMN dup_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE jobs ADD COLUMN detail INTEGER NOT NULL DEFAULT 1;
ALTER TABLE jobs ADD COLUMN score_key TEXT;
ALTER TABLE jobs ADD COLUMN reject TEXT;
ALTER TABLE jobs ADD COLUMN final_score REAL NOT NULL DEFAULT 0;
ALTER TABLE jobs ADD COLUMN shortlist INTEGER;

CREATE INDEX IF NOT EXISTS jobs_dedup ON jobs (dedup_key);
CREATE INDEX IF NOT EXISTS jobs_shortlist ON jobs (shortlist) WHERE shortlist IS NOT NULL;
CREATE INDEX IF NOT EXISTS jobs_final ON jobs (closed, excluded, state, final_score DESC);
CREATE INDEX IF NOT EXISTS jobs_detail ON jobs (detail) WHERE detail = 0;

ALTER TABLE scans ADD COLUMN ai_calls INTEGER NOT NULL DEFAULT 0;
ALTER TABLE scans ADD COLUMN ai_jobs INTEGER NOT NULL DEFAULT 0;
ALTER TABLE scans ADD COLUMN duplicates INTEGER NOT NULL DEFAULT 0;
ALTER TABLE scans ADD COLUMN shortlisted INTEGER NOT NULL DEFAULT 0;

-- Facts are recomputed by the new pipeline on the next scan.
UPDATE jobs SET score_key = NULL, ai_hash = NULL;
ALTER TABLE jobs ADD COLUMN ai_reject TEXT;
-- Large employers on Workday (searched by your target roles, not downloaded in full).
INSERT OR IGNORE INTO companies (name, ats, slug) VALUES
  ('NVIDIA', 'workday', 'nvidia.wd5.myworkdayjobs.com|nvidia|NVIDIAExternalCareerSite'),
  ('Salesforce', 'workday', 'salesforce.wd12.myworkdayjobs.com|salesforce|External_Career_Site'),
  ('Adobe', 'workday', 'adobe.wd5.myworkdayjobs.com|adobe|external_experienced'),
  ('Intel', 'workday', 'intel.wd1.myworkdayjobs.com|intel|External'),
  ('Workday', 'workday', 'workday.wd5.myworkdayjobs.com|workday|Workday'),
  ('Capital One', 'workday', 'capitalone.wd12.myworkdayjobs.com|capitalone|Capital_One'),
  ('PayPal', 'workday', 'paypal.wd1.myworkdayjobs.com|paypal|jobs');
