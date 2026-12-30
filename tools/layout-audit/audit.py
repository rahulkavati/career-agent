"""Layout audit for the Career Agent browser preview (?demo=app).

For every viewport and screen it records how much the screen's scroll owner overflows, any element whose content is
clipped sideways (scrollWidth > clientWidth with overflow hidden/auto), interactive controls that sit outside their
clipping ancestor, and a few flow-specific checks. Usage:
    python3 tools/layout-audit/audit.py http://localhost:5199 out_dir [--shots]
"""
import json, sys, os
from playwright.sync_api import sync_playwright

BASE = sys.argv[1] if len(sys.argv) > 1 else "http://localhost:5199"
OUT = sys.argv[2] if len(sys.argv) > 2 else "/tmp/audit"
SHOTS = "--shots" in sys.argv
os.makedirs(OUT, exist_ok=True)

VIEWPORTS = [(1024, 680), (1100, 720), (1101, 720), (1280, 820), (1366, 768), (1440, 900), (1920, 1080)]
SCREENS = ["Today", "Jobs", "Applications", "Profile & resumes", "Preferences", "Companies", "Settings"]
if os.environ.get("ONLY"): SCREENS = [x for x in SCREENS if x.split()[0].lower() in os.environ["ONLY"].lower().split(",")]
if os.environ.get("VP"): VIEWPORTS = [tuple(map(int, v.split("x"))) for v in os.environ["VP"].split(",")]

MEASURE = r"""
() => {
  const main = document.querySelector('main.main');
  const r = (el) => el ? { ch: el.clientHeight, sh: el.scrollHeight, cw: el.clientWidth, sw: el.scrollWidth } : null;
  // The element that actually scrolls the screen vertically: main, or its tallest scrolling descendant.
  const scrollers = [...document.querySelectorAll('main.main, main.main *')].filter((el) => {
    const cs = getComputedStyle(el);
    return /(auto|scroll)/.test(cs.overflowY) && el.scrollHeight > el.clientHeight + 1 && el.clientHeight > 80;
  }).map((el) => ({ sel: el.className && typeof el.className === 'string' ? el.className.split(' ').slice(0, 2).join('.') : el.tagName, ...r(el), extra: el.scrollHeight - el.clientHeight }));
  // Sideways clipping: content wider than its box where the box hides or scrolls it.
  const clipped = [...document.querySelectorAll('main.main *')].filter((el) => {
    if (el.scrollWidth <= el.clientWidth + 1 || el.clientWidth === 0) return false;
    const cs = getComputedStyle(el);
    if (cs.overflowX === 'visible') return false;
    if (el.matches('input, textarea, select, .ellipsis, [class*=ellipsis]') || cs.textOverflow === 'ellipsis' || cs.webkitLineClamp !== 'none') return false;
    return true;
  }).map((el) => ({ sel: (typeof el.className === 'string' && el.className) ? '.' + el.className.split(' ').slice(0, 2).join('.') : el.tagName, cw: el.clientWidth, sw: el.scrollWidth, ox: getComputedStyle(el).overflowX }));
  // Interactive controls that cannot be seen inside their clipping ancestors (sideways), even after scrolling.
  const hidden = [];
  for (const c of document.querySelectorAll('main.main button, main.main input, main.main select, main.main textarea, main.main [role=switch], main.main a[href]')) {
    const b = c.getBoundingClientRect();
    if (b.width === 0 && b.height === 0) continue;
    let p = c.parentElement;
    while (p && p !== document.body) {
      const cs = getComputedStyle(p);
      if (cs.overflowX === 'hidden' || cs.overflowX === 'clip') {
        const pb = p.getBoundingClientRect();
        if (b.left >= pb.right - 1 || b.right > pb.right + 2) { hidden.push({ ctl: (c.getAttribute('aria-label') || c.textContent || c.tagName).trim().slice(0, 40), right: Math.round(b.right), clipRight: Math.round(pb.right) }); break; }
      }
      p = p.parentElement;
    }
  }
  const doc = { ch: document.documentElement.clientHeight, sh: document.documentElement.scrollHeight, cw: document.documentElement.clientWidth, sw: document.documentElement.scrollWidth };
  return { main: r(main), scrollers, clipped: clipped.slice(0, 12), hidden: hidden.slice(0, 12), doc };
}
"""


def go(page, label):
    page.locator(f"nav.side button.nav:has-text('{label}')").first.click()
    page.wait_for_timeout(450)


def run():
    res = {}
    with sync_playwright() as p:
        b = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox"])
        for (w, h) in VIEWPORTS:
            ctx = b.new_context(viewport={"width": w, "height": h})
            page = ctx.new_page()
            errors = []
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.goto(f"{BASE}/?demo=app{os.environ.get('Q', '')}")
            page.wait_for_selector("nav.side", timeout=15000)
            page.wait_for_timeout(600)
            var = os.environ.get("VARIANT", "")
            if "collapsed" in var: page.locator(".side-toggle").click(); page.wait_for_timeout(300)
            if "dark" in var: page.evaluate("document.documentElement.dataset.theme = 'dark'")
            if "zoom" in var: page.evaluate("document.documentElement.style.zoom = '1.25'"); page.wait_for_timeout(300)
            key = f"{w}x{h}"
            res[key] = {}
            for s in SCREENS:
                if s == "Settings":
                    page.locator("nav.side button.nav:has-text('Settings')").last.click(); page.wait_for_timeout(450)
                else:
                    go(page, s)
                m = page.evaluate(MEASURE)
                res[key][s] = m
                if SHOTS and (key in ("1024x680", "1280x820") or os.environ.get("VP")):
                    page.screenshot(path=f"{OUT}/{key}-{s.split()[0].lower()}.png")
            res[key]["_errors"] = errors
            ctx.close()
        b.close()
    json.dump(res, open(f"{OUT}/audit.json", "w"), indent=1)
    for k, v in res.items():
        print(f"== {k}")
        for s, m in v.items():
            if s.startswith("_"):
                if m: print("  errors:", m[:3])
                continue
            main = m["main"] or {}
            top = max(m["scrollers"], key=lambda x: x["extra"], default=None)
            print(f"  {s:18} main extraY={main.get('sh',0)-main.get('ch',0):5} extraX={main.get('sw',0)-main.get('cw',0):4}"
                  f" | biggest scroller {top['sel'] if top else '-'} +{top['extra'] if top else 0}"
                  f" | clippedX {[(c['sel'], c['sw']-c['cw']) for c in m['clipped'][:4]]} | unreachable {[(c['ctl']) for c in m['hidden'][:4]]}")


if __name__ == "__main__":
    run()
