#!/bin/zsh
# Career Agent search report: why jobs pass or fail the search. Reads the database read-only; writes search-diag.txt
# here. Nothing is sent anywhere.
cd "$(dirname "$0")"
/usr/bin/env python3 - > search-diag.txt 2>&1 <<'PY'
import sqlite3, os, json, collections, datetime
db = os.path.expanduser("~/Library/Application Support/com.careeragent.desktop/career-agent.db")
c = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
c.row_factory = sqlite3.Row
q = lambda s, *a: c.execute(s, a).fetchall()
def sec(t): print("\n==== " + t)

sec("PROFILE")
row = q("select data from profile where id=1")
p = json.loads(row[0]["data"]) if row else {}
for k in ["headline", "location", "yearsExperience", "years_experience"]:
    if k in p: print(k, ":", p[k])
print("skills:", len(p.get("skills", [])), p.get("skills", [])[:40])
for e in p.get("experience", [])[:6]: print("exp:", e.get("title"), "@", e.get("company"), e.get("start"), "-", e.get("end"))
for e in p.get("education", [])[:3]: print("edu:", e.get("degree"), e.get("field"), "@", e.get("school"), e.get("end"))

sec("SEARCH PREFERENCES")
s = q("select value from settings where key='settings'")
st = json.loads(s[0]["value"]) if s else {}
print(json.dumps(st.get("prefs", {}), indent=1)[:4000])

sec("COMPANIES")
for r in q("select ats, enabled, status, count(*) n from companies group by ats, enabled, status order by n desc"): print(dict(r))
print("failing:", q("select count(*) from companies where fail_count>0")[0][0] if "fail_count" in [x[1] for x in q("pragma table_info(companies)")] else "n/a")

sec("JOBS")
print("total", q("select count(*) from jobs")[0][0], "open", q("select count(*) from jobs where closed=0")[0][0], "open non-dup", q("select count(*) from jobs where closed=0 and dup_of is null")[0][0])
for r in q("select source, count(*) n from jobs where closed=0 group by source order by n desc"): print("source", dict(r))
now = datetime.datetime.now(datetime.timezone.utc)
ages = collections.Counter()
for r in q("select coalesce(posted_at, first_seen) d from jobs where closed=0 and dup_of is null"):
    try:
        d = datetime.datetime.fromisoformat(str(r["d"]).replace("Z", "+00:00"))
        if d.tzinfo is None: d = d.replace(tzinfo=datetime.timezone.utc)
        a = (now - d).days
        ages["<=1d" if a <= 1 else "<=7d" if a <= 7 else "<=30d" if a <= 30 else ">30d"] += 1
    except Exception: ages["?"] += 1
print("age", dict(ages))
print("levels", dict(collections.Counter(r["level"] for r in q("select level from jobs where closed=0 and dup_of is null"))))

sec("WHY JOBS ARE REJECTED (open, non-duplicate)")
for r in q("select coalesce(reject,'(none: passed rules)') r, count(*) n from jobs where closed=0 and dup_of is null group by 1 order by n desc limit 30"): print(f"{r['n']:6}  {r['r']}")
sec("AI REJECTIONS")
for r in q("select ai_reject r, count(*) n from jobs where closed=0 and ai_reject is not null group by 1 order by n desc limit 15"): print(f"{r['n']:6}  {r['r']}")

sec("SCORES")
print("shortlisted", q("select count(*) from jobs where shortlist is not null and closed=0")[0][0])
print("ai scored", q("select count(*) from jobs where ai_score is not null and closed=0")[0][0])
for lo, hi in [(80,101),(70,80),(60,70),(50,60),(40,50),(0,40)]:
    print(f"final {lo}-{hi}:", q("select count(*) from jobs where closed=0 and dup_of is null and reject is null and final_score>=? and final_score<?", lo, hi)[0][0])

sec("TOP SHORTLIST")
for r in q("select title, company, location, level, years_min, sponsor, round(final_score) f, ai_score a, local_score l from jobs where closed=0 and shortlist is not null order by shortlist limit 40"):
    print(f"{r['f']!s:>4} ai={r['a']!s:>5} loc={r['l']!s:>5} | {r['title']} | {r['company']} | {r['location']} | {r['level']} | yrs={r['years_min']} | spons={r['sponsor']}")

sec("PASSED RULES BUT NOT SHORTLISTED (best 30)")
for r in q("select title, company, location, level, round(final_score) f, ai_score a from jobs where closed=0 and dup_of is null and reject is null and shortlist is null order by final_score desc limit 30"):
    print(f"{r['f']!s:>4} ai={r['a']!s:>5} | {r['title']} | {r['company']} | {r['location']} | {r['level']}")

sec("TITLES THAT LOOK RIGHT BUT WERE REJECTED (sample by reason)")
words = ["software engineer", "software developer", "backend", "full stack", "fullstack", "frontend", "machine learning", "ml engineer", "ai engineer", "data engineer", "new grad", "early career", "entry"]
like = " or ".join(["lower(title) like ?"] * len(words))
by = collections.defaultdict(list)
for r in q(f"select title, company, location, level, years_min, reject from jobs where closed=0 and dup_of is null and reject is not null and ({like})", *[f"%{w}%" for w in words]):
    by[r["reject"]].append(f"{r['title']} | {r['company']} | {r['location']} | {r['level']} | yrs={r['years_min']}")
for k, v in sorted(by.items(), key=lambda x: -len(x[1]))[:12]:
    print(f"\n-- {len(v)} rejected: {k}")
    for x in v[:6]: print("   ", x)

sec("TITLE FAMILIES (open, non-dup)")
for w in words:
    n = q("select count(*) from jobs where closed=0 and dup_of is null and lower(title) like ?", f"%{w}%")[0][0]
    ok = q("select count(*) from jobs where closed=0 and dup_of is null and reject is null and lower(title) like ?", f"%{w}%")[0][0]
    print(f"{w:20} total {n:5}  pass rules {ok:5}")

sec("RECENT SEARCHES")
cols = [x[1] for x in q("pragma table_info(scans)")]
for r in q("select * from scans order by rowid desc limit 5"): print({k: r[k] for k in cols if k not in ("log",)})
PY
echo "done: $(pwd)/search-diag.txt"
