"""A test browser for Career Agent's apply coordinator.

The Rust tests start this process and send one JSON request per line on stdin; it answers one JSON line on stdout.
It keeps a persistent profile directory, so "restart" behaves like quitting and reopening the app's browser:
persistent cookies survive, session cookies don't. User actions (clicks, typing) are separate ops so a test can play
the person at the keyboard.
"""
import json
import sys

from playwright.sync_api import sync_playwright

pw = sync_playwright().start()
ctx = None
page = None
profile = None


def launch():
    global ctx, page
    ctx = pw.chromium.launch_persistent_context(profile, headless=True, viewport={"width": 1100, "height": 900})
    page = ctx.pages[0] if ctx.pages else ctx.new_page()


def handle(req):
    global profile, ctx, page
    op = req["op"]
    if op == "launch":
        profile = req["profile"]
        launch()
        return None
    if op == "restart":
        url = page.url
        ctx.close()
        launch()
        if req.get("reopen", True) and url.startswith("http"):
            page.goto(url, wait_until="commit")
        return page.url
    if op == "eval":
        return page.evaluate(req["js"])
    if op == "goto":
        page.goto(req["url"], wait_until="commit")
        return None
    if op == "url":
        return page.url
    if op == "user_click":
        page.click(req["selector"], timeout=5000)
        return None
    if op == "user_fill":
        page.fill(req["selector"], req["value"], timeout=5000)
        return None
    if op == "user_check":
        page.check(req["selector"], timeout=5000)
        return None
    if op == "wait_load":
        page.wait_for_load_state("load", timeout=req.get("ms", 10000))
        return page.url
    if op == "cookies":
        return ctx.cookies()
    if op == "screenshot":
        page.screenshot(path=req["path"], full_page=True)
        return None
    if op == "close":
        ctx.close()
        return None
    raise ValueError("unknown op " + op)


for line in sys.stdin:
    req = json.loads(line)
    try:
        out = {"id": req.get("id"), "ok": True, "value": handle(req)}
    except Exception as e:  # navigation mid-evaluate, missing element, ...
        out = {"id": req.get("id"), "ok": False, "error": str(e).splitlines()[0][:300]}
    sys.stdout.write(json.dumps(out) + "\n")
    sys.stdout.flush()
    if req.get("op") == "close":
        break
pw.stop()
