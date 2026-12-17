-- Companies found automatically (in Hacker News hiring posts and job links) that wait for the user's decision.
CREATE TABLE IF NOT EXISTS discovered (
  ats TEXT NOT NULL,
  slug TEXT NOT NULL,
  name TEXT NOT NULL,
  source TEXT NOT NULL,
  note TEXT NOT NULL DEFAULT '',
  jobs INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT 'new',
  first_seen TEXT NOT NULL,
  PRIMARY KEY (ats, slug)
);
-- Hacker News sources, watched like companies.
INSERT OR IGNORE INTO companies (name, ats, slug) VALUES ('Hacker News: Who is hiring', 'hn', 'whoishiring');
INSERT OR IGNORE INTO companies (name, ats, slug) VALUES ('Hacker News: YC startup jobs', 'hn', 'jobs');
