-- What a job looked like before it was marked Applied, so a mistaken "I submitted it" can be undone exactly.
CREATE TABLE IF NOT EXISTS applied_undo (
  job_id TEXT PRIMARY KEY,
  app_id TEXT NOT NULL,
  prev_job_state TEXT NOT NULL,
  prev_app_status TEXT,
  run_id TEXT,
  at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS app_events_kind_at ON app_events (kind, at);
