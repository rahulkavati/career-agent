-- Answers the AI gave to employer-independent application questions, reused instead of asking again.
CREATE TABLE IF NOT EXISTS ai_answers (
  qkey TEXT PRIMARY KEY,
  question TEXT NOT NULL,
  value TEXT NOT NULL,
  at TEXT NOT NULL
);
