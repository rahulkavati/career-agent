-- Application tracker: a timeline of events per application, and the job emails read from Gmail.
ALTER TABLE applications ADD COLUMN stage_at TEXT;
ALTER TABLE applications ADD COLUMN source TEXT NOT NULL DEFAULT 'app';

CREATE TABLE IF NOT EXISTS app_events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  application_id TEXT NOT NULL,
  at TEXT NOT NULL,
  kind TEXT NOT NULL,
  title TEXT NOT NULL,
  detail TEXT NOT NULL DEFAULT '',
  email_id TEXT,
  source TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS app_events_app ON app_events (application_id, at);

-- state: auto (understood by the rules), held (waiting for the user), ai (understood by the AI after the user asked),
-- user (the user decided), ignored (not about an application).
CREATE TABLE IF NOT EXISTS emails (
  id TEXT PRIMARY KEY,
  thread_id TEXT NOT NULL DEFAULT '',
  from_name TEXT NOT NULL DEFAULT '',
  from_addr TEXT NOT NULL DEFAULT '',
  subject TEXT NOT NULL DEFAULT '',
  snippet TEXT NOT NULL DEFAULT '',
  body TEXT NOT NULL DEFAULT '',
  received_at TEXT NOT NULL,
  kind TEXT,
  confidence REAL NOT NULL DEFAULT 0,
  company TEXT,
  role TEXT,
  application_id TEXT,
  state TEXT NOT NULL,
  ai_note TEXT
);
CREATE INDEX IF NOT EXISTS emails_state ON emails (state, received_at);

UPDATE applications SET stage_at = updated_at WHERE stage_at IS NULL;
INSERT INTO app_events (application_id, at, kind, title, detail, source)
  SELECT id, created_at, 'applied', 'Applied', '', 'app' FROM applications;
UPDATE applications SET status = 'interviewing' WHERE status = 'interview';
