function (privateWords) {
  // Reduces text to its shape: digits become 9, letters x/X. Keeps punctuation, spaces and length.
  const shape = (s) => String(s).replace(/[0-9]/g, "9").replace(/[a-z]/g, "x").replace(/[A-Z]/g, "X");
  const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  const lower = privateWords.map((w) => w.toLowerCase());
  const clean = (t) => {
    let s = String(t);
    for (let i = 0; i < privateWords.length; i++) {
      let k;
      while ((k = s.toLowerCase().indexOf(lower[i])) >= 0) s = s.slice(0, k) + shape(s.slice(k, k + lower[i].length)) + s.slice(k + lower[i].length);
    }
    return s
      .replace(/[^\s@]+@[^\s@]+\.[a-z]{2,}/gi, (m) => shape(m)) // any email
      .replace(/\+?\d[\d\s().-]{6,}\d/g, (m) => shape(m)); // any long number
  };
  const KEEP = /^(id|for|name|type|role|tabindex|disabled|readonly|required|placeholder|title|value|href|data-automation-id|data-uxi-[\w-]+|data-fkit-id|data-ca-state|aria-[\w-]+|autocomplete|inputmode|maxlength|pattern|class)$/;
  const SKIP = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "SVG", "PATH", "IMG", "VIDEO", "CANVAS", "IFRAME", "LINK", "META", "TEMPLATE"]);
  const out = [];
  let count = 0;
  const shown = (el) => { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0; };
  function walk(n, depth) {
    if (count > 25000) return;
    if (n.nodeType === 3) {
      const t = n.textContent.replace(/\s+/g, " ").trim();
      if (t) out.push(" ".repeat(depth) + esc(clean(t.slice(0, 200))));
      return;
    }
    if (n.nodeType !== 1 || SKIP.has(n.tagName) || n.id === "ca-pill") return;
    count++;
    const tag = n.tagName.toLowerCase();
    let attrs = "";
    for (const a of n.attributes) {
      if (!KEEP.test(a.name)) continue;
      let v = a.value;
      if (a.name === "class") v = v.split(/\s+/).filter((c) => !/^css-/.test(c)).slice(0, 4).join(" ");
      if (a.name === "value" || a.name === "href") v = shape(v);
      else v = clean(v);
      if (a.name === "class" && !v) continue;
      attrs += ` ${a.name}="${esc(v.slice(0, 160))}"`;
    }
    // What the page holds right now, as a shape only; and which React handlers the field has.
    if (/^(input|textarea|select)$/.test(tag)) {
      if (n.type === "checkbox" || n.type === "radio") attrs += ` data-now-checked="${n.checked}"`;
      else if (n.type !== "file" && n.type !== "password") attrs += ` data-now-value="${esc(shape(tag === "select" ? (n.selectedOptions[0] || {}).text || "" : n.value))}"`;
      if (document.activeElement === n) attrs += ' data-now-focused="true"';
    }
    if (/^(input|textarea|select|button|div)$/.test(tag)) {
      const k = Object.keys(n).find((x) => x.startsWith("__reactProps"));
      if (k) { const h = Object.keys(n[k] || {}).filter((x) => /^on[A-Z]/.test(x)); if (h.length) attrs += ` data-react="${h.join(" ")}"`; }
    }
    if (!shown(n) && n.children.length < 50) attrs += ' data-hidden="true"';
    out.push(" ".repeat(depth) + `<${tag}${attrs}>`);
    for (const c of n.childNodes) walk(c, depth + 1);
    if (n.shadowRoot) for (const c of n.shadowRoot.childNodes) walk(c, depth + 1);
    out.push(" ".repeat(depth) + `</${tag}>`);
  }
  walk(document.body, 0);
  // What Career Agent's fill reported for each field, values as shapes.
  const fields = ((window.__ca && window.__ca.fields) || []).map((f) => ({
    label: clean(f.label || ""), id: f.id, kind: f.kind, status: f.status, src: f.src, section: f.section, required: f.required,
    value: shape(f.value || ""), note: clean(f.note || ""),
  }));
  return `<!-- Career Agent page structure: ${esc(location.host + location.pathname)} at ${new Date().toISOString()}. Values are shapes only. -->\n`
    + `<!-- fill state: ${esc(JSON.stringify({ state: window.__ca && window.__ca.state, started: window.__ca && window.__ca.started, heading: window.__ca && window.__ca.heading, fields }))} -->\n` + out.join("\n");
}
