function (op, arg) {
  // Runs inside the job site's page and only reads it, except for op "continue", which presses the page's own
  // Next/Continue button once. It never presses Submit or Apply. Returns a JSON string.
  const textOf = (n) => (n ? (n.innerText || n.textContent || "") : "").replace(/\s+/g, " ").trim();
  const shown = (el) => {
    if (!el || !el.getBoundingClientRect) return false;
    const r = el.getBoundingClientRect();
    const cs = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && cs.visibility !== "hidden" && cs.display !== "none";
  };
  const btnText = (b) => (textOf(b) || b.value || b.getAttribute("aria-label") || "").trim();
  const CONTINUE = /^(next|continue|save (and|&) continue|save (and|&) next|next step|proceed|continue to (next|the next)( step)?)\b/i;
  const FINAL = /submit|send|apply|finish|complete|sign|log ?in|register|create account/i;
  const SUBMIT = /^(submit( my| your)?( application)?|send( my)? application|finish( and submit)?|complete application)$/i;
  const anyButtons = () => [...document.querySelectorAll("button, input[type=submit], input[type=button], [role=button], a[data-automation-id*=Button], a.btn, a[class*=button], a[id*=submit], a[id*=continue], a[id*=next]")].filter(shown);
  const buttons = () => anyButtons().filter((b) => !b.disabled && b.getAttribute("aria-disabled") !== "true");
  const findContinue = () => buttons().find((b) => { const t = btnText(b); return CONTINUE.test(t) && !FINAL.test(t); }) || null;

  if (op === "continue") {
    const b = findContinue();
    if (!b) return JSON.stringify({ clicked: false });
    // The attempt id lets the app tell, on this same document, that its click was delivered.
    document.documentElement.setAttribute("data-ca-attempt", arg);
    try { sessionStorage.setItem("ca_attempt", arg); } catch (e) {}
    // Marks the button itself: once the page re-renders or loads another document, the mark is gone.
    b.setAttribute("data-ca-clicked", arg);
    b.scrollIntoView({ block: "center" });
    b.click();
    return JSON.stringify({ clicked: true, text: btnText(b) });
  }

  const hash = (s) => { let h = 5381; for (let i = 0; i < s.length; i++) h = ((h * 33) ^ s.charCodeAt(i)) >>> 0; return h.toString(36); };
  const labelOf = (el) => {
    let t = "";
    const ids = (el.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean);
    t = ids.map((id) => textOf(document.getElementById(id))).join(" ");
    if (!t && el.id) t = textOf(document.querySelector(`label[for="${CSS.escape(el.id)}"]`));
    if (!t && el.closest("label")) t = textOf(el.closest("label"));
    if (!t && el.closest("fieldset")) t = textOf(el.closest("fieldset").querySelector("legend"));
    if (!t) t = el.getAttribute("aria-label") || el.name || el.placeholder || "";
    return t.slice(0, 120);
  };
  const controls = [...document.querySelectorAll("input:not([type=hidden]):not([type=submit]):not([type=button]):not([type=search]), select, textarea, [role=combobox]")]
    .filter((el) => shown(el) || (el.type === "file" && shown(el.parentElement)) || ((el.type === "radio" || el.type === "checkbox") && shown(el.closest("label") || el.parentElement)));
  const password = controls.some((el) => el.type === "password");
  const labels = [...new Set(controls.filter((el) => el.type !== "password").map(labelOf).filter(Boolean))];
  const h = [...document.querySelectorAll("h1, h2, [role=heading], [data-automation-id=pageHeaderTitle]")].find(shown);
  const heading = textOf(h).slice(0, 120);
  const cur = [...document.querySelectorAll("[aria-current=step], [data-automation-id=progressBarActiveStep]")].find(shown);
  const bodyText = textOf(document.body).slice(0, 6000);
  const m = /step (\d+) of (\d+)/i.exec(bodyText);
  const progress = { label: textOf(cur).slice(0, 80), current: m ? +m[1] : 0, total: m ? +m[2] : 0 };
  const errs = [...document.querySelectorAll("[role=alert], [aria-live=assertive], .error, .errors, .err, .field-error, [data-automation-id*=errorMessage], [class*=error-message], [class*=errorMessage]")]
    .filter(shown).map(textOf).filter((t) => t && t.length < 300);
  const invalid = controls.filter((el) => el.getAttribute("aria-invalid") === "true").map(labelOf);
  const all = buttons();
  const cont = findContinue();
  // A form's own submit button that says only "Apply" (Rippling and others) is the final submit too, when the form
  // has real questions in it (a posting's "Apply" link has none).
  const formSubmit = (b) => b.type === "submit" && /^apply( now)?$/i.test(btnText(b)) && b.form && b.form.querySelectorAll("input:not([type=hidden]), select, textarea, [role=combobox]").length >= 3;
  // Many forms grey out Submit until the required answers are in: a disabled Submit still marks the page as the form.
  const withOff = anyButtons();
  const submit = withOff.find((b) => SUBMIT.test(btnText(b))) || withOff.find(formSubmit) || null;
  const applyBtn = all.find((b) => /^(apply|apply now|apply for this job|start application)$/i.test(btnText(b)) && !formSubmit(b)) || null;
  const busy = [...document.querySelectorAll("[aria-busy=true]")].some(shown);
  const confirm = /application (was |has been )?(submitted|received|sent)|thank you for (applying|your application)/i.test(heading + " " + bodyText.slice(0, 600));
  const review = /\breview\b/i.test(heading) || /\breview\b/i.test(progress.label);
  let kind = "unknown";
  if (confirm && !controls.length) kind = "confirmation";
  else if (password) kind = "login";
  else if (review && submit && !cont) kind = "review";
  else if (controls.length && (cont || submit)) kind = "form";
  else if (applyBtn && !controls.length) kind = "posting";
  const employer = (document.querySelector("meta[property='og:site_name']") || {}).content || (document.querySelector("[data-employer]") || { getAttribute: () => null }).getAttribute("data-employer") || null;
  let ref = null;
  const um = /\/job\/(?:[^?#]*?_)?([A-Z]{2,8}-\d{2,}|[A-Z]{0,4}\d{4,}(?:-\d+)?)(?=[/?#]|$)/.exec(location.pathname);
  if (um) ref = um[1];
  else { const tm = /\b(?:job|requisition|req)\s*(?:id|#|number)\s*:?\s*([A-Z]{0,8}-?\d{3,}[\w-]*)/i.exec(bodyText); if (tm) ref = tm[1]; }
  const ATS = /greenhouse\.io|lever\.co|ashbyhq\.com|myworkdayjobs\.com|smartrecruiters\.com|workable\.com|icims\.com|jobvite\.com|breezy\.hr|recruitee\.com/;
  const frames = [...document.querySelectorAll("iframe")].map((f) => f.src || "").filter((s) => ATS.test(s)).slice(0, 3);
  // A step is known by its heading and progress indicator when the page has them; answering a question can add or
  // relabel fields (Workday does), and that must not look like a new step. Field labels only identify pages that
  // have neither.
  const anchored = !!(heading || progress.label || progress.current);
  const stepKey = hash([kind, heading.toLowerCase(), progress.label.toLowerCase(), progress.current, anchored ? "" : labels.map((l) => l.toLowerCase()).sort().join("|")].join("~"));
  return JSON.stringify({
    url: location.href, ready: document.readyState === "complete", busy, kind, heading, progress, stepKey,
    fields: controls.length, labels: labels.slice(0, 40), errors: [...new Set(errs)].slice(0, 8), invalid: invalid.slice(0, 12),
    continueText: cont ? btnText(cont) : null, submitText: submit ? btnText(submit) : null,
    employer, postingRef: ref, frames,
    attempt: document.documentElement.getAttribute("data-ca-attempt"),
    marker: (document.querySelector("[data-ca-clicked]") || { getAttribute: () => null }).getAttribute("data-ca-clicked"),
    filling: !!(window.__ca && window.__ca.state === "running"),
  });
}
