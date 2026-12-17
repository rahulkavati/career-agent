#!/bin/zsh
# Writes counts (no personal data) about Career Agent's database to diag.txt.
cd "$(dirname "$0")"
/usr/bin/env python3 - > diag.txt 2>&1 <<'PY'
import sqlite3, os
db = os.path.expanduser("~/Library/Application Support/com.careeragent.desktop/career-agent.db")
c = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
q = lambda s, *a: c.execute(s, a).fetchall()
print("sqlite", sqlite3.sqlite_version)
print("jobs", q("select count(*) from jobs"))
print("fts rows", q("select count(*) from jobs_fts"))
print("fts python", q("select count(*) from jobs_fts where jobs_fts match 'python'"))
print("fts python prefix", q("select count(*) from jobs_fts where jobs_fts match ?", '"python"*'))
print("matched", q("select count(*) from jobs where state='new' and excluded=0 and closed=0 and coalesce(ai_score,local_score)>=50"))
print("matched+python", q("select count(*) from jobs where state='new' and excluded=0 and closed=0 and coalesce(ai_score,local_score)>=50 and id in (select job_id from jobs_fts where jobs_fts match ?)", '"python"*'))
print("matched with python desc", q("select count(*) from jobs where state='new' and excluded=0 and closed=0 and coalesce(ai_score,local_score)>=50 and description like '%python%'"))
print("fts sample", q("select job_id, typeof(job_id) from jobs_fts limit 2"))
print("jobs not in fts", q("select count(*) from jobs where id not in (select job_id from jobs_fts)"))
PY
