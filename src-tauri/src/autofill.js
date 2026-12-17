function (D) {
  // Runs inside the job site's page. Fills one field at a time where the user can watch, never submits,
  // and keeps its progress in window.__ca so the app can show it live. Returns at once.
  if (window.__ca && window.__ca.state === "running") return "busy";
  const ASK = "ask me each time";
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const norm = (s) => (s || "").toLowerCase().replace(/[\s ]+/g, " ").replace(/[*:?]/g, "").replace(/\(required\)|\(optional\)/g, "").trim();
  const textOf = (n) => (n ? (n.innerText || n.textContent || "") : "").replace(/\s+/g, " ").trim();
  const shown = (el) => {
    if (!el || !el.getBoundingClientRect) return false;
    const r = el.getBoundingClientRect();
    const cs = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && cs.visibility !== "hidden" && cs.display !== "none";
  };

  // ---------- labels ----------
  function ownLabel(el) {
    const ids = (el.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean);
    let t = ids.map((id) => textOf(document.getElementById(id))).join(" ");
    if (!t && el.id) t = textOf(document.querySelector(`label[for="${CSS.escape(el.id)}"]`));
    if (!t && el.closest("label")) t = textOf(el.closest("label"));
    if (!t) t = el.getAttribute("aria-label") || "";
    return t;
  }
  function questionLabel(el, exclude, own) {
    // Walk up until a container has a heading-like element that isn't one of the options.
    // Stop before a container that also holds other questions' fields, or the label would belong to a neighbour.
    const mine = new Set(own || [el]);
    let n = el.parentElement;
    for (let d = 0; n && d < 7; d++, n = n.parentElement) {
      const ctrls = [...n.querySelectorAll("input:not([type=hidden]), select, textarea, [role=combobox]")].filter((c) => !mine.has(c));
      if (ctrls.length && !(ctrls.length === 1 && n.querySelector("[role=combobox]") === ctrls[0] && mine.has(el))) return "";
      const cands = n.querySelectorAll(":scope > legend, :scope > label, :scope > div > label, [class*=label], [class*=Label], [class*=question] > :first-child, [class*=heading], [class*=title], legend, h3, h4");
      for (const c of cands) {
        if (c.contains(el)) continue;
        const t = textOf(c);
        if (t && t.length > 1 && t.length < 400 && !exclude.has(norm(t))) return t;
      }
    }
    return "";
  }
  function labelOf(el) {
    let t = ownLabel(el);
    if (!t) t = questionLabel(el, new Set());
    if (!t) t = el.placeholder || el.name || "";
    return t.replace(/\s+/g, " ").trim().slice(0, 200);
  }
  const isRequired = (el, label) => !!(el && (el.required || el.getAttribute("aria-required") === "true")) || /\*/.test(label);

  // ---------- what to answer ----------
  const PROFILE = [
    [/\bfirst name|given name|^first$|preferred first/, "first"],
    [/\blast name|family name|surname|^last$/, "last"],
    [/full name|^name$|your name|legal name|^name /, "full"],
    [/e-?mail/, "email"],
    [/phone|mobile|telephone|cell/, "phone"],
    [/linkedin/, "linkedin"],
    [/github/, "github"],
    [/portfolio|personal (web)?site|^website|other website|^url/, "website"],
    [/current (company|employer)|^company$|^employer|most recent (company|employer)|organization$/, "company"],
    [/current (job )?title|^title$|current role|job title/, "title"],
    [/^(current )?location|^city|where (are you|do you) (based|live|currently reside)|^address|location \(city\)/, "location"],
    [/school|university|college|institution/, "school"],
    [/^degree/, "degree"],
    [/discipline|field of study|major|area of study/, "field"],
    [/graduation (date|year)|grad(uation)? year|expected graduation/, "grad"],
  ];
  // Order matters: the more specific question comes first.
  const ANSWERS = [
    [/sponsor/, "sponsorship"],
    [/visa status|current (immigration|work|visa) (status|authori)|type of (visa|work authori)|which (visa|work authori)/, "visa_status"],
    [/authori[sz]ed to work|eligible to work|right to work|legally (able|permitted) to work|work authori[sz]ation/, "work_auth_us"],
    [/18 years|age of 18|at least 18|over 18|legal age/, "over_18"],
    [/background (check|screen|investigation)/, "background_check"],
    [/notice period/, "notice"],
    [/start date|when (can|could|would) you start|earliest (start|date|available)|available to start|date available|availability to start/, "start_date"],
    [/relocat/, "relocate"],
    [/(on-?site|in office|in-office|in person|hybrid).*(able|willing|comfortable|work)|(able|willing|comfortable).*(on-?site|in office|in-office|in person|hybrid|commute)/, "onsite_ok"],
    [/work arrangement|work (location|setting) preference|prefer.*(remote|hybrid|on-?site)/, "work_mode"],
    [/travel/, "travel"],
    [/salary|compensation|pay (expectation|range|requirement)|desired pay|expected (pay|comp)|base pay/, "salary"],
    [/years of (professional |relevant |work |industry )?experience|how many years/, "years_exp"],
    [/highest (level of )?(education|degree)|education level|level of education/, "education_level"],
    [/(previously|ever|before|have you) (been )?(employed|worked) (by|for|at|with)|former employee|worked (here|for us) before/, "worked_here"],
    [/non-?compete|non-?solicit|restrictive covenant/, "non_compete"],
    [/how did you (hear|find|learn)|where did you (hear|find|learn)|referral source/, "hear_about"],
    [/languages? (do )?you speak|language proficiency|fluent in|languages/, "languages"],
    [/pronoun/, "pronouns"],
    [/hispanic|latin[oax]/, "hispanic"],
    [/\brace\b|ethnicit/, "race"],
    [/gender|^sex$/, "gender"],
    [/veteran/, "veteran"],
    [/disabilit/, "disability"],
  ];
  const CONSENT = /i (agree|acknowledge|consent|certify|confirm|accept|understand)|privacy (policy|notice)|terms|consent to|by checking|data (processing|protection)|gdpr|sms|text message/;
  const saved = (key) => {
    const a = (D.answers || []).find((x) => x.key === key);
    return a && a.value && norm(a.value) !== ASK ? a.value : null;
  };
  const words = (s) => norm(s).replace(/[^a-z0-9 ]/g, " ").split(" ").filter((w) => w.length > 2 && !["the", "you", "your", "are", "for", "this", "will", "and", "with", "what", "have", "please", "our", "any"].includes(w));
  function customAnswer(label) {
    const lw = new Set(words(label));
    let best = null, score = 0;
    for (const a of D.answers || []) {
      if (!a.key.startsWith("custom:") || !a.value) continue;
      const qw = words(a.question);
      const hit = qw.filter((w) => lw.has(w)).length / Math.max(2, Math.max(qw.length, lw.size));
      if (hit > score) { score = hit; best = a; }
    }
    return score >= 0.6 ? best.value : null;
  }
  // ---------- phone details ----------
  // A form with its own country-code picker (Workday, many others) wants only the national number in the phone box.
  const pageText = () => (document.body && document.body.innerText) || "";
  // A field labelled like a country-code picker: a short label, not a sentence such as "include your country code".
  const CODE_LABEL = /^(country(\/region)?\s+(phone\s+)?code|phone\s+country\s+code|country\s+calling\s+code|dial(l)?ing\s+code)\s*\*?$/i;
  const hasCodePicker = () => [...document.querySelectorAll("label, legend, span, div, p, [aria-label]")].some((el) => {
    const t = ((el.childElementCount === 0 ? el.textContent : "") || el.getAttribute("aria-label") || "").replace(/\s+/g, " ").trim();
    return t.length < 40 && CODE_LABEL.test(t);
  });
  function nationalPhone(raw) {
    const digits = String(raw || "").replace(/[^\d+]/g, "");
    const m = /\(\+(\d{1,4})\)/.exec(pageText());
    const code = m ? m[1] : (digits.startsWith("+1") || (digits.length === 11 && digits.startsWith("1")) ? "1" : "");
    let d = digits.replace(/^\+/, "");
    if (code && d.startsWith(code) && d.length > code.length + 6) d = d.slice(code.length);
    else if (digits.startsWith("+")) d = d.replace(/^\d{1,3}/, (c) => (d.length - c.length >= 7 ? "" : c));
    return d;
  }
  function phoneSpecial(l) {
    if (/\b(extension|ext)\b/.test(l)) return { skip: true };
    if (/device type|phone type|type of phone/.test(l)) return { value: "Mobile" };
    if (/(country|region).*(phone )?code|phone.*country code|dial(l)?ing code/.test(l)) {
      const us = /^\+?1\b|^\+1/.test(String(D.phone || "").trim()) || /united states|\busa?\b|, ?[A-Z]{2}$/i.test(D.location || "");
      return us ? { value: "United States" } : { skip: true };
    }
    if (/phone|mobile|telephone|cell/.test(l) && D.phone && hasCodePicker()) return { value: nationalPhone(D.phone) };
    return null;
  }

  function answerFor(label, kind) {
    const l = norm(label);
    const ph = phoneSpecial(l);
    if (ph) return ph.skip ? null : ph.value;
    const fromAnswers = () => { for (const [re, k] of ANSWERS) if (re.test(l)) { const v = saved(k); if (v) return v; return null; } return undefined; };
    const fromProfile = () => { for (const [re, k] of PROFILE) if (re.test(l)) return D[k] || null; return undefined; };
    let v = kind === "text" ? fromProfile() : fromAnswers();
    if (v === undefined) v = kind === "text" ? fromAnswers() : fromProfile();
    if (!v) v = customAnswer(label);
    return v || null;
  }

  // Best option for a saved answer: exact, then "decline" family, then yes/no, then word overlap.
  const DECL = /decline|prefer not|don.?t wish|do not wish|not to (answer|say|disclose)|choose not|rather not/;
  function bestOption(texts, value) {
    const v = norm(value);
    if (!v) return -1;
    const T = texts.map(norm);
    let i = T.findIndex((t) => t === v);
    if (i >= 0) return i;
    if (DECL.test(v)) return T.findIndex((t) => DECL.test(t));
    i = T.findIndex((t) => t.startsWith(v) || v.startsWith(t) && t.length > 2);
    if (i >= 0) return i;
    const first = v.split(/[ ,]/)[0];
    if (first === "yes" || first === "no") {
      i = T.findIndex((t) => t.split(/[ ,]/)[0] === first);
      if (i >= 0) return i;
    }
    const vw = words(v);
    let best = -1, score = 0;
    T.forEach((t, k) => {
      const tw = words(t);
      const hit = vw.filter((w) => tw.includes(w)).length / Math.max(1, Math.max(vw.length, tw.length));
      if (hit > score) { score = hit; best = k; }
    });
    return score >= 0.5 ? best : -1;
  }

  // ---------- setting values the way a person would ----------
  function setNative(el, v) {
    const proto = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : el.tagName === "SELECT" ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, "value").set.call(el, v);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }
  function press(el) {
    for (const t of ["pointerdown", "mousedown", "pointerup", "mouseup"]) el.dispatchEvent(new MouseEvent(t, { bubbles: true, cancelable: true, view: window }));
    el.click();
  }
  function choose(input) {
    // Custom-styled radios hide the real input; clicking its label is what the page expects.
    const lab = (input.id && document.querySelector(`label[for="${CSS.escape(input.id)}"]`)) || input.closest("label");
    if (lab && shown(lab)) lab.click(); else input.click();
    if (!input.checked) { input.checked = true; input.dispatchEvent(new Event("input", { bubbles: true })); input.dispatchEvent(new Event("change", { bubbles: true })); }
    return input.checked;
  }
  const listOptions = () => [...document.querySelectorAll('[role="option"], [class*="select__option"], [class*="option"][id*="option"]')].filter(shown);
  async function comboPick(el, value, typed) {
    el.scrollIntoView({ block: "center" });
    el.focus();
    const ctl = el.closest('[class*="control"], [class*="Control"]') || el;
    press(ctl);
    if (typed) { setNative(el, value); await wait(900); }
    else el.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", keyCode: 40, bubbles: true }));
    await wait(350);
    let opts = listOptions();
    const texts = opts.map(textOf);
    let k = bestOption(texts, value);
    if (k < 0 && typed && opts.length) k = 0;
    if (k < 0) {
      el.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", keyCode: 27, bubbles: true }));
      el.blur();
      return { ok: false, options: texts.slice(0, 40) };
    }
    press(opts[k]);
    await wait(200);
    el.blur();
    return { ok: true, text: texts[k] };
  }
  const closeList = (el) => {
    for (const t of [el, document.activeElement, document.body]) t && t.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", keyCode: 27, bubbles: true }));
  };
  async function listboxOpen(el) {
    el.scrollIntoView({ block: "center" });
    press(el);
    for (let i = 0; i < 10; i++) { await wait(120); if (listOptions().length) break; }
    return listOptions();
  }
  async function listboxPick(el, value) {
    const opts = await listboxOpen(el);
    const texts = opts.map(textOf);
    const k = bestOption(texts, value);
    if (k < 0) { closeList(el); return { ok: false, options: texts.slice(0, 40) }; }
    press(opts[k]);
    await wait(250);
    const now = textOf(el);
    return now && !/^select/i.test(now) ? { ok: true, text: texts[k] } : { ok: false, options: texts.slice(0, 40), note: "The page didn't take that choice. Pick it yourself." };
  }
  async function listboxOptions(el) {
    const texts = (await listboxOpen(el)).map(textOf).filter(Boolean).slice(0, 40);
    closeList(el);
    await wait(120);
    return texts;
  }
  async function comboOptions(el) {
    el.focus();
    press(el.closest('[class*="control"], [class*="Control"]') || el);
    el.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", keyCode: 40, bubbles: true }));
    await wait(300);
    const texts = listOptions().map(textOf).slice(0, 40);
    el.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", keyCode: 27, bubbles: true }));
    el.blur();
    return texts;
  }

  // ---------- on-page look ----------
  const STYLE = `
    [data-ca-state] { transition: box-shadow .25s, background-color .25s; }
    [data-ca-state="active"] { box-shadow: 0 0 0 3px rgba(242,98,42,.55) !important; border-radius: 6px; }
    [data-ca-state="filled"] { box-shadow: 0 0 0 2px rgba(31,157,85,.65) !important; border-radius: 6px; }
    [data-ca-state="needs"] { box-shadow: 0 0 0 2px rgba(242,98,42,.9) !important; border-radius: 6px; background-color: rgba(242,98,42,.06) !important; }`;
  if (!document.getElementById("ca-style")) { const s = document.createElement("style"); s.id = "ca-style"; s.textContent = STYLE; document.head.appendChild(s); }
  let pill = document.getElementById("ca-pill");
  if (!pill) {
    pill = document.createElement("div"); pill.id = "ca-pill";
    pill.attachShadow({ mode: "open" });
    document.documentElement.appendChild(pill);
  }
  function drawPill() {
    const S = window.__ca;
    const filled = S.fields.filter((f) => ["filled", "uploaded", "kept"].includes(f.status)).length;
    const needs = S.fields.filter((f) => f.status === "needs").length;
    const run = S.state === "running";
    const msg = run ? `Filling ${S.i + 1} of ${S.total}${S.current ? ` · ${S.current.slice(0, 40)}` : ""}`
      : needs ? `${filled} filled · <b>${needs} need${needs === 1 ? "s" : ""} you</b>` : `All ${filled} fields filled · review and submit`;
    pill.shadowRoot.innerHTML = `<style>
      .p{position:fixed;top:14px;right:14px;z-index:2147483647;display:flex;align-items:center;gap:10px;padding:9px 14px;border-radius:999px;
      font:500 13px -apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;color:#fff;background:${run ? "#c8410a" : needs ? "#1f1d1a" : "#1f7a45"};
      box-shadow:0 6px 24px rgba(0,0,0,.18)} .d{width:8px;height:8px;border-radius:50%;background:#fff;${run ? "animation:b 1s infinite" : ""}}
      @keyframes b{50%{opacity:.3}} button{all:unset;cursor:pointer;padding:3px 9px;border-radius:999px;background:rgba(255,255,255,.18);font-weight:600}
      </style><div class="p"><span class="d"></span><span>Career Agent · ${msg}</span>${!run && needs ? '<button id="n">Next ›</button>' : ""}</div>`;
    const b = pill.shadowRoot.getElementById("n");
    if (b) b.onclick = () => window.__caNext();
  }
  const mark = (el, st) => { if (el) el.setAttribute("data-ca-state", st); };

  // ---------- find the questions, in page order ----------
  const items = [];
  const seen = new Set();
  const all = [...document.querySelectorAll('input, textarea, select, [role="radiogroup"], [role="combobox"]')];
  for (const el of all) {
    if (seen.has(el)) continue;
    const tag = el.tagName;
    const type = (el.type || "").toLowerCase();
    if (tag === "INPUT" && ["hidden", "submit", "button", "password", "image", "reset", "search"].includes(type)) continue;
    if (el.disabled || el.closest("#ca-pill")) continue;
    if (type === "radio" || type === "checkbox") {
      const name = el.name;
      const group = name ? [...document.querySelectorAll(`input[name="${CSS.escape(name)}"]`)] : [el];
      group.forEach((g) => seen.add(g));
      const opts = group.map((g) => ownLabel(g) || g.value || "");
      const box = group[0].closest("fieldset, [role=radiogroup], [role=group]") || group[0].parentElement;
      if (!shown(box) && !group.some((g) => shown(g) || shown(g.closest("label")))) continue;
      let label = group.length === 1 && opts[0].length > 3 ? opts[0] : questionLabel(group[0], new Set(opts.map(norm)), group);
      if (!label && group.length === 1) label = opts[0];
      items.push({ kind: group.length === 1 && type === "checkbox" ? "check" : type === "checkbox" ? "multi" : "radio", el: box, inputs: group, options: opts, label, required: group.some((g) => g.required) || /\*/.test(label) });
      continue;
    }
    if (el.getAttribute("role") === "radiogroup") {
      seen.add(el);
      const btns = [...el.querySelectorAll('[role="radio"], button')].filter(shown);
      if (!btns.length || el.querySelector("input")) continue;
      const opts = btns.map(textOf);
      items.push({ kind: "buttons", el, inputs: btns, options: opts, label: ownLabel(el) || questionLabel(el, new Set(opts.map(norm)), [el, ...btns]), required: el.getAttribute("aria-required") === "true" });
      continue;
    }
    if (type === "file") {
      seen.add(el);
      const label = labelOf(el);
      items.push({ kind: "file", el, label: label || "Resume", required: isRequired(el, label), cover: /cover/i.test(label + " " + el.name + " " + el.id) });
      continue;
    }
    if (!shown(el) && !(el.getAttribute("role") === "combobox" && shown(el.parentElement))) continue;
    seen.add(el);
    const label = labelOf(el);
    const combo = el.getAttribute("role") === "combobox" && tag === "INPUT";
    items.push({ kind: tag === "SELECT" ? "select" : combo ? "combo" : "text", el, label, required: isRequired(el, label), long: tag === "TEXTAREA" });
  }
  // Dropdowns drawn as a button that opens a list (Workday's "Select One" and others).
  for (const el of document.querySelectorAll('button[aria-haspopup="listbox"], [role="button"][aria-haspopup="listbox"]')) {
    if (!shown(el) || seen.has(el) || items.some((it) => it.el === el)) continue;
    seen.add(el);
    const aria = el.getAttribute("aria-label") || "";
    let label = labelOf(el);
    if (!label || /^select one$/i.test(label)) label = aria;
    label = label.replace(/\b(select one|required)\b/gi, " ").replace(/\s+/g, " ").trim();
    const required = el.getAttribute("aria-required") === "true" || /\brequired\b/i.test(aria) || isRequired(el, label);
    items.push({ kind: "listbox", el, label, required });
  }
  // Yes / No button pairs without inputs (Ashby and others).
  for (const holder of document.querySelectorAll('[class*="yesno"], [class*="YesNo"], [class*="yes-no"]')) {
    const btns = [...holder.querySelectorAll("button")].filter(shown);
    if (btns.length < 2 || items.some((it) => it.el === holder)) continue;
    const opts = btns.map(textOf);
    items.push({ kind: "buttons", el: holder, inputs: btns, options: opts, label: questionLabel(holder, new Set(opts.map(norm)), [holder, ...btns]), required: false });
  }
  items.sort((a, b) => (a.el.compareDocumentPosition(b.el) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1));

  const S = { state: "running", i: 0, total: items.length, current: "", fields: [], submit: false, formFound: items.length > 0, url: location.href, stop: false };
  window.__ca = S;
  const byId = new Map();

  // ---------- fill one item ----------
  async function apply(it, value, f) {
    const v = value;
    if (it.kind === "text") {
      setNative(it.el, String(v)); it.el.blur();
      return { ok: true, text: String(v) };
    }
    if (it.kind === "select") {
      const opts = [...it.el.options].filter((o) => o.value !== "");
      const k = bestOption(opts.map((o) => o.text), v);
      if (k < 0) return { ok: false, options: opts.map((o) => o.text).slice(0, 40) };
      setNative(it.el, opts[k].value); it.el.blur();
      return { ok: true, text: opts[k].text };
    }
    if (it.kind === "combo") return comboPick(it.el, String(v), /location|city|school|university|college/i.test(f.label));
    if (it.kind === "listbox") return listboxPick(it.el, String(v));
    if (it.kind === "radio" || it.kind === "buttons") {
      const k = bestOption(it.options, v);
      if (k < 0) return { ok: false, options: it.options };
      if (it.kind === "radio") choose(it.inputs[k]); else press(it.inputs[k]);
      await wait(120);
      const ok = it.kind === "radio" ? it.inputs[k].checked : true;
      return ok ? { ok: true, text: it.options[k] } : { ok: false, options: it.options, note: "The page didn't accept the choice. Pick it yourself." };
    }
    if (it.kind === "multi") {
      const parts = String(v).split(/\s*[,;]\s*/);
      const picked = [];
      for (const p of parts) { const k = bestOption(it.options, p); if (k >= 0 && !it.inputs[k].checked) { choose(it.inputs[k]); picked.push(it.options[k]); } }
      return picked.length ? { ok: true, text: picked.join(", ") } : { ok: false, options: it.options };
    }
    if (it.kind === "check") {
      const yes = /^(yes|true|i (am|do|have|will|agree))/.test(norm(v));
      if (yes && !it.inputs[0].checked) choose(it.inputs[0]);
      return { ok: true, text: yes ? "Ticked" : "Left unticked" };
    }
    return { ok: false };
  }

  function hasValue(it) {
    if (it.kind === "text") return (it.el.value || "").trim() ? it.el.value.trim() : "";
    if (it.kind === "select") return it.el.value && it.el.selectedIndex > 0 ? it.el.options[it.el.selectedIndex].text : "";
    if (it.kind === "radio" || it.kind === "multi" || it.kind === "check") return it.inputs.filter((x) => x.checked).map((x) => ownLabel(x) || x.value).join(", ") || (it.kind === "check" && it.inputs[0].checked ? "Ticked" : "");
    if (it.kind === "combo") {
      const box = it.el.closest('[class*="container"], [class*="Container"]') || it.el.parentElement.parentElement;
      const sv = box && box.querySelector('[class*="single-value"], [class*="singleValue"], [class*="multi-value"]');
      return sv ? textOf(sv) : "";
    }
    if (it.kind === "listbox") { const t = textOf(it.el); return t && !/^(select one|select|choose( one)?|--)$/i.test(t) ? t : ""; }
    if (it.kind === "buttons") { const on = it.inputs.find((b) => b.getAttribute("aria-checked") === "true" || b.getAttribute("aria-pressed") === "true" || /selected|active|checked/i.test(b.className)); return on ? textOf(on) : ""; }
    return "";
  }

  async function run() {
    for (let n = 0; n < items.length && !S.stop; n++) {
      const it = items[n];
      const id = "ca" + n;
      byId.set(id, it);
      it.el.setAttribute && it.el.setAttribute("data-ca-id", id);
      const label = (it.label || "").replace(/\s*\*+\s*$/, "").trim();
      const f = { id, label: label || (it.kind === "file" ? "Resume" : "Untitled field"), value: "", status: "skipped", required: !!it.required, kind: it.kind };
      S.i = n; S.current = f.label; drawPill();
      const existing = it.kind === "file" ? "" : hasValue(it);
      const slow = !existing;
      if (slow) { it.el.scrollIntoView({ block: "center", behavior: D.fast ? "auto" : "smooth" }); mark(it.el, "active"); await wait(D.fast ? 40 : 420); }

      if (it.kind === "file") {
        if (it.cover) { f.status = it.required ? "needs" : "skipped"; f.note = "Cover letter: attach one yourself if you want"; }
        else if (D.file && !S.uploaded) {
          try {
            const bin = atob(D.file.b64);
            const bytes = new Uint8Array(bin.length);
            for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
            const dt = new DataTransfer();
            dt.items.add(new File([bytes], D.file.name, { type: D.file.mime }));
            it.el.files = dt.files;
            it.el.dispatchEvent(new Event("input", { bubbles: true }));
            it.el.dispatchEvent(new Event("change", { bubbles: true }));
            S.uploaded = true; f.status = "uploaded"; f.value = D.file.name;
          } catch (e) { f.status = "needs"; f.note = "Attach your resume yourself"; }
        } else if (!D.file) { f.status = it.required ? "needs" : "skipped"; f.note = "Attach your resume yourself"; }
        else f.status = "skipped";
        const vis = it.el.closest('[class*="upload"], [class*="Upload"], [class*="field"], fieldset') || it.el.parentElement;
        mark(vis, f.status === "needs" ? "needs" : "filled");
      } else if (existing && it.kind === "text" && D.phone && existing.trim() === String(D.phone).trim() && phoneSpecial(norm(it.label))) {
        // Exactly the full number Career Agent typed on an earlier fill, in a field that wants something else
        // (an extension, or the national number beside a country-code picker): correct our own mistake.
        const fix = phoneSpecial(norm(it.label));
        const v = fix.skip ? "" : fix.value;
        if (v !== existing) {
          it.el.focus(); setNative(it.el, v); it.el.dispatchEvent(new Event("input", { bubbles: true })); it.el.dispatchEvent(new Event("change", { bubbles: true })); it.el.blur();
          f.status = v ? "filled" : "skipped"; f.value = v; f.note = v ? "Corrected to the number without its country code" : "Cleared: this is the extension"; mark(it.el, v ? "filled" : "");
        } else { f.status = "kept"; f.value = existing.slice(0, 80); mark(it.el, "filled"); }
      } else if (existing) {
        f.status = "kept"; f.value = existing.slice(0, 80); mark(it.el, "filled");
      } else if (it.kind === "check" && CONSENT.test(norm(it.label + " " + (it.options || [])[0]))) {
        f.status = it.required ? "needs" : "skipped"; f.note = "Consent box: tick it yourself if you agree"; f.kind = "consent";
        mark(it.el, it.required ? "needs" : "filled");
      } else {
        const v = answerFor(it.label, it.kind === "text" ? "text" : "choice");
        let r = v ? await apply(it, v, f) : { ok: false };
        if (r.ok) { f.status = "filled"; f.value = String(r.text || v).slice(0, 80); mark(it.el, "filled"); }
        else {
          f.status = it.required ? "needs" : "skipped";
          if (r.note) f.note = r.note;
          else if (v) f.note = `Your saved answer “${String(v).slice(0, 40)}” isn't one of the choices`;
          f.options = r.options || it.options || (it.kind === "select" ? [...it.el.options].filter((o) => o.value !== "").map((o) => o.text).slice(0, 40) : it.kind === "combo" && it.required ? await comboOptions(it.el) : it.kind === "listbox" ? await listboxOptions(it.el) : undefined);
          if (it.long) f.note = f.note || "Written answer";
          mark(it.el, it.required ? "needs" : "");
          if (!it.required) it.el.removeAttribute && it.el.removeAttribute("data-ca-state");
        }
      }
      S.fields.push(f);
      drawPill();
      if (slow) await wait(D.fast ? 20 : 260);
    }
    S.submit = [...document.querySelectorAll("button,input[type=submit]")].some((b) => shown(b) && /submit|apply/i.test(b.innerText || b.value || ""));
    S.state = S.stop ? "stopped" : "done";
    S.current = "";
    drawPill();
    window.__caNext();
  }

  window.__caNext = () => {
    const f = S.fields.find((x) => x.status === "needs" && !x.seen) || S.fields.find((x) => x.status === "needs");
    if (!f) { const b = [...document.querySelectorAll("button,input[type=submit]")].find((b) => shown(b) && /submit|apply/i.test(b.innerText || b.value || "")); if (b) b.scrollIntoView({ block: "center", behavior: "smooth" }); return; }
    f.seen = true;
    window.__caFocus(f.id);
  };
  window.__caFocus = (id) => {
    const it = byId.get(id);
    if (!it) return false;
    it.el.scrollIntoView({ block: "center", behavior: "smooth" });
    const target = it.kind === "text" || it.kind === "select" || it.kind === "combo" ? it.el : it.inputs ? it.inputs[0] : it.el;
    setTimeout(() => { try { target.focus({ preventScroll: true }); } catch (e) {} }, 350);
    return true;
  };
  // by: who answered ("ai" marks an AI-written answer for the user to check).
  window.__caSet = async (id, value, by) => {
    const it = byId.get(id);
    const f = S.fields.find((x) => x.id === id);
    if (!it || !f) return false;
    if (by === "ai" && f.kind === "consent") return false;
    it.el.scrollIntoView({ block: "center", behavior: D.fast ? "auto" : "smooth" });
    mark(it.el, "active");
    await wait(D.fast ? 60 : 350);
    const r = it.kind === "check" || f.kind === "consent" ? (choose(it.inputs[0]), { ok: it.inputs[0].checked, text: "Ticked" }) : await apply(it, value, f);
    if (r.ok) { f.status = "filled"; f.value = String(r.text || value).slice(0, 80); f.note = by === "ai" ? "Written by AI: check it" : undefined; f.by = by || "you"; mark(it.el, "filled"); }
    else { f.note = "The page didn't take that answer. Fill it on the page."; mark(it.el, "needs"); }
    S.rev = (S.rev || 0) + 1;
    drawPill();
    return r.ok;
  };

  // Reads every answer back from the page after filling. An answer the page dropped becomes "needs you"; one the
  // user typed on the page since counts as theirs (kept).
  window.__caVerify = () => {
    for (const f of S.fields) {
      const it = byId.get(f.id);
      if (!it || !it.el || !it.el.isConnected) continue;
      if (it.kind === "file") {
        if (f.status === "uploaded" && !(it.el.files && it.el.files.length)) { f.status = it.required ? "needs" : "skipped"; f.note = "The page dropped the file. Attach your resume yourself."; }
        continue;
      }
      const now = hasValue(it);
      if ((f.status === "filled" || f.status === "kept") && !now) {
        f.status = it.required ? "needs" : "skipped"; f.note = "The page cleared this answer. Fill it on the page."; mark(it.el, it.required ? "needs" : "");
      } else if (now && (f.status === "filled" || f.status === "kept")) f.value = now.slice(0, 80);
      else if (now && f.status === "needs") { f.status = "kept"; f.value = now.slice(0, 80); f.note = undefined; mark(it.el, "filled"); }
    }
    S.rev = (S.rev || 0) + 1;
    drawPill();
    return JSON.stringify({ state: S.state, fields: S.fields, url: location.href });
  };

  if (!items.length) {
    S.state = "done";
    pill.remove();
    // The form often lives in a frame from the job system (a company careers page embedding Greenhouse, Lever,
    // Ashby…). Pages from another site can't be filled from here, so tell the app to open the form itself.
    const ATS = /greenhouse\.io|lever\.co|ashbyhq\.com|myworkdayjobs\.com|smartrecruiters\.com|workable\.com|icims\.com|jobvite\.com|breezy\.hr|recruitee\.com/;
    const frame = [...document.querySelectorAll("iframe")].map((f) => f.src || "").find((src) => ATS.test(src));
    if (frame) return "frame:" + frame;
    return "none";
  }
  run().catch((e) => { S.state = "done"; S.error = String(e && e.message || e); drawPill(); });
  return "started";
}
