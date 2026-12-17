// A synthetic employer portal for testing Career Agent's multi-page apply workflow. Local only (127.0.0.1).
//
// It imitates a Workday-style provider that hosts several employers ("tenants") on one origin:
//   /acme/...    Acme Robotics  — sign-in required; every step is a full page load (POST, then redirect)
//   /globex/...  Globex Labs    — sign-in required; a wizard that replaces its fields at the same URL
//   /initech/... Initech        — no sign-in; one page holds the whole form and its Submit button
//
// Drafts, sign-ins and counters are written to state.json, so they survive restarting this server and the app.
// Nothing here talks to the internet. Test endpoints:
//   GET /__stats                 counters per application (Continue posts, duplicates, rejections, submits)
//   GET /__reset[?sessions=1]    clears drafts and counters (and sign-ins with sessions=1)
//   GET /__config?delayStep=2&delayMs=6000&strictPhone=1   slows one step's Continue; phone must carry +country code
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const PORT = Number(process.env.FIXTURE_PORT || 47811);
const STATE_FILE = process.env.FIXTURE_STATE || path.join(HERE, "state.json");

const TENANTS = {
  acme: { name: "Acme Robotics", mode: "pages", login: true, jobs: { "ACME-101": "Software Engineer, Robotics Platform", "ACME-102": "Backend Engineer, Fleet Services" } },
  globex: { name: "Globex Labs", mode: "wizard", login: true, jobs: { "GLX-201": "Software Engineer II", "GLX-202": "Data Engineer" } },
  initech: { name: "Initech", mode: "single", login: false, jobs: { "INI-301": "Junior Software Developer" } },
};

const STEPS = [
  { title: "My Information", fields: [
    { name: "first_name", label: "First Name", type: "text", required: true },
    { name: "last_name", label: "Last Name", type: "text", required: true },
    { name: "email", label: "Email Address", type: "email", required: true },
    { name: "phone", label: "Phone Number", type: "tel", required: true, hint: "Include your country code, like +1 555 010 0100" },
    { name: "hear_about", label: "How Did You Hear About Us?", type: "select", options: ["Company website", "Job board", "Referral", "Career fair"] },
  ] },
  { title: "My Experience", fields: [
    { name: "resume", label: "Resume/CV", type: "file", required: true },
    { name: "linkedin", label: "LinkedIn Profile", type: "url" },
    { name: "school", label: "School or University", type: "text", required: true },
    { name: "degree", label: "Degree", type: "text" },
  ] },
  { title: "Application Questions", fields: [
    { name: "work_auth", label: "Are you legally authorized to work in the United States?", type: "radio", options: ["Yes", "No"], required: true },
    { name: "sponsorship", label: "Will you now or in the future require sponsorship for employment visa status?", type: "radio", options: ["Yes", "No"], required: true },
    { name: "why", label: "Why do you want to work at {employer}?", type: "textarea", required: true },
  ] },
  { title: "Review", fields: [] },
];

// ---------- state ----------
let S = { drafts: {}, sessions: {}, stats: {}, config: { delayStep: 0, delayMs: 0, strictPhone: 1 } };
try { S = { ...S, ...JSON.parse(fs.readFileSync(STATE_FILE, "utf8")) }; } catch {}
const save = () => fs.writeFileSync(STATE_FILE, JSON.stringify(S, null, 2));
const key = (t, ref) => `${t}/${ref}`;
const draft = (t, ref) => (S.drafts[key(t, ref)] ||= { step: 1, values: {}, submitted: false });
const stat = (t, ref) => (S.stats[key(t, ref)] ||= { continuePosts: {}, duplicates: 0, rejected: 0, submits: 0, log: [] });
const note = (t, ref, ev) => { const s = stat(t, ref); s.log.push({ at: new Date().toISOString(), ...ev }); if (s.log.length > 200) s.log.shift(); };

// ---------- helpers ----------
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
function cookies(req) {
  const out = {};
  for (const p of (req.headers.cookie || "").split(";")) { const i = p.indexOf("="); if (i > 0) out[p.slice(0, i).trim()] = decodeURIComponent(p.slice(i + 1).trim()); }
  return out;
}
const signedIn = (req, t) => { const tok = cookies(req)[`fx_${t}`]; return tok && S.sessions[tok] === t; };
async function body(req) {
  const chunks = [];
  for await (const c of req) chunks.push(c);
  return Buffer.concat(chunks);
}
function parseForm(buf, type) {
  const out = {};
  if ((type || "").startsWith("multipart/form-data")) {
    const boundary = "--" + /boundary=(.+)$/.exec(type)[1];
    for (const part of buf.toString("latin1").split(boundary)) {
      const m = /name="([^"]+)"(?:; filename="([^"]*)")?\r\n(?:[^\r\n]+\r\n)*\r\n([\s\S]*)\r\n$/.exec(part);
      if (!m) continue;
      if (m[2] !== undefined) { if (m[2]) out[m[1]] = { file: m[2], bytes: Buffer.byteLength(m[3], "latin1") }; }
      else out[m[1]] = Buffer.from(m[3], "latin1").toString("utf8");
    }
    return out;
  }
  for (const [k, v] of new URLSearchParams(buf.toString("utf8"))) out[k] = v;
  return out;
}
function send(res, code, html, headers = {}) { res.writeHead(code, { "content-type": "text/html; charset=utf-8", "cache-control": "no-store", ...headers }); res.end(html); }
function json(res, code, obj) { res.writeHead(code, { "content-type": "application/json", "cache-control": "no-store" }); res.end(JSON.stringify(obj)); }
const redirect = (res, to, headers = {}) => { res.writeHead(303, { location: to, "cache-control": "no-store", ...headers }); res.end(); };

function shell(t, title, inner, extraHead = "") {
  const T = TENANTS[t];
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>${esc(title)} — ${esc(T.name)} Careers</title>
<meta property="og:site_name" content="${esc(T.name)}"><meta name="viewport" content="width=device-width">
<style>
body{font:15px/1.45 -apple-system,Segoe UI,Helvetica,Arial,sans-serif;margin:0;color:#1d2433;background:#f4f6fa}
header{background:#0b5cad;color:#fff;padding:14px 28px;font-weight:600}
main{max-width:720px;margin:24px auto;background:#fff;border-radius:10px;padding:28px 32px;box-shadow:0 1px 3px #0002}
label{display:block;font-weight:600;margin:16px 0 6px}
input[type=text],input[type=email],input[type=tel],input[type=url],input[type=password],select,textarea{width:100%;box-sizing:border-box;padding:9px 10px;border:1px solid #b9c2d0;border-radius:6px;font:inherit}
textarea{min-height:90px}.hint{color:#5b6475;font-size:13px}.err{color:#b3261e;font-size:13px;margin-top:4px}
.banner{background:#fdecea;color:#b3261e;padding:10px 12px;border-radius:6px;margin-bottom:12px}
.btns{display:flex;gap:10px;margin-top:26px}button{font:inherit;padding:10px 18px;border-radius:6px;border:1px solid #0b5cad;background:#0b5cad;color:#fff;cursor:pointer}
button.ghost{background:#fff;color:#0b5cad}ol.progress{display:flex;gap:8px;padding:0;list-style:none;margin:0 0 6px}
ol.progress li{flex:1;border-top:4px solid #d5dbe5;padding-top:6px;font-size:12px;color:#5b6475}ol.progress li[aria-current=step]{border-color:#0b5cad;color:#0b5cad;font-weight:600}
ol.progress li.done{border-color:#6aa1d8}.radio{display:flex;gap:16px}.radio label{font-weight:400;margin:0}
dl{display:grid;grid-template-columns:220px 1fr;gap:8px 16px}dt{color:#5b6475}dd{margin:0}
#saving{position:fixed;inset:0;background:#fff8;display:none;align-items:center;justify-content:center;font-weight:600}
</style>${extraHead}</head><body><header data-employer="${esc(T.name)}">${esc(T.name)} Careers</header><main>${inner}</main></body></html>`;
}

function progress(step) {
  return `<p class="hint">Step ${step} of ${STEPS.length}</p><ol class="progress" aria-label="Application progress">${STEPS.map((s, i) => `<li class="${i + 1 < step ? "done" : ""}"${i + 1 === step ? ' aria-current="step"' : ""}>${esc(s.title)}</li>`).join("")}</ol>`;
}

function fieldHtml(f, t, values, errors) {
  const label = f.label.replace("{employer}", TENANTS[t].name);
  const v = values[f.name];
  const req = f.required ? ' required aria-required="true"' : "";
  const star = f.required ? " *" : "";
  const id = `f_${f.name}`;
  const err = errors[f.name] ? `<div class="err" role="alert" id="${id}_err">${esc(errors[f.name])}</div>` : "";
  const inv = errors[f.name] ? ` aria-invalid="true" aria-describedby="${id}_err"` : "";
  const hint = f.hint ? `<div class="hint">${esc(f.hint)}</div>` : "";
  if (f.type === "select") return `<label for="${id}">${esc(label)}${star}</label><select id="${id}" name="${f.name}"${req}${inv}><option value="">Select One</option>${f.options.map((o) => `<option${v === o ? " selected" : ""}>${esc(o)}</option>`).join("")}</select>${err}`;
  if (f.type === "radio") return `<fieldset style="border:0;padding:0;margin:0"><legend style="font-weight:600;margin:16px 0 6px">${esc(label)}${star}</legend><div class="radio">${f.options.map((o, i) => `<label><input type="radio" id="${id}_${i}" name="${f.name}" value="${esc(o)}"${v === o ? " checked" : ""}${req}${inv}> ${esc(o)}</label>`).join("")}</div>${err}</fieldset>`;
  if (f.type === "textarea") return `<label for="${id}">${esc(label)}${star}</label><textarea id="${id}" name="${f.name}"${req}${inv}>${esc(v || "")}</textarea>${err}`;
  if (f.type === "file") {
    const have = v && v.file;
    return `<label for="${id}">${esc(label)}${star}</label><input type="file" id="${id}" name="${f.name}" accept=".pdf,.doc,.docx"${have ? "" : req}${inv}>${have ? `<div class="hint">Current file: ${esc(v.file)}</div>` : ""}${err}`;
  }
  return `<label for="${id}">${esc(label)}${star}</label>${hint}<input type="${f.type}" id="${id}" name="${f.name}" value="${esc(v || "")}"${req}${inv}>${err}`;
}

function validate(stepNo, values, t) {
  const errors = {};
  for (const f of STEPS[stepNo - 1].fields) {
    const v = values[f.name];
    const empty = v === undefined || v === "" || (f.type === "file" && !(v && v.file));
    if (f.required && empty) errors[f.name] = "This field is required.";
  }
  if (stepNo === 1 && S.config.strictPhone && values.phone && !/^\+/.test(values.phone.trim())) errors.phone = "Enter the phone number with its country code, like +1 555 010 0100.";
  return errors;
}

function reviewHtml(t, ref, d, action) {
  const rows = STEPS.slice(0, 3).flatMap((s) => s.fields).map((f) => `<dt>${esc(f.label.replace("{employer}", TENANTS[t].name))}</dt><dd>${esc(f.type === "file" ? d.values[f.name]?.file || "" : d.values[f.name] || "")}</dd>`).join("");
  return `${progress(4)}<h1>Review</h1><p>Check your application to ${esc(TENANTS[t].name)}. Job ID: ${esc(ref)}</p><dl>${rows}</dl>
<form method="post" action="${action}" class="btns"><button class="ghost" type="submit" name="go" value="back">Back</button><button type="submit" name="go" value="submit">Submit application</button></form>`;
}

const confirmation = (t, ref) => shell(t, "Application submitted", `<h1>Application submitted</h1><p>Thank you for applying to ${esc(TENANTS[t].name)} (Job ID: ${esc(ref)}).</p>`);

function postingPage(t, ref) {
  const T = TENANTS[t];
  return shell(t, T.jobs[ref], `<p class="hint">Job ID: ${esc(ref)}</p><h1>${esc(T.jobs[ref])}</h1><p>${esc(T.name)} is hiring a ${esc(T.jobs[ref])} in Long Beach, CA (hybrid).</p>
<p>You'll build reliable services and tools with a small team. 0–2 years of experience; Python, TypeScript or Rust.</p>
<p><a href="/${t}/job/${ref}/apply"><button type="button">Apply</button></a></p>`);
}

function loginPage(t, next, error) {
  return shell(t, "Sign in", `<h1>Sign in to ${esc(TENANTS[t].name)} careers</h1>${error ? `<div class="banner" role="alert">${esc(error)}</div>` : ""}
<form method="post" action="/${t}/login"><input type="hidden" name="next" value="${esc(next)}">
<label for="login_email">Email Address</label><input type="email" id="login_email" name="email" autocomplete="username" required>
<label for="login_pw">Password</label><input type="password" id="login_pw" name="password" autocomplete="current-password" required>
<label style="font-weight:400"><input type="checkbox" name="keep" value="1" checked> Keep me signed in on this device</label>
<div class="btns"><button type="submit">Sign In</button></div></form>`);
}

// The pages-mode step: an ordinary form posted to the server, which redirects to the next step's own URL.
function stepPage(t, ref, n, d, errors) {
  const fields = STEPS[n - 1].fields.map((f) => fieldHtml(f, t, d.values, errors)).join("");
  const banner = Object.keys(errors).length ? `<div class="banner" role="alert">Fix the errors below to continue.</div>` : "";
  return shell(t, STEPS[n - 1].title, `${progress(n)}<h1>${esc(STEPS[n - 1].title)}</h1><p class="hint">Applying for ${esc(TENANTS[t].jobs[ref])} (Job ID: ${esc(ref)})</p>${banner}
<form method="post" action="/${t}/job/${ref}/apply/step-${n}" enctype="multipart/form-data">${fields}
<div class="btns">${n > 1 ? `<button class="ghost" type="submit" name="go" value="back" formnovalidate>Back</button>` : ""}<button type="submit" name="go" value="next">Continue</button></div></form>`);
}

// The wizard: one URL; the page asks the server for the draft and swaps its own fields in place.
function wizardPage(t, ref) {
  const steps = JSON.stringify(STEPS.map((s) => ({ ...s, fields: s.fields.map((f) => ({ ...f, label: f.label.replace("{employer}", TENANTS[t].name) })) })));
  return shell(t, "Apply", `<div id="app" aria-live="polite">Loading your application…</div><div id="saving" aria-busy="true">Saving…</div>
<script>
const STEPS=${steps}, API=${JSON.stringify(`/${t}/api/draft/${ref}`)}, REF=${JSON.stringify(ref)}, EMP=${JSON.stringify(TENANTS[t].name)};
const esc=s=>String(s??"").replace(/[&<>"']/g,c=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"})[c]);
let D=null, files={};
function prog(n){return '<p class="hint">Step '+n+' of '+STEPS.length+'</p><ol class="progress" aria-label="Application progress">'+STEPS.map((s,i)=>'<li class="'+(i+1<n?'done':'')+'"'+(i+1===n?' aria-current="step"':'')+'>'+esc(s.title)+'</li>').join('')+'</ol>'}
function field(f,errs){const v=D.values[f.name],id='w_'+f.name,req=f.required?' required aria-required="true"':'',star=f.required?' *':'',err=errs[f.name]?'<div class="err" role="alert">'+esc(errs[f.name])+'</div>':'',inv=errs[f.name]?' aria-invalid="true"':'';
 if(f.type==='select')return '<label for="'+id+'">'+esc(f.label)+star+'</label><select id="'+id+'" name="'+f.name+'"'+req+inv+'><option value="">Select One</option>'+f.options.map(o=>'<option'+(v===o?' selected':'')+'>'+esc(o)+'</option>').join('')+'</select>'+err;
 if(f.type==='radio')return '<fieldset style="border:0;padding:0;margin:0"><legend style="font-weight:600;margin:16px 0 6px">'+esc(f.label)+star+'</legend><div class="radio">'+f.options.map((o,i)=>'<label><input type="radio" name="'+f.name+'" value="'+esc(o)+'"'+(v===o?' checked':'')+req+inv+'> '+esc(o)+'</label>').join('')+'</div>'+err+'</fieldset>';
 if(f.type==='textarea')return '<label for="'+id+'">'+esc(f.label)+star+'</label><textarea id="'+id+'" name="'+f.name+'"'+req+inv+'>'+esc(v||'')+'</textarea>'+err;
 if(f.type==='file'){const have=v&&v.file;return '<label for="'+id+'">'+esc(f.label)+star+'</label><input type="file" id="'+id+'" name="'+f.name+'"'+(have?'':req)+inv+'>'+(have?'<div class="hint">Current file: '+esc(v.file)+'</div>':'')+err}
 return '<label for="'+id+'">'+esc(f.label)+star+'</label>'+(f.hint?'<div class="hint">'+esc(f.hint)+'</div>':'')+'<input type="'+f.type+'" id="'+id+'" name="'+f.name+'" value="'+esc(v||'')+'"'+req+inv+'>'+err}
function render(errs){errs=errs||{};const app=document.getElementById('app');
 if(D.submitted){app.innerHTML='<h1>Application submitted</h1><p>Thank you for applying to '+esc(EMP)+' (Job ID: '+esc(REF)+').</p>';return}
 const n=D.step,s=STEPS[n-1];
 if(n===STEPS.length){app.innerHTML=prog(n)+'<h1>Review</h1><p>Check your application to '+esc(EMP)+'. Job ID: '+esc(REF)+'</p><dl>'+STEPS.slice(0,3).flatMap(x=>x.fields).map(f=>'<dt>'+esc(f.label)+'</dt><dd>'+esc(f.type==='file'?(D.values[f.name]||{}).file||'':D.values[f.name]||'')+'</dd>').join('')+'</dl><div class="btns"><button class="ghost" type="button" onclick="go(\\'back\\')">Back</button><button type="button" onclick="go(\\'submit\\')">Submit application</button></div>';return}
 app.innerHTML=prog(n)+'<h1>'+esc(s.title)+'</h1><p class="hint">Applying for Job ID: '+esc(REF)+'</p>'+(Object.keys(errs).length?'<div class="banner" role="alert">Fix the errors below to continue.</div>':'')+'<form id="wf" onsubmit="return false">'+s.fields.map(f=>field(f,errs)).join('')+'<div class="btns">'+(n>1?'<button class="ghost" type="button" onclick="go(\\'back\\')">Back</button>':'')+'<button type="button" onclick="go(\\'next\\')">Save and Continue</button></div></form>';
 for(const el of app.querySelectorAll('input[type=file]'))el.addEventListener('change',()=>{const f=el.files[0];if(f)files[el.name]={file:f.name,bytes:f.size}})}
function collect(){const v={};const wf=document.getElementById('wf');if(!wf)return v;for(const el of wf.elements){if(!el.name)continue;if(el.type==='radio'){if(el.checked)v[el.name]=el.value;else if(!(el.name in v))v[el.name]=''}else if(el.type==='file'){if(files[el.name])v[el.name]=files[el.name]}else v[el.name]=el.value}return v}
async function go(dir){document.getElementById('saving').style.display='flex';
 try{const r=await fetch(API,{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({step:D.step,go:dir,values:collect()})});const j=await r.json();
 if(j.login){location.href=j.login;return}D=j.draft;files={};render(j.errors);window.scrollTo(0,0)}finally{document.getElementById('saving').style.display='none'}}
fetch(API).then(r=>r.json()).then(j=>{if(j.login){location.href=j.login;return}D=j.draft;render()});
</script>`);
}

function singlePage(t, ref, d, errors) {
  const fields = [STEPS[0].fields[0], STEPS[0].fields[1], STEPS[0].fields[2], STEPS[1].fields[0], STEPS[2].fields[2]].map((f) => fieldHtml(f, t, d.values, errors)).join("");
  return shell(t, "Apply", `<p class="hint">Job ID: ${esc(ref)}</p><h1>Apply: ${esc(TENANTS[t].jobs[ref])}</h1>
<form method="post" action="/${t}/job/${ref}/apply" enctype="multipart/form-data">${fields}<div class="btns"><button type="submit">Submit application</button></div></form>`);
}

// ---------- routes ----------
async function handle(req, res) {
  const u = new URL(req.url, `http://${req.headers.host}`);
  const p = u.pathname;
  if (p === "/" ) return send(res, 200, `<h1>Career Agent test portal</h1><ul>${Object.entries(TENANTS).flatMap(([t, T]) => Object.entries(T.jobs).map(([r, title]) => `<li><a href="/${t}/job/${r}">${esc(T.name)} · ${esc(title)}</a></li>`)).join("")}</ul>`);
  if (p === "/__stats") return json(res, 200, { drafts: S.drafts, stats: S.stats, config: S.config });
  if (p === "/__reset") { S.drafts = {}; S.stats = {}; if (u.searchParams.get("sessions")) S.sessions = {}; save(); return json(res, 200, { ok: true }); }
  if (p === "/__config") { for (const k of ["delayStep", "delayMs", "strictPhone"]) if (u.searchParams.has(k)) S.config[k] = Number(u.searchParams.get(k)); save(); return json(res, 200, S.config); }
  if (p === "/favicon.ico") { res.writeHead(204); return res.end(); }

  const m = /^\/([a-z]+)\/(job\/([A-Z]+-\d+)(\/apply(?:\/step-(\d))?)?|login|logout|api\/draft\/([A-Z]+-\d+))$/.exec(p);
  if (!m || !TENANTS[m[1]]) return send(res, 404, "<h1>Not found</h1>");
  const t = m[1], T = TENANTS[t];

  if (m[2] === "login") {
    if (req.method === "POST") {
      const f = parseForm(await body(req), req.headers["content-type"]);
      if (!f.email || (f.password || "").length < 8) return send(res, 200, loginPage(t, f.next || `/${t}/job/`, "Enter your email and a password of at least 8 characters."));
      const tok = crypto.randomBytes(18).toString("hex");
      S.sessions[tok] = t; save();
      // "Keep me signed in" sets a persistent cookie; otherwise the sign-in lasts until the browser process ends.
      const cookie = `fx_${t}=${tok}; Path=/${t}; HttpOnly; SameSite=Lax${f.keep ? "; Max-Age=2592000" : ""}`;
      const next = /^\/[a-z]+\//.test(f.next || "") ? f.next : `/${t}/job/`;
      return redirect(res, next, { "set-cookie": cookie });
    }
    return send(res, 200, loginPage(t, u.searchParams.get("next") || ""));
  }
  if (m[2] === "logout") { return redirect(res, `/${t}/login`, { "set-cookie": `fx_${t}=; Path=/${t}; Max-Age=0` }); }

  const ref = m[3] || m[6];
  if (!T.jobs[ref]) return send(res, 404, shell(t, "Not found", "<h1>This job is no longer available</h1>"));
  const loginUrl = `/${t}/login?next=${encodeURIComponent(`/${t}/job/${ref}/apply`)}`;

  // Wizard API
  if (m[6]) {
    if (T.login && !signedIn(req, t)) return json(res, 200, { login: loginUrl });
    const d = draft(t, ref);
    if (req.method === "POST") {
      const b = JSON.parse((await body(req)).toString("utf8") || "{}");
      if (b.go === "submit" && d.step === STEPS.length) { stat(t, ref).submits++; d.submitted = true; note(t, ref, { ev: "submit" }); save(); return json(res, 200, { draft: d }); }
      if (b.go === "back") { d.step = Math.max(1, d.step - 1); save(); return json(res, 200, { draft: d }); }
      const s = stat(t, ref);
      s.continuePosts[b.step] = (s.continuePosts[b.step] || 0) + 1;
      if (b.step !== d.step) { s.duplicates++; note(t, ref, { ev: "duplicate", step: b.step, draftStep: d.step }); save(); return json(res, 200, { draft: d }); }
      if (S.config.delayStep === b.step && S.config.delayMs) await sleep(S.config.delayMs);
      for (const [k, v] of Object.entries(b.values || {})) if (!(k === "resume" && !v)) d.values[k] = v;
      const errors = validate(d.step, d.values, t);
      if (Object.keys(errors).length) { s.rejected++; note(t, ref, { ev: "rejected", step: d.step, errors }); save(); return json(res, 200, { draft: d, errors }); }
      note(t, ref, { ev: "continue", from: d.step }); d.step++; save();
      return json(res, 200, { draft: d });
    }
    return json(res, 200, { draft: d });
  }

  if (!m[4]) return send(res, 200, postingPage(t, ref));
  if (T.login && !signedIn(req, t)) return redirect(res, loginUrl);
  const d = draft(t, ref);

  if (T.mode === "single") {
    if (d.submitted) return send(res, 200, confirmation(t, ref));
    if (req.method === "POST") {
      const f = parseForm(await body(req), req.headers["content-type"]);
      for (const [k, v] of Object.entries(f)) if (!(k === "resume" && !v)) d.values[k] = v;
      const req1 = [STEPS[0].fields[0], STEPS[0].fields[1], STEPS[0].fields[2], STEPS[1].fields[0], STEPS[2].fields[2]];
      const errors = {};
      for (const fl of req1) if (fl.required && !(fl.type === "file" ? d.values[fl.name]?.file : d.values[fl.name])) errors[fl.name] = "This field is required.";
      if (Object.keys(errors).length) { stat(t, ref).rejected++; save(); return send(res, 200, singlePage(t, ref, d, errors)); }
      stat(t, ref).submits++; d.submitted = true; note(t, ref, { ev: "submit" }); save();
      return redirect(res, `/${t}/job/${ref}/apply`);
    }
    return send(res, 200, singlePage(t, ref, d, {}));
  }
  if (T.mode === "wizard") return send(res, 200, wizardPage(t, ref));

  // pages mode
  if (d.submitted) return send(res, 200, confirmation(t, ref));
  const n = Number(m[5] || 0);
  if (!n || n !== d.step) return redirect(res, `/${t}/job/${ref}/apply/step-${d.step}`);
  if (req.method === "POST") {
    const f = parseForm(await body(req), req.headers["content-type"]);
    if (n === STEPS.length) {
      if (f.go === "submit") { stat(t, ref).submits++; d.submitted = true; note(t, ref, { ev: "submit" }); save(); return redirect(res, `/${t}/job/${ref}/apply`); }
      d.step--; save(); return redirect(res, `/${t}/job/${ref}/apply/step-${d.step}`);
    }
    if (f.go === "back") { d.step = Math.max(1, n - 1); save(); return redirect(res, `/${t}/job/${ref}/apply/step-${d.step}`); }
    const s = stat(t, ref);
    s.continuePosts[n] = (s.continuePosts[n] || 0) + 1;
    if (S.config.delayStep === n && S.config.delayMs) await sleep(S.config.delayMs);
    for (const [k, v] of Object.entries(f)) if (k !== "go" && !(k === "resume" && !v)) d.values[k] = v;
    const errors = validate(n, d.values, t);
    if (Object.keys(errors).length) { s.rejected++; note(t, ref, { ev: "rejected", step: n, errors }); save(); return send(res, 200, stepPage(t, ref, n, d, errors)); }
    note(t, ref, { ev: "continue", from: n }); d.step = n + 1; save();
    return redirect(res, `/${t}/job/${ref}/apply/step-${d.step}`);
  }
  if (n === STEPS.length) return send(res, 200, shell(t, "Review", reviewHtml(t, ref, d, `/${t}/job/${ref}/apply/step-${n}`)));
  return send(res, 200, stepPage(t, ref, n, d, {}));
}

// A Continue that arrives for a step the draft already left is a duplicate (counted in pages mode too).
const server = http.createServer((req, res) => {
  const m = /^\/([a-z]+)\/job\/([A-Z]+-\d+)\/apply\/step-(\d)$/.exec(req.url.split("?")[0]);
  if (m && req.method === "POST" && TENANTS[m[1]]) {
    const d = S.drafts[key(m[1], m[2])];
    if (d && Number(m[3]) < d.step) { stat(m[1], m[2]).duplicates++; note(m[1], m[2], { ev: "duplicate", step: Number(m[3]), draftStep: d.step }); save(); }
  }
  handle(req, res).catch((e) => { console.error(e); send(res, 500, "<h1>Server error</h1>"); });
});
server.listen(PORT, "127.0.0.1", () => console.log(`Career Agent test portal on http://127.0.0.1:${PORT}`));
