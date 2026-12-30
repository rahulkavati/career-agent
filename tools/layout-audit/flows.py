"""Functional and layout regression checks for the Career Agent browser preview.

Each check prints PASS/FAIL with the measured values; results also go to <out>/flows.json.
    python3 tools/layout-audit/flows.py http://localhost:5199 out_dir
"""
import json, os, sys
from playwright.sync_api import sync_playwright

BASE = sys.argv[1] if len(sys.argv) > 1 else "http://localhost:5199"
OUT = sys.argv[2] if len(sys.argv) > 2 else "/tmp/flows"
os.makedirs(OUT, exist_ok=True)
results = []


def check(name, ok, **data):
    results.append({"check": name, "pass": bool(ok), **data})
    print(f"{'PASS' if ok else 'FAIL'}  {name}  {json.dumps(data)}")


def app(b, w=1024, h=680, query="demo=app"):
    ctx = b.new_context(viewport={"width": w, "height": h})
    page = ctx.new_page()
    errs = []
    page.on("pageerror", lambda e: errs.append(str(e)))
    page.goto(f"{BASE}/?{query}")
    page.wait_for_selector("nav.side, .setup", timeout=15000)
    page.wait_for_timeout(500)
    return ctx, page, errs


def nav(page, label):
    page.locator(f"nav.side button.nav:has-text('{label}')").last.click()
    page.wait_for_timeout(400)


MAIN = "document.querySelector('main.main')"


def run():
    with sync_playwright() as p:
        b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox"])

        # 1. Settings: a new section opens at its top.
        for w, h in [(1024, 680), (1280, 820)]:
            ctx, page, errs = app(b, w, h)
            nav(page, "Settings")
            page.locator("nav[aria-label='Settings sections'] button:has-text('Auto-apply')").click(); page.wait_for_timeout(300)
            before = page.evaluate(f"(() => {{ const m = {MAIN}; m.scrollTop = m.scrollHeight; return m.scrollTop; }})()")
            page.locator("nav[aria-label='Settings sections'] button:has-text('AI provider')").click(); page.wait_for_timeout(300)
            after = page.evaluate(f"{MAIN}.scrollTop")
            check(f"settings section opens at top {w}x{h}", after == 0 and before > 0, scrolledBefore=before, scrollTopAfter=after)
            for sec in ["Search", "Data and privacy", "Appearance"]:
                page.evaluate(f"{MAIN}.scrollTop = 9999"); page.locator(f"nav[aria-label='Settings sections'] button:has-text('{sec}')").click(); page.wait_for_timeout(200)
                st = page.evaluate(f"{MAIN}.scrollTop")
                check(f"settings '{sec}' opens at top {w}x{h}", st == 0, scrollTop=st)
            check(f"no runtime errors settings {w}x{h}", not errs, errors=errs[:3])
            ctx.close()

        # 2. Profile tabs keep their own place; Application answers is bounded.
        ctx, page, errs = app(b)
        nav(page, "Profile")
        page.evaluate(f"{MAIN}.scrollTop = 300"); kept = page.evaluate(f"{MAIN}.scrollTop")
        page.locator("[role=tab]:has-text('Application answers')").click(); page.wait_for_timeout(400)
        ans_top = page.evaluate(f"{MAIN}.scrollTop")
        extra = page.evaluate(f"{MAIN}.scrollHeight - {MAIN}.clientHeight")
        check("profile: answers tab opens at top", ans_top == 0, scrollTop=ans_top)
        check("profile: answers extra scroll under 700 at 1024x680 (was 1322)", extra < 700, extraY=extra)
        page.locator("[role=tab]:has-text('Profile')").first.click(); page.wait_for_timeout(400)
        back = page.evaluate(f"{MAIN}.scrollTop")
        check("profile: returning to Profile tab restores its position", abs(back - kept) <= 2, saved=kept, restored=back)
        # A folded answers section opens when it has a required question left.
        page.locator("[role=tab]:has-text('Application answers')").click(); page.wait_for_timeout(400)
        missing_open = page.evaluate("(() => { const s = [...document.querySelectorAll('.answers-sec')].find(s => s.querySelector('[data-missing]')); return !s || s.classList.contains('open'); })()")
        flagged = page.evaluate("[...document.querySelectorAll('.answers-sec:not(.open)')].filter(s => s.querySelector('[data-missing]')).every(s => /left/.test(s.querySelector('.fold-summary')?.textContent || ''))")
        check("answers: first section with a required question left is open; folded ones say what is left", missing_open and flagged)
        # Collapsible reveals an invalid field and focuses it.
        rev = page.evaluate("""(() => { const s = document.querySelector('.answers-sec:not(.open)'); if (!s) return 'none-closed';
            const inp = document.createElement('input'); inp.required = true; s.querySelector('.fold-body').appendChild(inp); inp.checkValidity();
            return new Promise(r => setTimeout(() => r({ open: s.classList.contains('open'), focused: document.activeElement === inp }), 120)); })()""")
        check("collapsible: invalid field opens its section and gets focus", rev == "none-closed" or (rev["open"] and rev["focused"]), result=rev)
        ctx.close()

        # 3. Jobs at minimum size: details and filters are drawers, results keep their size and position.
        ctx, page, errs = app(b)
        nav(page, "Jobs")
        res = ".jobs-root > .stack > .pane"
        size0 = page.evaluate(f"(() => {{ const r = document.querySelector('{res}'); return [r.clientWidth, r.clientHeight]; }})()")
        page.evaluate(f"document.querySelector('{res}').scrollTop = 120"); page.wait_for_timeout(100)
        page.locator(".jcard, .jrow").nth(1).focus(); page.wait_for_timeout(100)
        st0 = page.evaluate(f"document.querySelector('{res}').scrollTop")
        page.keyboard.press("Enter"); page.wait_for_timeout(400)
        size1 = page.evaluate(f"(() => {{ const r = document.querySelector('{res}'); return [r.clientWidth, r.clientHeight]; }})()")
        overlay = page.evaluate("!!document.querySelector('.drawer.overlay')")
        check("jobs: details open as a drawer at 1024x680 (results not squeezed)", overlay and size1 == size0, before=size0, withDetails=size1)
        page.keyboard.press("Escape"); page.wait_for_timeout(300)
        st1 = page.evaluate(f"document.querySelector('{res}').scrollTop")
        foc = page.evaluate("document.activeElement && document.activeElement.id")
        check("jobs: closing details keeps results position and returns focus", st1 == st0 and (foc or "").startswith("job-"), scrollBefore=st0, scrollAfter=st1, focus=foc)
        page.locator("button.fbtn").click(); page.wait_for_timeout(300)
        rail = page.evaluate("(() => { const r = document.querySelector('.rail'); return r ? { overlay: r.classList.contains('overlay'), extra: r.scrollHeight - r.clientHeight } : null; })()")
        check("jobs: filters open as a drawer at 1024x680", rail and rail["overlay"], rail=rail)
        check("jobs: filter panel scroll reduced (was 1041)", rail and rail["extra"] < 700, rail=rail)
        page.keyboard.press("Escape"); page.wait_for_timeout(200)
        check("jobs: Escape closes the filter drawer", page.evaluate("!document.querySelector('.rail')"))
        # Search behaves like the native FTS search.
        def search(q):
            page.fill("#job-search", q); page.wait_for_timeout(600)
            return page.evaluate("document.querySelectorAll('.jcard, .jrow').length")
        n_all = search("")
        n_z = search("zzzz")
        empty_msg = page.evaluate("document.body.innerText.includes('No matches') || document.body.innerText.includes('No jobs match')")
        n_case = search("FRONTEND")
        n_part = search("fronten")
        n_two = search("frontend northbeam")
        page.fill("#job-search", "z"); page.fill("#job-search", "zz"); page.fill("#job-search", "front"); page.wait_for_timeout(700)
        n_rapid = page.evaluate("document.querySelectorAll('.jcard, .jrow').length")
        n_clear = search("")
        check("search: unmatched term shows no jobs and an empty state", n_z == 0 and empty_msg, all=n_all, zzzz=n_z)
        check("search: case-insensitive and partial words", n_case > 0 and n_part == n_case, FRONTEND=n_case, fronten=n_part)
        check("search: every word must match", 0 < n_two <= n_case, two_words=n_two)
        check("search: rapid typing ends on the last query", n_rapid == search("front"), rapid=n_rapid)
        check("search: clearing brings every job back", n_clear == n_all, cleared=n_clear, all=n_all)
        check("no runtime errors jobs", not errs, errors=errs[:3])
        ctx.close()

        # 4. Companies: Watch reachable by keyboard at every size.
        for w, h in [(1024, 680), (1100, 720), (1280, 820), (1920, 1080)]:
            ctx, page, errs = app(b, w, h)
            nav(page, "Companies")
            sw = page.locator("[role=switch][aria-label^='Watch']").first
            box = sw.bounding_box()
            main_box = page.evaluate(f"(() => {{ const r = {MAIN}.getBoundingClientRect(); return [r.left, r.right]; }})()")
            visible = box and box["x"] >= main_box[0] and box["x"] + box["width"] <= main_box[1]
            label = sw.get_attribute("aria-label")
            sw.focus(); before = sw.get_attribute("aria-checked"); page.keyboard.press("Space"); page.wait_for_timeout(300)
            # Turning one off moves it from Watching to Paused.
            page.locator("button.fchip:has-text('Paused')").click(); page.wait_for_timeout(200)
            after = page.locator(f"[role=switch][aria-label='{label}']").get_attribute("aria-checked") if page.locator(f"[role=switch][aria-label='{label}']").count() else "missing"
            check(f"companies: Watch visible and operable by keyboard {w}x{h}", visible and after != before, box=box and [round(box['x']), round(box['width'])], main=main_box, toggled=[before, after])
            if w == 1024:
                page.locator("button.co-add-btn").click(); page.wait_for_timeout(300)
                in_dialog = page.evaluate("!!document.activeElement.closest('[role=dialog]')")
                page.keyboard.press("Escape"); page.wait_for_timeout(300)
                back = page.evaluate("document.activeElement.classList.contains('co-add-btn')")
                check("companies: add sheet takes focus and gives it back on close", in_dialog and back, inDialog=in_dialog, focusBack=back)
            ctx.close()

        # 5. Applications: board reachable, details restore focus.
        for w, h in [(1024, 680), (1280, 820)]:
            ctx, page, errs = app(b, w, h)
            nav(page, "Applications")
            top = page.evaluate("Math.round(document.querySelector('.tk-board').getBoundingClientRect().top)")
            hgt = page.evaluate("Math.round(document.querySelector('.tk-board').getBoundingClientRect().height)")
            check(f"applications: board starts higher and gets height {w}x{h}", top < 460 if w == 1024 else top < 420, boardTop=top, boardHeight=hgt)
            if page.locator(".tk-nav.r").count():
                page.locator(".tk-nav.r").click(); page.wait_for_timeout(600)
                sl = page.evaluate("document.querySelector('.tk-board').scrollLeft")
                check(f"applications: next-stage button scrolls the board {w}x{h}", sl > 0, scrollLeft=sl)
            card = page.locator(".tk-card").first
            card.focus(); page.keyboard.press("Enter"); page.wait_for_timeout(400)
            opened = page.evaluate("!!document.querySelector('.tk-drawer')")
            page.keyboard.press("Escape"); page.wait_for_timeout(300)
            back = page.evaluate("document.activeElement && document.activeElement.classList.contains('tk-card')")
            check(f"applications: details open from keyboard and return focus {w}x{h}", opened and back)
            ctx.close()

        # 5b. Large histories (?big=1): the board stays bounded and scrolls inside its columns; long names don't widen it.
        ctx, page, errs = app(b, 1024, 680, "demo=app&big=1")
        nav(page, "Applications")
        r = page.evaluate(f"(() => {{ const m = {MAIN}; const cols = [...document.querySelectorAll('.tk-col-body')]; return {{ pageExtra: m.scrollHeight - m.clientHeight, colScroll: Math.max(...cols.map(c => c.scrollHeight - c.clientHeight)), pageX: m.scrollWidth - m.clientWidth }}; }})()")
        check("applications (248 records): page stays put, columns scroll", r["pageExtra"] < 60 and r["colScroll"] > 1000 and r["pageX"] == 0, **r)
        page.locator("[role=radio]:has-text('List')").click(); page.wait_for_timeout(300)
        r = page.evaluate(f"(() => {{ const m = {MAIN}; const l = document.querySelector('.tk-list'); return {{ pageExtra: m.scrollHeight - m.clientHeight, listScroll: l.scrollHeight - l.clientHeight }}; }})()")
        check("applications list view (248 records): list scrolls, page stays put", r["pageExtra"] < 60 and r["listScroll"] > 1000, **r)
        page.locator("[role=radio]:has-text('Board')").click()
        nav(page, "Companies")
        page.evaluate(f"{MAIN}.scrollTop = 3000"); page.wait_for_timeout(200)
        t = page.evaluate(f"(() => {{ const t = document.querySelector('.co-toolbar').getBoundingClientRect(), m = {MAIN}.getBoundingClientRect(); return Math.round(t.top - m.top); }})()")
        check("companies (300 records): search and filters stay in view while scrolling", 0 <= t <= 2, toolbarOffset=t)
        check("no runtime errors with large data", not errs, errors=errs[:3])
        ctx.close()

        # 6. Small overflows: First scan step and the simulated auto-apply form.
        ctx, page, errs = app(b, 1024, 680, "demo=setup&step=scan")
        page.wait_for_timeout(800)
        ov = page.evaluate("""[...document.querySelectorAll('.setup *, .setup')].filter(e => { const s = getComputedStyle(e).overflowY; return (s === 'auto' || s === 'scroll') && e.clientHeight > 50; })
            .map(e => ({ c: String(e.className).slice(0, 30), extra: e.scrollHeight - e.clientHeight }))""")
        small = [o for o in ov if 0 < o["extra"] <= 20]
        check("setup First scan: no small accidental overflow", not small, scrollers=ov)
        ctx.close()

        b.close()
    json.dump(results, open(f"{OUT}/flows.json", "w"), indent=1)
    print(f"\n{sum(r['pass'] for r in results)}/{len(results)} passed")


if __name__ == "__main__":
    run()
