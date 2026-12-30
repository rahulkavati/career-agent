-- Job search matches the start of words, as people type them. The porter stemmer indexed "engineer" as "engin", so a
-- partly typed "enginee" found almost nothing while "engineer" and "engin" found everything. Plain unicode61 keeps
-- whole words, so every prefix of a word finds it; diacritics are ignored ("resume" finds "résumé").
DROP TABLE IF EXISTS jobs_fts;
CREATE VIRTUAL TABLE jobs_fts USING fts5(job_id UNINDEXED, title, company, description, tokenize = 'unicode61 remove_diacritics 2');
INSERT INTO jobs_fts (job_id, title, company, description) SELECT id, title, company, COALESCE(description, '') FROM jobs;
