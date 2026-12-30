function (D) {
  // Runs inside the job site's page. Fills one field at a time where the user can watch, never submits,
  // and keeps its progress in window.__ca so the app can show it live. Returns at once.
  if (window.__ca && window.__ca.state === "running") return "busy";
  const ASK = "ask me each time";
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const norm = (s) => (s || "").toLowerCase().replace(/[\s ]+/g, " ").replace(/[*:?]/g, "").replace(/\(required\)|\(optional\)/g, "").trim();
  const textOf = (n) => (n ? (n.innerText || n.textContent || "") : "").replace(/\s+/g, " ").trim();
  // Forms built from web components (SmartRecruiters' new apply page) keep their fields inside shadow roots, which
  // document.querySelectorAll never sees. deepAll looks through every open shadow root as well.
  const deepAll = (sel, root) => {
    const out = [];
    const walk = (r) => {
      out.push(...r.querySelectorAll(sel));
      for (const n of r.querySelectorAll("*")) if (n.shadowRoot) walk(n.shadowRoot);
    };
    walk(root || document);
    return out;
  };
  // Whether any element around el, across shadow-root boundaries, has a tag name like re (<oc-apply-with-resume>).
  const inHost = (el, re) => { for (let p = el, i = 0; p && i < 14; i++) { if (p.tagName && re.test(p.tagName)) return true; p = p.parentElement || (p.getRootNode && p.getRootNode().host); } return false; };
  const rootOf = (el) => { const r = el && el.getRootNode && el.getRootNode(); return r && r.querySelector ? r : document; };
  const idIn = (el, id) => { const r = rootOf(el); return (r.getElementById ? r.getElementById(id) : r.querySelector("#" + CSS.escape(id))) || document.getElementById(id); };
  const shown = (el) => {
    if (!el || !el.getBoundingClientRect) return false;
    const r = el.getBoundingClientRect();
    const cs = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && cs.visibility !== "hidden" && cs.display !== "none";
  };

  // ---------- talking to the page the way its own code listens ----------
  // React forms (Workday, Greenhouse's new boards and many others) keep each field's value in React state. Typing
  // events alone are often ignored, so a value is also handed to the field's own React handlers. The handler names
  // and the Workday field shapes below follow Job App Filler by Dovber Levy (BSD-3-Clause), adapted.
  const rp = (el) => { if (!el) return null; for (const k in el) if (k.startsWith("__reactProps")) return el[k]; return null; };
  // Handlers get a complete React-style event: some call persist() or isDefaultPrevented() and fail on a bare object.
  const rev = (el, extra) => Object.assign({ target: el, currentTarget: el, type: "change", bubbles: true, composed: true, defaultPrevented: false, nativeEvent: new Event("input"), preventDefault() {}, stopPropagation() {}, persist() {}, isDefaultPrevented: () => false, isPropagationStopped: () => false }, extra || {});
  const rcall = (el, name, ev) => { const p = rp(el); if (p && typeof p[name] === "function") { try { p[name](Object.assign(rev(el), ev || {})); return true; } catch (e) {} } return false; };
  function setNative(el, v) {
    const proto = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : el.tagName === "SELECT" ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, "value").set.call(el, v);
    el.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    el.dispatchEvent(new Event("change", { bubbles: true, composed: true }));
  }
  // Sets the value first, then lets the page's handlers read it: onChange, then onBlur for fields that validate on leaving.
  function typeInto(el, v) {
    el.focus && el.focus();
    setNative(el, v);
    const ev = { target: el, currentTarget: el, preventDefault() {}, stopPropagation() {}, persist() {} };
    rcall(el, "onChange", ev);
    rcall(el, "onBlur", ev);
    el.blur && el.blur();
  }
  const keydown = (el, key, code) => el.dispatchEvent(new KeyboardEvent("keydown", { key, keyCode: code, which: code, bubbles: true, composed: true, cancelable: true }));
  const MONTHS = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
  // "Jul 2025", "07/2025", "2025-07", "2022", "Present" → { month, year } (month 0 when unknown).
  function monthYear(s) {
    const t = String(s || "").toLowerCase();
    if (!t || /present|current|now/.test(t)) return null;
    const y = /(19|20)\d{2}/.exec(t);
    if (!y) return null;
    let m = 0;
    const named = MONTHS.findIndex((x) => t.includes(x));
    if (named >= 0) m = named + 1;
    else { const n = /(?:^|\D)(0?[1-9]|1[0-2])\s*[\/\-]\s*(?:19|20)\d{2}|(?:19|20)\d{2}\s*[\/\-]\s*(0?[1-9]|1[0-2])(?:\D|$)/.exec(t); if (n) m = +(n[1] || n[2]); }
    return { month: m, year: +y[0] };
  }

  const isDatePicker = (el) => el && el.tagName === "INPUT" && (/pick (a )?date|mm\/dd|dd\/mm|select (a )?date/i.test(el.placeholder || "") || /datepicker|input-date|date-?input/i.test(el.className || ""));

  // ---------- labels ----------
  function ownLabel(el) {
    const ids = (el.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean);
    let t = ids.map((id) => textOf(idIn(el, id))).join(" ");
    if (!t && el.id) t = textOf(rootOf(el).querySelector(`label[for="${CSS.escape(el.id)}"]`));
    if (!t && el.labels && el.labels.length) t = textOf(el.labels[0]);
    if (!t && el.closest("label")) t = textOf(el.closest("label"));
    if (!t) t = el.getAttribute("aria-label") || "";
    // A web component's own label attribute (<spl-input label="City">) when the inner box has none.
    if (!t.trim()) { const h = el.getRootNode && el.getRootNode().host; if (h) t = h.getAttribute("label") || h.getAttribute("aria-label") || ""; }
    return t.replace(/\s+/g, " ").trim();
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
  // The question a field inside web components belongs to (SmartRecruiters' screening questions): the text of the
  // nearest question container across shadow-root boundaries, without its options and helper text.
  const SKIP_TEXT = new Set(["STYLE", "SCRIPT", "SPL-SELECT-OPTION", "SPL-RADIO", "OPTION"]);
  function deepText(n) {
    let t = "";
    const w = (x) => {
      for (const c of x.childNodes) {
        if (c.nodeType === 3) t += c.textContent + " ";
        else if (c.nodeType === 1) {
          if (SKIP_TEXT.has(c.tagName) || /^(listbox|option)$/.test(c.getAttribute("role") || "") || c.getAttribute("slot") === "menu") continue;
          if (c.shadowRoot) w(c.shadowRoot);
          w(c);
        }
      }
    };
    if (n.shadowRoot) w(n.shadowRoot);
    w(n);
    return t.replace(/This field is required\.?/gi, " ").replace(/\b\d+\s*\/\s*\d+\b/g, " ").replace(/\s+/g, " ").trim();
  }
  function hostQuestion(el) {
    if (el.getRootNode() === document) return "";
    for (let p = el, i = 0; p && i < 16; i++) {
      if (p.getAttribute && (p.getAttribute("data-test") === "question-container" || /^SR-QUESTION-FIELD/.test(p.tagName))) {
        const t = deepText(p).replace(/^\*\s*/, "");
        return t ? (/\*/.test(deepText(p)) ? "* " : "") + t.replace(/\*\s*/g, "") : "";
      }
      p = p.parentElement || (p.getRootNode && p.getRootNode().host);
    }
    return "";
  }
  function labelOf(el) {
    let t = ownLabel(el);
    // A label holding only the required marker ("*") or "Select …" isn't the question.
    if (/^[*\s]*$/.test(t) || /^select\b/i.test(t)) { const q = hostQuestion(el); if (q) t = q; else if (/^[*\s]*$/.test(t)) t = ""; }
    if (!t) t = questionLabel(el, new Set());
    // An unlabeled picker sitting beside a phone box is its country code.
    if (!t || /^(search|select\.?\.?\.?)$/i.test(t.trim())) {
      let tel = null;
      for (let n = el.parentElement, d = 0; n && d < 6 && !tel; n = n.parentElement, d++) {
        const ins = [...n.querySelectorAll("input")].filter((x) => x !== el);
        if (ins.length > 2) break;
        tel = ins.find((x) => x.type === "tel" || /phone|mobile/i.test(ownLabel(x)));
      }
      if (tel && (el.getAttribute("role") === "combobox" || el.getAttribute("aria-haspopup"))) t = "Phone country code";
    }
    if (!t) t = el.placeholder || el.name || "";
    return t.replace(/\s+/g, " ").trim().slice(0, 200);
  }
  const isRequired = (el, label) => { const h = el && el.getRootNode && el.getRootNode().host; return !!(el && (el.required || el.getAttribute("aria-required") === "true")) || !!(h && h.hasAttribute("required")) || /\*/.test(label); };

  // ---------- what to answer ----------
  // Parts of "Long Beach, CA" for forms that ask for each one.
  const US_STATES = { AL: "Alabama", AK: "Alaska", AZ: "Arizona", AR: "Arkansas", CA: "California", CO: "Colorado", CT: "Connecticut", DE: "Delaware", DC: "District of Columbia", FL: "Florida", GA: "Georgia", HI: "Hawaii", ID: "Idaho", IL: "Illinois", IN: "Indiana", IA: "Iowa", KS: "Kansas", KY: "Kentucky", LA: "Louisiana", ME: "Maine", MD: "Maryland", MA: "Massachusetts", MI: "Michigan", MN: "Minnesota", MS: "Mississippi", MO: "Missouri", MT: "Montana", NE: "Nebraska", NV: "Nevada", NH: "New Hampshire", NJ: "New Jersey", NM: "New Mexico", NY: "New York", NC: "North Carolina", ND: "North Dakota", OH: "Ohio", OK: "Oklahoma", OR: "Oregon", PA: "Pennsylvania", RI: "Rhode Island", SC: "South Carolina", SD: "South Dakota", TN: "Tennessee", TX: "Texas", UT: "Utah", VT: "Vermont", VA: "Virginia", WA: "Washington", WV: "West Virginia", WI: "Wisconsin", WY: "Wyoming" };
  {
    const parts = String(D.location || "").split(",").map((x) => x.trim()).filter(Boolean);
    D.city = D.city || parts[0] || "";
    const st = parts[1] || "";
    D.state = D.state || st;
    const us = US_STATES[st.toUpperCase()] || Object.values(US_STATES).includes(st) || /united states|\busa?\b/i.test(parts[2] || "");
    D.country = D.country || (us ? "United States" : parts.length > 2 ? parts[parts.length - 1] : "");
  }
  const PROFILE = [
    [/\bfirst name|given name|^first$|preferred first/, "first"],
    [/\blast name|family name|surname|^last$/, "last"],
    [/full name|^name$|your name|legal name|^name /, "full"],
    [/e-?mail/, "email"],
    [/phone|mobile|telephone|cell/, "phone"],
    [/linkedin/, "linkedin"],
    [/github/, "github"],
    [/portfolio|personal (web)?site|^website|other website|^url/, "website"],
    [/current (company|employer)|^company$|^employer|most recent (company|employer)|^(current )?organization$/, "company"],
    [/current (job )?title|^title$|current role|job title/, "title"],
    // An address split into boxes (JazzHR, iCIMS, many company forms): each box gets its own part, never the whole location.
    [/^(city|town)\b|location \(city\)/, "city"],
    [/^(state|province|region)\b|state\/province/, "state"],
    [/^(postal|zip)|post ?code/, "postal"],
    [/^(street|address( line)? ?1?$|mailing address|home address|address$)/, "address"],
    [/^country( of residence)?$|^country\/region$/, "country"],
    [/^(current )?location|where (are you|do you) (based|live|currently reside)|address from which you (plan|intend|will)|where (will|do) you plan (on|to) work/, "location"],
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
    [/18 years|18\+|age of 18|at least 18|over 18|legal age/, "over_18"],
    [/background (check|screen|investigation)/, "background_check"],
    [/notice period/, "notice"],
    [/start date|when (can|could|would) you start|earliest (start|date|available)|earliest you (would|could|can) (want to )?(start|begin)|available to start|date available|availability to start|when are you available/, "start_date"],
    [/relocat/, "relocate"],
    [/(on-?site|in office|in-office|in person|hybrid).*(able|willing|comfortable|work)|(able|willing|comfortable|available).*(on-?site|in office|in-office|in person|hybrid|commute|\bour\b.*\boffice\b|days (a|per) week)|days (a|per) week (in|at) (the|our)\b.*\boffice/, "onsite_ok"],
    [/work arrangement|work (location|setting) preference|prefer.*(remote|hybrid|on-?site)/, "work_mode"],
    [/travel/, "travel"],
    [/salary|compensation|pay (expectation|range|requirement)|desired pay|expected (pay|comp)|base pay/, "salary"],
    [/years of (professional |relevant |work |industry )?experience|how many years/, "years_exp"],
    [/highest (level of )?(education|degree)|education level|level of education/, "education_level"],
    [/(previously|ever|before|have you) (been )?(employed|worked) (by|for|at|with)|former employee|are you a former\b.*\bemployee|worked (here|for us) before/, "worked_here"],
    [/non-?compete|non-?solicit|restrictive covenant/, "non_compete"],
    [/how did you (hear|find|learn)|where did you (hear|find|learn)|referral source/, "hear_about"],
    [/languages? (do )?you speak|spoken languages?|language proficiency|fluent in|^languages$/, "languages"],
    [/pronoun/, "pronouns"],
    [/hispanic|latin[oax]/, "hispanic"],
    [/\brace\b|ethnicit/, "race"],
    [/gender|^sex$|\blegal sex\b|^what is your sex/, "gender"],
    [/veteran|military (status|service)|armed forces|protected veteran/, "veteran"],
    [/disabilit/, "disability"],
  ];
  const CONSENT = /i (agree|acknowledge|consent|certify|confirm|accept|understand)|privacy (policy|notice)|terms|consent to|by checking|data (processing|protection)|gdpr|sms|text message/;
  const saved = (key) => {
    const a = (D.answers || []).find((x) => x.key === key);
    return a && a.value && norm(a.value) !== ASK ? a.value : null;
  };
  const words = (s) => norm(s).replace(/[^a-z0-9 ]/g, " ").split(" ").filter((w) => w.length > 2 && !["the", "you", "your", "are", "for", "this", "will", "and", "with", "what", "have", "please", "our", "any"].includes(w));
  // Fields of one Work Experience / Education entry: never answered from saved answers (older versions saved some).
  const PER_ENTRY = /^(job title|title|position|company|employer|location|role description|description|from|to|start date|end date|i currently work here|school( or university)?|university|degree|field of study|major|overall result( \(gpa\))?|gpa)$/;
  function customAnswer(label) {
    if (PER_ENTRY.test(norm(label).replace(/\s*\*$/, ""))) return null;
    // A second address line is yours to add; a saved answer copied there would repeat line 1.
    if (/address line ?2|apartment|suite|unit/.test(norm(label))) return null;
    // Labels too vague to carry an answer to another form ("Role", "Search", "Select"); and self-identification
    // (race, gender, veteran, disability), which only your own saved answers for those questions may fill.
    const ln = norm(label).replace(/\s*\*$/, "");
    if (/^(role|search|select|select one|untitled field|type here|answer|other|please specify)$/.test(ln)) return null;
    const exact = (D.answers || []).find((a) => a.key.startsWith("custom:") && a.value && norm(a.question) === norm(label));
    // Self-identification: only your own answer to this exact question (never a near match), and never one that
    // contradicts your main veteran answer.
    if (/veteran|military|race|ethnicit|gender|sex\b|disabilit|hispanic|latin|pronoun|sexual orientation|lgbt/.test(ln)) {
      if (!exact) return null;
      if (/veteran|military/.test(ln) && /identify as .*veteran|am a .*veteran/i.test(exact.value) && /not/i.test(saved("veteran") || "")) return null;
      return exact.value;
    }
    if (exact) return exact.value;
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
  const hasCodePicker = () => deepAll("label, legend, span, div, p, [aria-label]").some((el) => {
    // "Country Phone Code" even when the label holds a required marker inside it (<label>Country Phone Code<abbr>*</abbr></label>).
    const small = el.childElementCount === 0 || [...el.children].every((c) => /^[*\s]*$/.test(c.textContent || "") || c.tagName === "ABBR");
    const t = ((small ? el.textContent : "") || el.getAttribute("aria-label") || "").replace(/\s+/g, " ").trim();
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

  // The answer for a question and where it came from: "section" (a Work Experience / Education entry), "profile",
  // "answer" (Application answers), "custom" (an answer you gave before), or none (no rule knows this question).
  function ruleFor(label, kind, section) {
    const l = norm(label);
    if (section) { const v = sectionAnswer(section, label, kind); if (v !== undefined) return { value: v || null, src: "section", empty: !v }; }
    const ph = phoneSpecial(l);
    if (ph) return { value: ph.skip ? null : ph.value, src: "profile" };
    // Self-identification asked exactly as you answered it before: your own words come first ("South Asian" rather
    // than the general "Asian" when a form lists several Asian groups).
    if (/race|ethnicit|gender|hispanic|latin|veteran|military|disabilit/.test(l)) { const c = customAnswer(label); if (c) return { value: c, src: "custom" }; }
    // "Skills" / "Type to Add Skills": your profile's skills (a list box takes them one by one; a text box gets them joined).
    if (/^(type to add |add |your |technical |key )?skills?( \(.*\))?$/.test(l) && (D.skills || []).length)
      return { value: kind === "text" ? D.skills.slice(0, 15).join(", ") : { skills: D.skills.slice(0, 15) }, src: "profile" };
    // A Yes/No answer never goes into an open question ("What is the address from which you plan on working? If you
    // would need to relocate…" is asking for an address, not whether you'd relocate).
    const openQuestion = kind === "text" && /^(what|where|which|when|how|please (list|describe|provide|share|tell))\b/.test(l);
    const YESNO = new Set(["sponsorship", "work_auth_us", "over_18", "relocate", "onsite_ok", "travel", "background_check", "worked_here", "non_compete"]);
    const fromAnswers = () => { for (const [re, k] of ANSWERS) if (re.test(l) && !(openQuestion && YESNO.has(k))) return { value: saved(k), src: "answer", key: k }; return null; };
    // A profile detail the profile lacks but you gave on an earlier form (postal code, street address…) is saved as "custom:<part>".
    // A Yes/No question, an "if yes" follow-up, a question about someone else, or a long written question: never
    // a profile detail ("Are you enrolled at a College/University…?" isn't asking for your school's name).
    const yesNo = /^(are|do|does|did|have|has|is|will|would|can|could|were|was|should|if (yes|so|applicable|no))\b/.test(l);
    const someoneElse = /referr|person who|reference|emergency|supervisor|manager'?s|recruiter|spouse|relative|family member|friend|hiring manager/.test(l);
    const essay = /^(what|why|how|describe|tell|explain|share|in (one|a few) (sentence|word)s?|briefly)\b/.test(l) && l.length > 40
      && !/\b(date|year|major|degree|gpa|graduat|school|university|city|zip|postal|phone|e-?mail)\b/.test(l);
    // A box for one particular thing that only looks like a profile field: "GitHub repo URL for the project" (an
    // assignment), "the email you signed up with" (an account you may not have), "Legal name (if different)".
    const particular = /assignment|take-?home|repo(sitory)? (url )?(for|of) (the|this|your)|for the project|sign(ed)? up (for|with)|signed up|account (email|you)|if different/.test(l);
    const profileOk = (k) => !yesNo && !essay && !particular && !(someoneElse && ["first", "last", "full", "email", "phone"].includes(k));
    const fromProfile = () => { for (const [re, k] of PROFILE) if (re.test(l) && profileOk(k)) { const mine = (D.answers || []).find((a) => a.key === "custom:" + k && a.value); return { value: D[k] || (mine && mine.value) || null, src: "profile", key: k }; } return null; };
    let r = kind === "text" ? fromProfile() : fromAnswers();
    // A date asked for in a set format ("(MM/YYYY)", "mm/yy"): "Expected Dec 2026" becomes "12/2026".
    if (r && r.value && typeof r.value === "string" && /\bmm ?\/ ?(yyyy|yy)\b|\bmm-yyyy\b/.test(l)) {
      const d = monthYear(r.value);
      if (d && d.month) r = { ...r, value: /yyyy/.test(l) ? `${String(d.month).padStart(2, "0")}/${d.year}` : `${String(d.month).padStart(2, "0")}/${String(d.year).slice(2)}` };
    }
    if (!r) r = kind === "text" ? fromAnswers() : fromProfile();
    if (r && r.value) return r;
    const c = customAnswer(label);
    if (c) return { value: c, src: "custom" };
    // A known question with nothing saved for it yet: what you type here can be remembered under that question.
    return r ? { value: null, src: r.src, key: r.key, empty: true } : { value: null, src: "" };
  }
  const answerFor = (label, kind, section) => ruleFor(label, kind, section).value;

  const DEGREE_WORDS = { ms: "master science", msc: "master science", meng: "master engineering", mtech: "master technology", ma: "master arts", mba: "master business", mca: "master computer",
    bs: "bachelor science", bsc: "bachelor science", be: "bachelor engineering", beng: "bachelor engineering", btech: "bachelor technology", ba: "bachelor arts", bba: "bachelor business", bca: "bachelor computer",
    phd: "doctor", dphil: "doctor", as: "associate", aa: "associate" };
  // "master", "bachelor", "doctor", "associate", "high school", or "" when the text isn't a degree.
  function degreeLevel(t) {
    const x = norm(t);
    // "B.Tech in Electronics", "M.S., Computer Science": the degree is the part before "in"/"of"/the comma.
    const head = x.split(/\s+(?:in|of)\s+|,|\(/)[0];
    const short = DEGREE_WORDS[x.replace(/[^a-z]/g, "")] || DEGREE_WORDS[head.replace(/[^a-z]/g, "")];
    const w = short || x;
    if (/\bmaster|\bpost ?graduate/.test(w)) return "master";
    if (/\bbachelor|\bundergraduate/.test(w)) return "bachelor";
    if (/\bdoctor|\bph\.? ?d/.test(w)) return "doctor";
    if (/\bassociate/.test(w)) return "associate";
    if (/high school|secondary|ged\b/.test(w)) return "high school";
    return "";
  }
  // Best option for a saved answer: exact, then "decline" family, then yes/no, then word overlap.
  const DECL = /decline|prefer not|don.?t wish|do not wish|not to (answer|say|disclose)|choose not|rather not/;
  function bestOption(texts, value, ctx) {
    const v = norm(value);
    if (!v) return -1;
    const T = texts.map(norm);
    let i = T.findIndex((t) => t === v);
    if (i >= 0) return i;
    // Degrees written short ("M.S.", "B.Tech", "PhD") against a list of long names ("Master's Degree", "Master of Science").
    // Gender words differ by form: "Male" ↔ "Man", "Female" ↔ "Woman".
    const GENDER = { male: /^(male|man|men)\b/, female: /^(female|woman|women)\b/, man: /^(male|man)\b/, woman: /^(female|woman)\b/ };
    if (GENDER[v]) { const k = T.findIndex((t) => GENDER[v].test(t)); if (k >= 0) return k; }
    // "Mobile" on lists that say "Cell", "Cell Phone", "Mobile Phone" or "Personal Mobile".
    if (v === "mobile") { const k = T.findIndex((t) => /\b(mobile|cell)/.test(t)); if (k >= 0) return k; }
    const lvl = degreeLevel(v);
    if (lvl) {
      const hits = T.map((t, k) => [t, k]).filter(([t]) => degreeLevel(t) === lvl);
      if (hits.length) {
        const field = /science|engineer|tech|arts|business|computer/.exec(DEGREE_WORDS[norm(value).split(/\s+(?:in|of)\s+|,|\(/)[0].replace(/[^a-z]/g, "")] || DEGREE_WORDS[norm(value).replace(/[^a-z]/g, "")] || "");
        const pick = (field && hits.find(([t]) => t.includes(field[0]))) || hits.find(([t]) => /degree$|^(master|bachelor|doctor|associate)'?s?$/.test(t)) || hits[0];
        return pick[1];
      }
    }
    if (DECL.test(v)) return T.findIndex((t) => DECL.test(t));
    // Veteran status: "not a (protected) veteran" means no service. "I identify as a non-protected veteran" or "I am
    // a veteran" says the opposite, so it's never chosen for it; with no clear option, nothing is chosen.
    if (/veteran|military/.test(v) || T.some((t) => /veteran/.test(t))) {
      const NOT = /\b(not a|am not a|no) (protected )?veteran|not a veteran|no military|never served|have not served|did not serve|i am not\b/;
      const IS = /identify as (a |one or more )?(non-?protected |protected )?veteran|\bam a (protected )?veteran\b|\bi am (a |one or more of the classifications)/;
      if (NOT.test(v) || /^no\b/.test(v)) {
        const k = T.findIndex((t) => NOT.test(t) && !IS.test(t));
        return k;
      }
    }
    // Race: several Asian (or other) groups and a saved answer that doesn't say which: ask instead of guessing.
    if (/^(asian|white|black|hispanic|latino)$/.test(v)) {
      const hits = T.map((t, k) => [t, k]).filter(([t]) => t.split(/[^a-z]+/).includes(v));
      if (hits.length > 1) { const exact = hits.find(([t]) => t === v || t.startsWith(v + " (")); return exact ? exact[1] : -1; }
    }
    const first = v.split(/[ ,]/)[0];
    if (first === "yes" || first === "no") {
      const same = T.map((t, k) => [t, k]).filter(([t]) => t.split(/[ ,]/)[0] === first);
      // Several kinds of "Yes" (which visa, which reason): choose by your situation, never just the first one.
      if (same.length > 1 && ctx) {
        // "F-1 OPT" and "H-1B" keep their short codes ("f1", "h1b") once the hyphens are gone.
        const toks = (x) => norm(x).replace(/-/g, "").replace(/[^a-z0-9 ]/g, " ").split(" ").filter((w) => w.length > 1 && !["yes", "no", "the", "visa", "usa", "us"].includes(w));
        const cw = toks(ctx);
        let best = -1, top = 0;
        for (const [t, k] of same) {
          const tw = toks(t);
          const hit = cw.filter((w) => tw.includes(w)).length;
          if (hit > top) { top = hit; best = k; }
        }
        if (best >= 0) return best;
        const other = same.find(([t]) => /not (one of|listed)|other|none of/.test(t));
        if (other) return other[1];
      }
      if (same.length > 1 && !ctx) {
        const other = same.find(([t]) => /not (one of|listed)|other|none of/.test(t));
        if (other && same.length > 2) return -1;
      }
      if (same.length) return same[0][1];
    }
    // "Yes"/"No" against choices written as sentences: "I am willing to relocate to this job's location." is a yes,
    // "I do not live and not willing to relocate…" is a no. Only when exactly one choice reads that way.
    if (first === "yes" || first === "no") {
      const NEG = /\b(not|no|don'?t|do not|cannot|can'?t|unable|won'?t|never)\b/;
      const POS = /\b(i am|i'm|i will|i can|i currently|i have|willing|able|open to|happy to)\b/;
      const pool = T.map((t, k) => [t, k]).filter(([t]) => first === "no" ? NEG.test(t) : POS.test(t) && !NEG.test(t));
      if (first === "no" && pool.length === 1) return pool[0][1];
      if (first === "yes" && pool.length >= 1) {
        // "I currently live there" and "I am willing to relocate" are both a yes: prefer the one the question is about.
        // Several ways to say yes ("I currently live there" / "I am willing to relocate"): only willingness is
        // always true of a saved yes, so that one; otherwise nothing is guessed.
        const want = pool.length > 1 ? pool.filter(([t]) => /willing|open to/.test(t)) : [];
        if (want.length === 1) return want[0][1];
        if (pool.length === 1) return pool[0][1];
      }
    }
    i = T.findIndex((t) => t.startsWith(v) || v.startsWith(t) && t.length > 2);
    if (i >= 0) return i;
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
  // An answer button that is also a form's submit button (Ashby's Yes/No): click it with the form's submit held back.
  function safePress(btn) {
    const form = btn.form || btn.closest("form");
    const hold = (e) => { e.preventDefault(); e.stopImmediatePropagation(); };
    if (form) form.addEventListener("submit", hold, true);
    try { press(btn); } finally { if (form) form.removeEventListener("submit", hold, true); }
  }
  function press(el) {
    for (const t of ["pointerdown", "mousedown", "pointerup", "mouseup"]) el.dispatchEvent(new MouseEvent(t, { bubbles: true, composed: true, cancelable: true, view: window }));
    el.click();
  }
  function choose(input) {
    // Custom-styled radios hide the real input; clicking its label is what the page expects.
    const lab = (input.id && document.querySelector(`label[for="${CSS.escape(input.id)}"]`)) || input.closest("label");
    if (lab && shown(lab)) lab.click(); else input.click();
    if (!input.checked) { input.checked = true; input.dispatchEvent(new Event("input", { bubbles: true, composed: true })); input.dispatchEvent(new Event("change", { bubbles: true, composed: true })); }
    return input.checked;
  }
  const listOptions = (within) => [...(within ? within.querySelectorAll.bind(within) : (q) => deepAll(q))('[role="option"], [class*="select__option"], [class*="option"][id*="option"], [data-automation-id="promptOption"], spl-select-option')].filter((o) => shown(o) && textOf(o));
  // The list a dropdown button opened: the element its aria-controls names (Workday), else any open list.
  const ownList = (btn) => { const id = btn && btn.getAttribute && btn.getAttribute("aria-controls"); const ul = id && idIn(btn, id); return ul && shown(ul) ? ul : null; };
  // Choosing an option: the page's own click handler when it has one (React lists ignore synthetic mouse events), else a click.
  function pick(opt) {
    const target = opt.closest("li") || opt;
    if (!rcall(target, "onClick", { preventDefault() {}, stopPropagation() {}, target, currentTarget: target }) && !rcall(opt, "onClick", { preventDefault() {}, stopPropagation() {}, target: opt, currentTarget: opt })) press(opt);
  }
  // place: the answer is a place (city, location), where the first suggestion for the same city is a fair pick.
  async function comboPick(el, value, typed, place) {
    el.scrollIntoView({ block: "center" });
    el.focus();
    const ctl = el.closest('[class*="control"], [class*="Control"]') || el;
    press(ctl);
    const search = async (q) => {
      setNative(el, q);
      rcall(el, "onChange", { target: el, currentTarget: el, preventDefault() {} });
      // Suggestions often come from a server: wait for them (up to ~3 s), not a fixed pause.
      for (let i = 0; i < 15; i++) { await wait(200); const o = listOptions(ownList(el)).filter((x) => textOf(x)); if (o.length) { await wait(150); return listOptions(ownList(el)).filter((x) => textOf(x)); } }
      return [];
    };
    let opts;
    if (typed) {
      opts = await search(value);
      // "Long Beach, CA" may find nothing where "Long Beach" finds "Long Beach, California, United States".
      const head = String(value).split(",")[0].trim();
      if (!opts.length && head && head !== String(value).trim()) opts = await search(head);
    } else {
      el.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", keyCode: 40, bubbles: true, composed: true }));
      await wait(350);
      opts = listOptions(ownList(el)).filter((x) => textOf(x));
    }
    const texts = opts.map(textOf);
    let k = bestOption(texts, value, CTX);
    // Only a place may fall back to a suggestion that isn't the same answer: for anything else (a veteran status, a
    // Yes/No), the first search result is just whatever contains the typed letters, so nothing is chosen.
    if (k < 0 && typed && place && opts.length) {
      // A place: the suggestion naming the same city (and state, written either way) wins; else the first one.
      const [city, st] = String(value).split(",").map((x) => norm(x));
      const stName = st && US_STATES[st.toUpperCase()] ? norm(US_STATES[st.toUpperCase()]) : st;
      k = texts.findIndex((t) => norm(t).startsWith(city) && (!st || norm(t).includes(st) || norm(t).includes(stName)));
      if (k < 0) k = texts.findIndex((t) => norm(t).startsWith(city));
      if (k < 0 && opts.length === 1) k = 0;
    }
    if (k < 0) {
      closeList(el);
      el.blur();
      return { ok: false, options: texts.slice(0, 40) };
    }
    pick(opts[k]);
    await wait(200);
    if (el.getAttribute("aria-expanded") === "true") closeList(el);
    el.blur();
    return { ok: true, text: texts[k] };
  }
  const closeList = (el) => {
    for (const t of [el, document.activeElement, document.body]) t && t.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", keyCode: 27, bubbles: true, composed: true }));
    // Some lists ignore Escape and close only when their box is pressed again.
    if (el && el.getAttribute && el.getAttribute("aria-expanded") === "true") { press(el); if (el.tagName === "INPUT") el.blur(); }
  };
  async function listboxOpen(el) {
    el.scrollIntoView({ block: "center" });
    if (el.getAttribute("aria-expanded") !== "true") press(el);
    for (let i = 0; i < 10; i++) { await wait(120); if (listOptions(ownList(el)).length) break; }
    return listOptions(ownList(el));
  }
  async function listboxPick(el, value) {
    // Already showing the answer: "United States" on the box itself, or a phone code picker showing "+1" for it. A web
    // component's picker button can hold its whole option list, so its first line and the text beside it count too.
    const beside = el.parentElement ? (el.parentElement.innerText || "").replace(/\s+/g, " ").trim() : "";
    const shows = [textOf(el), beside, ...(el.innerText || "").split("\n").filter((x) => x.trim()).slice(0, 1)].map(norm).filter((t) => t && t.length < 60);
    // SmartRecruiters' phone field keeps {"country":"US", ...} on the component itself.
    for (let h = el.getRootNode().host, i = 0; h && i < 4; h = h.getRootNode().host, i++) {
      const m = /"country"\s*:\s*"([A-Z]{2})"/.exec(h.getAttribute("value") || "");
      if (m && m[1] === "US") shows.push("+1");
    }
    if (shows.some((t) => t === norm(value) || (/^\+1$/.test(t) && /^united states/i.test(value)))) return { ok: true, text: /^united states/i.test(value) ? "United States (+1)" : shows[0] };
    const opts = (await listboxOpen(el)).filter((o) => textOf(o));
    const texts = opts.map(textOf);
    const k = bestOption(texts, value, CTX);
    if (k < 0) { closeList(el); return { ok: false, options: texts.slice(0, 40) }; }
    pick(opts[k]);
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
    el.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", keyCode: 40, bubbles: true, composed: true }));
    await wait(300);
    const texts = listOptions(ownList(el)).map(textOf).filter(Boolean).slice(0, 40);
    closeList(el);
    el.blur();
    return texts;
  }

  // ---------- Workday ----------
  // Each Workday question sits in a container whose data-automation-id starts with "formField-".
  const IS_WD = /myworkdayjobs\.com|myworkdaysite\.com|\.workday\.com/.test(location.host) || !!document.querySelector('[data-automation-id^="formField-"]');
  // Date parts: Workday's month/day/year boxes step with the arrow keys, so set one below the target and step up.
  async function datePart(input, n) {
    if (!input || !n) return;
    input.focus();
    setNative(input, String(n - 1));
    keydown(input, "ArrowUp", 38);
    if (String(input.value).replace(/^0/, "") !== String(n)) setNative(input, String(n).padStart(input.maxLength === 2 ? 2 : 1, "0"));
    input.click();
    await wait(60);
  }
  // What a Workday picker holds: its chips' text, or at least how many, from the line Workday keeps for screen
  // readers ("2 items selected") when the chips are drawn differently.
  function wdSelected(it) {
    const chips = [...it.box.querySelectorAll('[data-automation-id="selectedItemList"] li, [data-automation-id="selectedItem"], [data-automation-id^="selectedItem"]:not([data-automation-id="selectedItemList"])')]
      .map((c) => (c.getAttribute("aria-label") || textOf(c)).replace(/,?\s*press delete to clear value\.?$/i, "").replace(/^\s*[×x✕]\s*/, "").trim()).filter(Boolean);
    const uniq = [...new Set(chips)];
    const line = textOf(it.box.querySelector('[data-automation-id="promptAriaInstruction"]'));
    const m = /(\d+)\s+items?\s+selected/i.exec(line);
    const count = Math.max(uniq.length, m ? +m[1] : 0);
    return { count, texts: uniq };
  }
  // Searchable dropdowns (school, field of study, how you heard, phone country code): Workday searches on Tab.
  async function wdSearchPick(it, value) {
    const input = it.el;
    const selected = () => { const w = wdSelected(it); return w.count ? (w.texts.join(", ") || String(value)) : ""; };
    input.scrollIntoView({ block: "center" });
    input.focus();
    setNative(input, String(value));
    if (!rcall(input, "onKeyDown", { key: "Tab", keyCode: 9, target: { value: String(value) }, preventDefault() {}, stopPropagation() {} })) keydown(input, "Enter", 13);
    for (let i = 0; i < 8 && !selected(); i++) await wait(120);
    if (selected()) return { ok: true, text: selected() };
    // Several matches: choose the closest one from the list that opened (Workday puts it at the end of the page,
    // tied to this field by data-associated-widget).
    const own = wdPopup(it);
    const opts = listOptions(own || undefined).filter((o) => !it.box.contains(o)).filter((o) => o.getAttribute("data-automation-id") === "promptOption" || o.getAttribute("role") === "option");
    const texts = opts.map((o) => o.getAttribute("data-automation-label") || textOf(o));
    let k = bestOption(texts, value, CTX);
    if (k < 0) k = closestOption(texts, value);
    if (k >= 0) await wdChoose(it, opts[k], k, selected);
    if (!selected()) wdClose(it);
    else if (wdPopup(it)) wdClose(it);
    return selected() ? { ok: true, text: selected() } : { ok: false, options: texts.slice(0, 40) };
  }
  // A Workday box that holds several choices (skills): adds each one Workday lists under that exact name (or a
  // variant such as "Java (Programming Language)"), one at a time. Choices already there stay; nothing is removed.
  async function wdAddMany(it, values) {
    const chips = () => { const w = wdSelected(it); return w.texts.length >= w.count ? w.texts : w.texts.concat(Array(w.count - w.texts.length).fill("")); };
    const key = (t) => norm(t).replace(/\s*\(.*\)\s*$/, "").replace(/[^a-z0-9+#]+/g, "");
    const have = new Set(chips().map(key));
    let added = 0;
    for (const v of values) {
      if (S.stop) break;
      if (have.has(key(v))) continue;
      const before = chips().length;
      const input = it.el;
      input.scrollIntoView({ block: "center" });
      input.focus();
      setNative(input, String(v));
      if (!rcall(input, "onKeyDown", { key: "Tab", keyCode: 9, target: { value: String(v) }, preventDefault() {}, stopPropagation() {} })) keydown(input, "Enter", 13);
      for (let i = 0; i < 8 && chips().length === before; i++) await wait(120);
      if (chips().length === before) {
        // A list of matches opened: only the same skill counts ("Java" never becomes "JavaScript").
        const pop = wdPopup(it);
        const opts = listOptions(pop || undefined).filter((o) => !it.box.contains(o)).filter((o) => o.getAttribute("data-automation-id") === "promptOption" || o.getAttribute("role") === "option");
        const texts = opts.map((o) => o.getAttribute("data-automation-label") || textOf(o));
        // Also "React" ↔ "React.js" and "AWS" ↔ "Amazon Web Services (AWS)".
        const same = (t) => key(t) === key(v) || key(t).replace(/js$/, "") === key(v).replace(/js$/, "") && (/js$/i.test(t) || /js$/i.test(v))
          || ((/\(([^)]+)\)\s*$/.exec(t) || [])[1] || "").toLowerCase() === String(v).toLowerCase();
        const k = texts.findIndex(same);
        if (k >= 0) await wdChoose(it, opts[k], k, () => chips().length > before);
        if (chips().length === before) wdClose(it);
      }
      setNative(input, "");
      if (chips().length > before) { added++; have.add(key(v)); }
      await wait(D.fast ? 30 : 150);
    }
    if (wdPopup(it)) wdClose(it);
    const now = chips().filter(Boolean).length ? chips().filter(Boolean) : chips().map((_, i) => values[i] || "");
    return now.length ? { ok: true, text: now.length > 4 ? `${now.slice(0, 4).join(", ")} and ${now.length - 4} more` : now.join(", "), added } : { ok: false, note: "Workday didn't list your skills under the same names. Add them on the page." };
  }
  // The popup list belonging to a Workday searchable field.
  function wdPopup(it) {
    const box = it.box && it.box.querySelector('[data-automation-id="multiSelectContainer"]');
    const id = box && box.id;
    const tied = id && document.querySelector(`[data-associated-widget="${CSS.escape(id)}"]`);
    return (tied && (tied.closest('[data-automation-widget="wd-popup"]') || tied)) || document.querySelector('[data-automation-widget="wd-popup"]');
  }
  // Selects one option of that popup. Workday's rows react to different things across tenants and versions (the
  // radio's own click, a full press on the row, the row's handler, or the keyboard), so each is tried in turn and
  // the field is checked after every try.
  async function wdChoose(it, opt, index, selected) {
    const row = opt.closest('[data-automation-id="promptLeafNode"]') || opt;
    const radio = opt.querySelector('input[type="radio"], input[type="checkbox"]') || row.querySelector('input[type="radio"], input[type="checkbox"]');
    opt.scrollIntoView({ block: "nearest" });
    const tries = [
      () => radio && radio.click(),
      () => press(opt),
      () => press(row),
      () => rcall(opt, "onClick", { preventDefault() {}, stopPropagation() {}, target: opt, currentTarget: opt }) || rcall(row, "onClick", { preventDefault() {}, stopPropagation() {}, target: row, currentTarget: row }),
      () => radio && rcall(radio, "onChange", { target: Object.assign(radio, { checked: true }), currentTarget: radio, preventDefault() {}, stopPropagation() {} }),
      async () => {
        // The keyboard: down to the option, then Enter.
        it.el.focus();
        for (let i = 0; i <= index; i++) { keydown(it.el, "ArrowDown", 40); await wait(30); }
        keydown(it.el, "Enter", 13);
      },
    ];
    for (const t of tries) {
      await t();
      for (let i = 0; i < 4; i++) { await wait(80); if (selected()) return true; }
    }
    return false;
  }
  // Closes the popup without choosing: Escape first; Workday's own way of dismissing it last.
  function wdClose(it) {
    closeList(it.el);
    it.el.blur && it.el.blur();
    const p = wdPopup(it);
    if (p && p.isConnected && shown(p)) { press(document.body); }
  }
  // The option sharing the most words with the answer, then the fewest extra words, then the first listed:
  // "Computer Science" → "Computer Science (Software)" rather than "Math & Computer Science".
  function closestOption(texts, value) {
    const w = (t) => norm(t).split(/[^a-z0-9]+/).filter(Boolean);
    const want = w(value);
    if (!want.length) return -1;
    let best = -1, score = -1;
    texts.forEach((t, i) => {
      const have = w(t);
      const common = want.filter((x) => have.includes(x)).length;
      if (common < Math.ceil(want.length * 0.6)) return;
      const startsWith = norm(t).startsWith(norm(value)) ? 1 : 0;
      const sc = common * 100 + startsWith * 50 - (have.length - common);
      if (sc > score) { score = sc; best = i; }
    });
    return best;
  }
  // The resume drop zone: hand the file to the zone's own drop handler, else to its file input.
  function dropFile(zone, input, file) {
    const dt = new DataTransfer();
    dt.items.add(file);
    if (zone && rcall(zone, "onDrop", { dataTransfer: dt, preventDefault() {}, stopPropagation() {} })) return true;
    if (!input) return false;
    input.files = dt.files;
    input.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    input.dispatchEvent(new Event("change", { bubbles: true, composed: true }));
    return true;
  }
  // Headings of the numbered repeating blocks ("Work Experience 2", "Education 1"), whatever tag the site uses for
  // them (h3, h4, a div, a legend…): the innermost element whose own text is exactly that.
  const BLOCK = /^(work experience|employment( history)?|work history|experience|education)\s*\d+$/i;
  function blockHeadings(re) {
    const out = [];
    for (const n of document.querySelectorAll("h1,h2,h3,h4,h5,h6,legend,label,span,div,p,[role=heading]")) {
      const t = textOf(n);
      if (t.length > 40 || !BLOCK.test(t) || (re && !re.test(t))) continue;
      if ([...n.children].some((c) => BLOCK.test(textOf(c)))) continue; // an outer wrapper of the same text
      if (n.closest("#ca-pill")) continue;
      out.push(n);
    }
    return out;
  }
  // The whole block a heading starts: its widest ancestor that holds no other numbered heading.
  function blockOf(h, all) {
    let box = h;
    for (let n = h.parentElement; n && n !== document.body; n = n.parentElement) {
      if (all.some((o) => o !== h && n.contains(o))) break;
      box = n;
    }
    return box;
  }
  let BLOCKS = null; // [{ title, box }] for this pass; rebuilt after blocks are added
  function blocks() {
    if (!BLOCKS) { const hs = blockHeadings(); BLOCKS = hs.map((h) => ({ title: textOf(h), box: blockOf(h, hs) })); }
    return BLOCKS;
  }
  // The numbered block a field sits in, e.g. "Work Experience 2", or "" outside them.
  function sectionOf(el) {
    const b = blocks().find((x) => x.box !== el && x.box.contains(el));
    return b ? b.title : "";
  }
  // Opens one more Work Experience / Education block when the page has fewer than the profile holds (at most three
  // of each kind; nothing else is ever added). Returns how many it opened. A button that didn't add a block is never
  // pressed again, so a page we misread can't fill up with empty blocks.
  const PRESSED = new Map();
  function addSections() {
    if (!IS_WD) return 0;
    let added = 0;
    const kinds = [["experience", /experience|employment|work history/i, (D.experience || []).length], ["education", /^education/i, (D.education || []).length]];
    for (const [kind, re, want] of kinds) {
      const have = blockHeadings(re).filter(shown).length;
      const last = PRESSED.get(kind);
      if (last !== undefined && have <= last) { PRESSED.set(kind, Infinity); continue; } // the last press added nothing
      if (last === Infinity || have >= Math.min(want, 3)) continue;
      const btn = [...document.querySelectorAll('button, [role="button"]')].find((b) => {
        if (!shown(b)) return false;
        const t = (b.getAttribute("aria-label") || textOf(b)).trim();
        if (!/^add( another)?\b/i.test(t)) return false;
        if (re.test(t)) return true;
        // A bare "Add" belongs to the section it sits in: Workday names it (workExperienceSection, educationSection),
        // or its title (any tag) is the first text in it.
        const group = b.closest('[role="group"], section, fieldset, [data-automation-id*="ection"]');
        if (!group) return false;
        const aid = (group.getAttribute("data-automation-id") || "").replace(/([a-z])([A-Z])/g, "$1 $2");
        if (aid && re.test(aid)) return true;
        const title = [...group.querySelectorAll("h2, h3, h4, legend, [role=heading], div, span, p")].find((n) => n.children.length === 0 && textOf(n));
        return !!title && re.test(textOf(title)) && !BLOCK.test(textOf(title));
      });
      if (!btn) continue;
      // One block per pass: the page re-renders after each, and the caller looks again.
      PRESSED.set(kind, have);
      press(btn);
      added++;
    }
    if (added) BLOCKS = null;
    return added;
  }
  // Answers for a field inside a numbered Work Experience or Education block, from that entry of the profile.
  function sectionAnswer(section, label, kind) {
    const m = /(\d+)\s*$/.exec(section);
    const i = m ? +m[1] - 1 : 0;
    const l = norm(label);
    if (/experience|employment|work history/i.test(section)) {
      const x = (D.experience || [])[i];
      if (!x) return null; // a block your profile has no entry for (often added by the site's own resume reader): leave it
      if (/job title|^title|position|role$/.test(l)) return x.title;
      if (/company|employer|organi[sz]ation/.test(l)) return x.company;
      if (/^location|city/.test(l)) return x.location || undefined;
      if (/currently work|current(ly)? (employed|role|job)|i work here/.test(l)) return /present|current|now/i.test(x.end || "") ? "Yes" : "No";
      if (/role description|description|responsibilit|summary|duties/.test(l)) return x.description || undefined;
      if (/^from|start/.test(l)) return { date: monthYear(x.start) };
      if (/^to\b|^to$|end/.test(l)) return { date: monthYear(x.end) };
      return null;
    }
    if (/education/i.test(section)) {
      const x = (D.education || [])[i];
      if (!x) return null;
      if (/school|university|college|institution/.test(l)) return x.school;
      if (/degree/.test(l)) return x.degree;
      // No field saved, but the degree says it ("M.S. in Computer Science", "B.Tech, Electronics").
      if (/field of study|major|discipline|area of study/.test(l)) return x.field || ((/\b(?:in|of)\s+(.+)$|,\s*(.+)$/i.exec(x.degree || "") || []).slice(1).find(Boolean) || null);
      if (/^from|start|first year/.test(l)) return x.start ? { date: monthYear(x.start) } : null;
      if (/last year|^to\b|^to$/.test(l) && /year attended/.test(l)) return { date: monthYear(x.end) };
      if (/^to\b|^to$|end|graduat|actual or expected/.test(l)) return { date: monthYear(x.end) };
      if (/gpa|grade/.test(l)) return x.gpa || null;
      return null;
    }
    return undefined;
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
  function boxLabel(box) {
    for (const c of box.querySelectorAll("label, legend")) { const t = textOf(c); if (t) return t; }
    return box.getAttribute("aria-label") || "";
  }
  function discover() {
  const items = [];
  const seen = new Set();
  // Workday's own field shapes first; anything they don't cover falls through to the general rules below.
  if (IS_WD) {
    for (const box of document.querySelectorAll('[data-automation-id^="formField-"]')) {
      if (!shown(box) || box.parentElement && box.parentElement.closest('[data-automation-id^="formField-"]')) continue;
      const inputs = [...box.querySelectorAll("input, textarea, select")];
      const label = boxLabel(box);
      const required = /\*/.test(label) || inputs.some((x) => x.required || x.getAttribute("aria-required") === "true");
      if (box.querySelector('input[type="password"]')) { inputs.forEach((x) => seen.add(x)); continue; }
      const multi = box.querySelector('[data-automation-id="multiSelectContainer"]');
      if (multi) {
        const input = multi.querySelector("input") || box.querySelector("input");
        if (input) { inputs.forEach((x) => seen.add(x)); items.push({ kind: "wdsearch", el: input, box, label, required }); continue; }
      }
      const part = (name, id) => box.querySelector(`input[aria-label="${name}"], input[data-automation-id="dateSection${name}-input"], input[data-automation-id*="${id}"]`);
      const y = part("Year", "Year");
      if (y) {
        inputs.forEach((x) => seen.add(x));
        items.push({ kind: "date", el: box, parts: { m: part("Month", "Month"), d: part("Day", "Day"), y }, label, required });
        continue;
      }
      const zone = box.querySelector('[data-automation-id="file-upload-drop-zone"]');
      if (zone) {
        const fin = box.querySelector('input[type="file"]');
        inputs.forEach((x) => seen.add(x));
        items.push({ kind: "file", el: fin || zone, zone, label: label || "Resume", required, cover: /cover/i.test(label + " " + (box.getAttribute("data-automation-id") || "")) });
      }
    }
  }
  // Yes/No button pairs keep their answer in a hidden checkbox: the buttons are the question, not the checkbox.
  for (const holder of document.querySelectorAll('[class*="yesno"], [class*="YesNo"], [class*="yes-no"]')) for (const x of holder.querySelectorAll("input")) seen.add(x);
  const all = deepAll('input, textarea, select, [role="radiogroup"], [role="combobox"]');
  for (const el of all) {
    if (seen.has(el)) continue;
    const tag = el.tagName;
    const type = (el.type || "").toLowerCase();
    if (tag === "INPUT" && ["hidden", "submit", "button", "password", "image", "reset", "search"].includes(type)) continue;
    if (el.disabled || el.closest("#ca-pill")) continue;
    if (type === "radio" || type === "checkbox") {
      const name = el.name;
      const group = name ? [...rootOf(el).querySelectorAll(`input[name="${CSS.escape(name)}"]`)] : [el];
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
      let btns = [...el.querySelectorAll('[role="radio"], button')].filter(shown);
      // A web component's group whose radios sit outside its shadow root (<spl-radio-group><spl-radio>…).
      const host = el.getRootNode().host;
      if (!btns.length && host) btns = [...host.querySelectorAll('[role="radio"]')].filter(shown);
      if (!btns.length || (el.querySelector("input") && !host)) continue;
      btns.forEach((b) => b.querySelectorAll && [...b.querySelectorAll("input")].forEach((x) => seen.add(x)));
      if (host) deepAll("input", host).forEach((x) => seen.add(x));
      const opts = btns.map((b) => textOf(b) || b.getAttribute("label") || b.getAttribute("value") || "");
      const glabel = hostQuestion(el) || ownLabel(el) || questionLabel(el, new Set(opts.map(norm)), [el, ...btns]);
      items.push({ kind: "buttons", el, inputs: btns, options: opts, label: glabel, required: el.getAttribute("aria-required") === "true" || !!(host && host.hasAttribute("required")) || /^\*/.test(glabel) });
      continue;
    }
    if (type === "file") {
      seen.add(el);
      const label = labelOf(el);
      items.push({ kind: "file", el, label: label || "Resume", required: isRequired(el, label), cover: /cover/i.test(label + " " + el.name + " " + el.id),
        // Ashby's and Lever's "Autofill from resume" box reads the file to fill the form itself; it isn't where the
        // application's resume goes.
        parser: /autofill|auto-fill|parse|import from resume|upload.*to autofill/i.test(label + " " + (el.closest("[class]") || el).className) || inHost(el, /apply-with-resume|resume-?pars/i) });
      continue;
    }
    if (!shown(el) && !(el.getAttribute("role") === "combobox" && shown(el.parentElement))) continue;
    // A hidden copy a dropdown keeps only for the browser's "required" check (Greenhouse): not a question of its own.
    if (tag === "INPUT" && el.getAttribute("aria-hidden") === "true" && el.tabIndex < 0) { seen.add(el); continue; }
    seen.add(el);
    const label = labelOf(el);
    // A dropdown drawn as a box that opens a list (Rippling, many React forms): not typed into, chosen from.
    if (el.getAttribute("role") === "combobox" && tag !== "INPUT") {
      items.push({ kind: "listbox", el, label: label.replace(/\bselect\.\.\.?$/i, "").trim(), required: isRequired(el, label) });
      continue;
    }
    // A text box that suggests as you type (city, school): a suggestion has to be chosen for the answer to count.
    const suggests = tag === "INPUT" && (el.getAttribute("aria-autocomplete") === "list" || el.getAttribute("aria-haspopup") === "listbox");
    const combo = (el.getAttribute("role") === "combobox" || suggests) && tag === "INPUT";
    items.push({ kind: tag === "SELECT" ? "select" : combo ? "combo" : "text", el, label, required: isRequired(el, label), long: tag === "TEXTAREA", suggests });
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
    // The question's title is a label for the hidden checkbox that stores the answer (Ashby), not for the buttons.
    const hidden = holder.querySelector("input");
    if (hidden) { seen.add(hidden); for (let j = items.length - 1; j >= 0; j--) if (items[j].el === hidden || (items[j].inputs || []).includes(hidden)) items.splice(j, 1); }
    const entry = holder.closest('[class*="field-entry"], [class*="fieldEntry"], [class*="FieldEntry"], fieldset') || holder.parentElement;
    const titleEl = (hidden && hidden.name && document.querySelector(`label[for="${CSS.escape(hidden.name)}"]`)) || (entry && entry.querySelector("label, legend"));
    const label = (titleEl && textOf(titleEl)) || questionLabel(holder, new Set(opts.map(norm)), [holder, ...btns]);
    const required = !!(titleEl && (/required/i.test(titleEl.className) || /\*\s*$/.test(titleEl.textContent || ""))) || !!(hidden && hidden.required) || isRequired(holder, label);
    items.push({ kind: "buttons", el: holder, inputs: btns, hidden, options: opts, label: label.replace(/\*\s*$/, "").trim(), required });
  }
  items.sort((a, b) => (a.el.compareDocumentPosition(b.el) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1));
  BLOCKS = null;
  for (const it of items) it.section = sectionOf(it.el);
  return items;
  }
  let items = discover();
  const REDO = new Set(); // indexes of items the page wiped or redrew, filled again under a new entry
  const redoSet = () => REDO;

  const S = { state: "running", i: 0, total: items.length, current: "", fields: [], submit: false, formFound: items.length > 0, url: location.href, stop: false, started: new Date().toISOString(), heading: textOf(document.querySelector("h2, h1") || document.body).slice(0, 60) };
  window.__ca = S;
  const byId = new Map();

  // What a choice question is about, for telling apart several kinds of "Yes" (which visa).
  let CTX = "";
  // ---------- fill one item ----------
  async function apply(it, value, f) {
    const v = value;
    CTX = /sponsor|visa|work authori|immigration|work permit/.test(norm(f.label)) ? (saved("visa_status") || D.visaStatus || "") : "";
    if (it.kind === "date") {
      const d = v && v.date ? v.date : monthYear(v);
      if (!d) return { ok: false };
      const { m, d: day, y } = it.parts;
      if (m && !d.month) return { ok: false, note: "Only the year is known for this date" };
      if (m) await datePart(m, d.month);
      if (day) await datePart(day, 1);
      await datePart(y, d.year);
      const shownText = [m && m.value, day && day.value, y.value].filter(Boolean).join("/");
      return String(y.value) === String(d.year) ? { ok: true, text: shownText } : { ok: false, note: "The page didn't take the date. Enter it yourself." };
    }
    if (it.kind === "wdsearch" && v && Array.isArray(v.skills)) return wdAddMany(it, v.skills);
    // A date picker drawn as a text box (Ashby's "Pick date…", react-datepicker): it takes MM/DD/YYYY, not words.
    if (it.kind === "text" && typeof v === "string" && isDatePicker(it.el)) {
      const d = monthYear(v);
      if (!d) return { ok: false, note: "This box takes a date. Pick one on the page." };
      const mm = String(d.month || 1).padStart(2, "0");
      // A month with no day: the first weekday of that month.
      let day = 1; const wd = new Date(d.year, (d.month || 1) - 1, 1).getDay(); if (wd === 0) day = 2; else if (wd === 6) day = 3;
      const text = `${mm}/${String(day).padStart(2, "0")}/${d.year}`;
      it.el.focus(); setNative(it.el, ""); setNative(it.el, text); rcall(it.el, "onChange", { target: it.el, currentTarget: it.el });
      keydown(it.el, "Enter", 13); it.el.blur();
      await wait(150);
      return it.el.value ? { ok: true, text: it.el.value } : { ok: false, note: "The page didn't take the date. Pick one on the page." };
    }
    if (v && typeof v === "object") return { ok: false };
    if (it.kind === "wdsearch") return wdSearchPick(it, String(v));
    // A state given as "CA" on a list of full names (or the other way round).
    if (it.kind !== "text" && /^[A-Z]{2}$/.test(String(v)) && US_STATES[v]) {
      const r = await apply(it, US_STATES[v], f);
      if (r.ok) return r;
    }
    if (it.kind === "text") {
      typeInto(it.el, String(v));
      return { ok: true, text: String(v) };
    }
    if (it.kind === "select") {
      const opts = [...it.el.options].filter((o) => o.value !== "");
      const k = bestOption(opts.map((o) => o.text), v, CTX);
      if (k < 0) return { ok: false, options: opts.map((o) => o.text).slice(0, 40) };
      setNative(it.el, opts[k].value); it.el.blur();
      return { ok: true, text: opts[k].text };
    }
    if (it.kind === "combo") return comboPick(it.el, String(v), it.suggests || /location|city|school|university|college/i.test(f.label), /location|city|where .*(based|live|located)|town|address/i.test(f.label));
    if (it.kind === "listbox") return listboxPick(it.el, String(v));
    if (it.kind === "radio" || it.kind === "buttons") {
      const k = bestOption(it.options, v, CTX);
      if (k < 0) return { ok: false, options: it.options };
      if (it.kind === "radio") choose(it.inputs[k]);
      else if (!rcall(it.inputs[k], "onClick", { nativeEvent: new MouseEvent("click") })) safePress(it.inputs[k]);
      await wait(150);
      const b = it.inputs[k];
      const ok = it.kind === "radio" ? it.inputs[k].checked : b.getAttribute("aria-pressed") === "true" || b.getAttribute("aria-checked") === "true" || /selected|active|checked/i.test(b.className) || (it.hidden && it.hidden.type === "checkbox" && it.hidden.checked === /^yes/i.test(it.options[k]));
      return ok ? { ok: true, text: it.options[k] } : { ok: false, options: it.options, note: "The page didn't accept the choice. Pick it yourself." };
    }
    if (it.kind === "multi") {
      // Whole choices first: a choice may itself contain commas ("…end to end, including testing, monitoring…").
      const nv = norm(v);
      const whole = it.options.map((o, k) => [norm(o), k]).filter(([o]) => o.length > 2 && nv.includes(o));
      if (whole.length) {
        const picked = [];
        for (const [, k] of whole) { if (!it.inputs[k].checked) choose(it.inputs[k]); picked.push(it.options[k]); }
        return { ok: true, text: picked.join(", ") };
      }
      const parts = String(v).split(/\s*(?:\|\||;|,)\s*/);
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
      if (it.el.value && it.el.value.trim() && !/^(search|select\.?\.?\.?)$/i.test(it.el.value.trim())) return it.el.value.trim();
      const box = it.el.closest('[class*="container"], [class*="Container"]') || it.el.parentElement.parentElement;
      const sv = box && box.querySelector('[class*="single-value"], [class*="singleValue"], [class*="multi-value"]');
      return sv ? textOf(sv) : "";
    }
    if (it.kind === "listbox") { const t = textOf(it.el); return t && !/^(select one|select|select\.\.\.|choose( one)?|choose\.\.\.|--)$/i.test(t) ? t : ""; }
    if (it.kind === "wdsearch") { const w = wdSelected(it); return w.count ? (w.texts.join(", ") || `${w.count} selected`) : ""; }
    if (it.kind === "date") { const p = it.parts; return p.y && p.y.value ? [p.m && p.m.value, p.d && p.d.value, p.y.value].filter(Boolean).join("/") : ""; }
    if (it.kind === "buttons") { const on = it.inputs.find((b) => b.getAttribute("aria-checked") === "true" || b.getAttribute("aria-pressed") === "true" || /selected|active|checked/i.test(b.className)); return on ? textOf(on) : ""; }
    return "";
  }

  // Waits until the page stops changing: no element added, removed or re-rendered for a short while (or `max`
  // passes). Answers that change the form (a Country, a Yes that opens follow-up questions) are followed by this, so
  // the next field is found in the page as it is after the change.
  function quiet(max) {
    const still = D.fast ? 120 : 350;
    return new Promise((resolve) => {
      let timer = null, done = false;
      const finish = () => { if (done) return; done = true; obs.disconnect(); clearTimeout(timer); clearTimeout(cap); resolve(); };
      const obs = new MutationObserver((list) => {
        if (list.every((m) => m.target.closest && m.target.closest("#ca-pill"))) return;
        clearTimeout(timer); timer = setTimeout(finish, still);
      });
      obs.observe(document.body, { childList: true, subtree: true });
      timer = setTimeout(finish, still);
      const cap = setTimeout(finish, max);
    });
  }
  // The same field across a redraw: its kind, label and block, and which of the fields alike it is.
  const keyOf = (x) => [x.kind, norm(x.label || ""), x.section || ""].join("|");
  function occKeys(list) { const c = new Map(); return list.map((x) => { const k = keyOf(x); const i = c.get(k) || 0; c.set(k, i + 1); return k + "#" + i; }); }
  // Fields only find "kept"/"filled" again when their box is gone or empty after the page changed.
  const lost = (it) => !it || !it.el || it.el.isConnected === false || (it.kind !== "file" && !hasValue(it));

  async function run() {
    // Workday: open the Work Experience / Education blocks the profile can fill, then look at the page again.
    let opened = 0;
    for (let r = 0; r < 6 && !S.stop; r++) { const a = addSections(); if (!a) break; opened += a; await wait(900); }
    if (opened) { items = discover(); S.total = items.length; S.formFound = items.length > 0; }
    const redo = REDO;
    for (let pass = 0, n = 0; pass < 3 && !S.stop; pass++) {
    for (; n < items.length && !S.stop; n++) {
      let it = items[n];
      // The page redrew this part of the form after an earlier answer (Workday rebuilds Address and Phone when the
      // Country changes): find the same field in the new page instead of filling a box that's no longer there.
      if (it.el && it.el.isConnected === false) {
        await wait(400);
        const fresh = discover();
        const before = items.slice(0, n).filter((x) => keyOf(x) === keyOf(it) && !redo.has(items.indexOf(x))).length; // the same label may appear twice
        const same = fresh.filter((x) => keyOf(x) === keyOf(it))[before];
        if (same) { items[n] = it = same; }
        else continue;
      }
      const id = "ca" + n;
      byId.set(id, it);
      it.el.setAttribute && it.el.setAttribute("data-ca-id", id);
      const label = (it.label || "").replace(/\s*\*+\s*$/, "").trim();
      const f = { id, label: label || (it.kind === "file" ? "Resume" : "Untitled field"), value: "", status: "skipped", required: !!it.required, kind: it.kind };
      if (it.section) f.section = it.section;
      let rule = it.kind === "file" ? { value: null, src: "" } : ruleFor(it.label, it.kind === "text" || it.kind === "date" ? "text" : "choice", it.section);
      // A checkbox is never ticked from a saved text answer that merely shares words with its label.
      if (it.kind === "check" && rule.src === "custom") rule = { value: null, src: "" };
      f.src = rule.src;
      if (rule.empty) { f.empty = true; f.akey = rule.key; }
      S.i = n; S.current = f.label; drawPill();
      let existing = it.kind === "file" ? "" : hasValue(it);
      // A box holding several choices (skills) is topped up, not skipped: what's there stays and the rest is added.
      if (existing && rule.value && Array.isArray(rule.value.skills)) existing = "";
      // A suggest-as-you-type box holding exactly what Career Agent typed earlier was never confirmed with a suggestion.
      if (existing && it.suggests && rule.value && typeof rule.value === "string" && existing.trim() === rule.value.trim()) existing = "";
      // A block the profile covers, holding something else that Career Agent never put there (Workday's own resume
      // reader often splits "School, Campus" into the wrong boxes): use the profile's entry instead, once.
      if (existing && it.section && rule.src === "section" && (it.kind === "text" || ((it.kind === "listbox" || it.kind === "select") && degreeLevel(existing) && degreeLevel(existing) !== degreeLevel(rule.value)))
          && typeof rule.value === "string" && rule.value
          && norm(existing) !== norm(rule.value) && !(it.el.hasAttribute && it.el.hasAttribute("data-ca-state"))) {
        existing = ""; f.note = `Replaced “${String(hasValue(it)).slice(0, 40)}” that the site had put here`;
      }
      // A block your profile has no entry for (the site's resume reader can add extra or repeated ones).
      if (it.section && rule.src === "section" && !rule.value) {
        const m = /(\d+)\s*$/.exec(it.section);
        const list = /education/i.test(it.section) ? D.education : D.experience;
        if (m && +m[1] > (list || []).length) f.note = `${it.section} isn't in your profile (the site may have added it): fill it in or delete the block`;
      }
      const slow = !existing;
      const redraws = /^country(\/region)?$|^country of residence$/.test(norm(label));
      if (slow) { it.el.scrollIntoView({ block: "center", behavior: D.fast ? "auto" : "smooth" }); mark(it.el, "active"); await wait(D.fast ? 40 : 420); }

      if (it.kind === "file") {
        if (it.cover) { f.status = it.required ? "needs" : "skipped"; f.note = "Cover letter: attach one yourself if you want"; }
        else if (it.parser && items.some((x) => x.kind === "file" && !x.parser && !x.cover)) { f.status = "skipped"; f.note = "The site's own resume reader: the resume goes in the Resume field instead"; }
        else if (D.file && !S.uploaded) {
          try {
            // Some forms keep the file box behind an "Attach resume" link (JazzHR and others): open it first.
            if (!it.zone && !shown(it.el)) {
              const group = it.el.closest(".form-group, fieldset, [class*=field], [class*=upload]") || it.el.parentElement;
              const reveal = group && [...group.querySelectorAll("a, button")].find((b) => shown(b) && /^(attach|upload|choose)\b.*(resume|cv|file)|^attach$/i.test(textOf(b)));
              if (reveal) { press(reveal); await wait(300); }
            }
            const bin = atob(D.file.b64);
            const bytes = new Uint8Array(bin.length);
            for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
            const file = new File([bytes], D.file.name, { type: D.file.mime });
            if (!dropFile(it.zone, it.el && it.el.tagName === "INPUT" ? it.el : null, file)) throw new Error("no file input");
            S.uploaded = true; f.status = "uploaded"; f.value = D.file.name;
          } catch (e) { f.status = "needs"; f.note = "Attach your resume yourself"; }
        } else if (!D.file) { f.status = it.required ? "needs" : "skipped"; f.note = "Attach your resume yourself"; }
        else f.status = "skipped";
        const vis = it.el.closest('[class*="upload"], [class*="Upload"], [class*="field"], fieldset') || it.el.parentElement;
        mark(vis, f.status === "needs" ? "needs" : "filled");
      } else if (existing && it.kind === "text" && D.phone && existing.replace(/\D/g, "") === String(D.phone).replace(/\D/g, "") && /[^\d]/.test(existing) && phoneSpecial(norm(it.label))) {
        // Exactly the full number Career Agent typed on an earlier fill, in a field that wants something else
        // (an extension, or the national number beside a country-code picker): correct our own mistake.
        const fix = phoneSpecial(norm(it.label));
        const v = fix.skip ? "" : fix.value;
        if (v !== existing) {
          it.el.focus(); setNative(it.el, v); it.el.dispatchEvent(new Event("input", { bubbles: true, composed: true })); it.el.dispatchEvent(new Event("change", { bubbles: true, composed: true })); it.el.blur();
          f.status = v ? "filled" : "skipped"; f.value = v; f.note = v ? "Corrected to the number without its country code" : "Cleared: this is the extension"; mark(it.el, v ? "filled" : "");
        } else { f.status = "kept"; f.value = existing.slice(0, 80); mark(it.el, "filled"); }
      } else if (existing) {
        f.status = "kept"; f.value = existing.slice(0, 80); mark(it.el, "filled");
      } else if (it.kind === "check" && CONSENT.test(norm(it.label + " " + (it.options || [])[0]))) {
        f.status = it.required ? "needs" : "skipped"; f.note = "Consent box: tick it yourself if you agree"; f.kind = "consent";
        mark(it.el, it.required ? "needs" : "filled");
      } else {
        const v = rule.value;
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
      // An answer that can change the form: let the page finish redrawing before the next field.
      if (f.status === "filled" && (it.kind !== "text" || redraws)) await quiet(redraws ? 2500 : 1200);
      else if (slow) await wait(D.fast ? 20 : 260);
    }
    // A second look, once the page is still: answers the page wiped or redrew are filled again, and questions that
    // appeared after an answer (a Yes that opens follow-ups) are filled too. At most two more rounds.
    if (S.stop || pass === 2) break;
    await quiet(D.fast ? 600 : 1500);
    const fresh = discover();
    const freshKeys = occKeys(fresh);
    const doneKeys = occKeys(items.filter((x, k) => !redo.has(k)));
    const byKey = new Map(freshKeys.map((k, i) => [k, fresh[i]]));
    const queue = [];
    items.forEach((x, k) => {
      if (redo.has(k)) return;
      const f = S.fields.find((y) => y.id === "ca" + k);
      if (!f || (f.status !== "filled" && f.status !== "kept") || f.by === "you") return;
      if (!lost(x)) return;
      const again = x.el && x.el.isConnected !== false ? x : byKey.get(occKeys(items.filter((y, j) => !redo.has(j)))[items.filter((y, j) => !redo.has(j)).indexOf(x)]);
      if (!again) return;
      redo.add(k);
      S.fields.splice(S.fields.indexOf(f), 1);
      queue.push(again);
    });
    const known = new Set(doneKeys);
    const inPage = new Set(items.map((x) => x.el));
    fresh.forEach((x, i) => { if (!known.has(freshKeys[i]) && !inPage.has(x.el)) queue.push(x); });
    if (!queue.length) break;
    items.push(...queue);
    S.total = items.length - redo.size;
    }
    // The panel lists fields in page order, refilled ones included.
    const pos = (f) => { const it = byId.get(f.id); return it && it.el && it.el.isConnected ? it.el : null; };
    S.fields.sort((a, b) => { const x = pos(a), y = pos(b); if (!x || !y || x === y) return 0; return x.compareDocumentPosition(y) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1; });
    S.submit = [...document.querySelectorAll("button,input[type=submit],a.btn,a[class*=button],a[id*=submit]")].some((b) => shown(b) && /submit|apply/i.test(b.innerText || b.value || ""));
    // Leave no list hanging open over the form.
    for (const c of document.querySelectorAll('[role="combobox"][aria-expanded="true"], [aria-haspopup="listbox"][aria-expanded="true"]')) closeList(c);
    if (document.activeElement && document.activeElement.blur && document.activeElement !== document.body) document.activeElement.blur();
    S.state = S.stop ? "stopped" : "done";
    S.current = "";
    drawPill();
    window.__caNext();
  }

  window.__caNext = () => {
    const f = S.fields.find((x) => x.status === "needs" && !x.seen) || S.fields.find((x) => x.status === "needs");
    if (!f) { const b = [...document.querySelectorAll("button,input[type=submit],a.btn,a[class*=button],a[id*=submit]")].find((b) => shown(b) && /submit|apply/i.test(b.innerText || b.value || "")); if (b) b.scrollIntoView({ block: "center", behavior: "smooth" }); return; }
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
    let fresh = null, freshKeys = null;
    for (const f of S.fields) {
      let it = byId.get(f.id);
      if (it && it.el && it.el.isConnected === false) {
        // The page replaced this box since it was filled: check the new one in its place.
        if (!fresh) { fresh = discover(); freshKeys = occKeys(fresh); }
        const k = +String(f.id).slice(2);
        const alive = items.filter((x, j) => !redoSet().has(j));
        const key = occKeys(alive)[alive.indexOf(items[k])];
        const again = key && fresh[freshKeys.indexOf(key)];
        if (again) { byId.set(f.id, again); it = again; again.el.setAttribute && again.el.setAttribute("data-ca-id", f.id); }
      }
      if (!it || !it.el || !it.el.isConnected) continue;
      if (it.kind === "file") {
        const has = it.zone ? !!(it.zone.closest('[data-automation-id^="formField-"]') || it.zone.parentElement).querySelector('[data-automation-id="file-upload-successful"], [data-automation-id="file-upload-item"]') || !!(it.el.files && it.el.files.length) : !!(it.el.files && it.el.files.length);
        if (f.status === "uploaded" && !has) { f.status = it.required ? "needs" : "skipped"; f.note = "The page dropped the file. Attach your resume yourself."; }
        continue;
      }
      const now = hasValue(it);
      if ((f.status === "filled" || f.status === "kept") && !now) {
        f.status = it.required ? "needs" : "skipped"; f.note = "The page cleared this answer. Fill it on the page."; mark(it.el, it.required ? "needs" : "");
      } else if (now && (f.status === "filled" || f.status === "kept")) { f.value = now.slice(0, 80); f.full = now.slice(0, 600); }
      else if (now && f.status === "needs") { f.status = "kept"; f.value = now.slice(0, 80); f.full = now.slice(0, 600); f.note = undefined; mark(it.el, "filled"); }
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
