-- Role names seen in real postings, for suggestions while typing a role.
CREATE TABLE IF NOT EXISTS role_catalog (
  key TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  postings INTEGER NOT NULL DEFAULT 0
);
