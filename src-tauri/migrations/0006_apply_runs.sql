-- Draft applications that Career Agent is filling across an employer's multi-page form. A run is a draft, never an
-- application: only the user's own confirmation after pressing the employer's Submit adds an Applied event.
CREATE TABLE IF NOT EXISTS apply_runs (
  id TEXT PRIMARY KEY,
  job_id TEXT NOT NULL,
  employer TEXT NOT NULL,
  origin TEXT NOT NULL,
  tenant TEXT NOT NULL,
  posting_ref TEXT NOT NULL DEFAULT '',
  entry_url TEXT NOT NULL,
  last_url TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL,
  attention TEXT NOT NULL DEFAULT '',
  step_no INTEGER NOT NULL DEFAULT 0,
  step_key TEXT NOT NULL DEFAULT '',
  step_title TEXT NOT NULL DEFAULT '',
  pending TEXT,
  continues INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  finished_at TEXT
);
CREATE INDEX IF NOT EXISTS apply_runs_job ON apply_runs (job_id, updated_at DESC);
CREATE TABLE IF NOT EXISTS apply_steps (
  run_id TEXT NOT NULL,
  step_key TEXT NOT NULL,
  step_no INTEGER NOT NULL,
  title TEXT NOT NULL,
  url TEXT NOT NULL,
  filled INTEGER NOT NULL DEFAULT 0,
  kept INTEGER NOT NULL DEFAULT 0,
  verified_at TEXT NOT NULL,
  PRIMARY KEY (run_id, step_key)
);
CREATE TABLE IF NOT EXISTS apply_events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  run_id TEXT NOT NULL,
  at TEXT NOT NULL,
  kind TEXT NOT NULL,
  detail TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS apply_events_run ON apply_events (run_id, id);
