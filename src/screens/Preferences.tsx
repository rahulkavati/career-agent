import type { ReactNode } from "react";
import { useApp } from "../lib/store";
import { Chips, Collapsible, Icon, Switch, Tag } from "../components/ui";
import { LocationPicker, RolePicker } from "../components/fields";
import { WORK_AUTH, needsSponsor } from "../lib/visa";

const LEVELS = ["Intern", "Junior", "Mid", "Senior", "Staff", "Principal"];
const COUNTRIES = [["US", "United States"], ["CA", "Canada"], ["UK", "United Kingdom"], ["IN", "India"], ["DE", "Germany"], ["any", "Any country"]] as const;

function Row({ label, desc, children }: { label: string; desc?: string; children: ReactNode }) {
  return (
    <div className="pref-row">
      <div><div style={{ fontWeight: 600, fontSize: 13.5 }}>{label}</div>{desc && <div className="small sub" style={{ lineHeight: 1.45 }}>{desc}</div>}</div>
      <div className="row wrap" style={{ gap: 8, minWidth: 0 }}>{children}</div>
    </div>
  );
}

function Toggle({ on, onClick, children }: { on: boolean; onClick: () => void; children: ReactNode }) {
  return <button type="button" className="fchip" aria-pressed={on} onClick={onClick}>{children}</button>;
}

export default function PreferencesView() {
  const { settings, update } = useApp();
  const p = settings!.prefs;
  const set = (patch: Partial<typeof p>) => void update((s) => ({ ...s, prefs: { ...s.prefs, ...patch } }));
  const flip = (list: string[], v: string) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);
  return (
    <div className="page enter" style={{ maxWidth: 1000 }}>
      <div className="page-head">
        <div className="grow"><h1 className="h1">Preferences</h1><p className="sub" style={{ marginTop: 6 }}>What the agent looks for. Changes re-rank your jobs right away.</p></div>
        <Tag tone="green"><Icon name="check" size={11} stroke={2.4} />&nbsp;Saved automatically</Tag>
      </div>
      <section className="card pref-card">
        <Collapsible id="prefs.roles" className="pref-fold" defaultOpen={true} title={<>Roles<span className="small sub pref-why">What you want to do, and at what level</span></>} summary={[p.roles.join(", ") || "No roles yet", p.levels.join(", ")].filter(Boolean).join(" · ")}>
        <Row label="Target roles" desc="Jobs are ranked by how closely their titles match these. Each role can have its own resume in Profile & resumes.">
          <div className="stack" style={{ gap: 8, alignItems: "flex-start", width: "100%" }}>
            <RolePicker values={p.roles} onChange={(roles) => set({ roles })} />
            {(p.customRoles ?? []).length > 0 && (
              <div className="row wrap small sub" style={{ gap: 6 }}>Your own roles, suggested first:
                {p.customRoles.map((r) => <span key={r} className="chip" style={{ height: 24, fontSize: 12 }}>{r}<button type="button" aria-label={`Forget ${r}`} onClick={() => set({ customRoles: p.customRoles.filter((x) => x !== r) })}>×</button></span>)}
              </div>
            )}
          </div>
        </Row>
        <Row label="Level" desc="Roles above or below are ranked lower.">
          {LEVELS.map((l) => <Toggle key={l} on={p.levels.includes(l)} onClick={() => set({ levels: flip(p.levels, l) })}>{l}</Toggle>)}
        </Row>
        </Collapsible>
      </section>
      <section className="card pref-card">
        <Collapsible id="prefs.where" className="pref-fold" defaultOpen={true} title={<>Where you can work<span className="small sub pref-why">Places, remote work and visa needs</span></>} summary={[p.locations.slice(0, 3).join(", ") || "Any location", p.remoteOk ? "remote OK" : "no remote", WORK_AUTH.find(([v]) => v === p.workAuth)?.[1]].filter(Boolean).join(" · ")}>
        <Row label="Remote" desc="Remote jobs limited to other countries are hidden.">
          <Toggle on={p.remoteOk} onClick={() => set({ remoteOk: !p.remoteOk })}><Icon name="globe" size={13} />Include remote jobs</Toggle>
          <label className="row small" style={{ gap: 8, marginLeft: 8 }}>Can work in
            <select className="fselect" value={p.country || "US"} onChange={(e) => set({ country: e.target.value })}>
              {COUNTRIES.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
            </select>
          </label>
        </Row>
        <Row label="Work authorization" desc="Used to flag jobs that can't sponsor. Also fills visa questions in applications.">
          <div className="stack" style={{ gap: 10, alignItems: "flex-start" }}>
            <div className="seg" role="radiogroup" aria-label="Work authorization">
              {WORK_AUTH.map(([v, l]) => (
                <button key={v} role="radio" aria-checked={p.workAuth === v} onClick={() => set({ workAuth: v, hideNoSponsor: needsSponsor(v) ? true : p.hideNoSponsor && needsSponsor(v) })}>{l}</button>
              ))}
            </div>
            <div className="row" style={{ gap: 10 }}>
              <Switch label="Hide jobs that can't sponsor" on={p.hideNoSponsor} onChange={(hideNoSponsor) => set({ hideNoSponsor })} />
              <span className="small">Hide jobs that say they can't sponsor, need US citizenship or a security clearance</span>
            </div>
            {needsSponsor(p.workAuth) && <span className="small sub">Tip: in Jobs, filter by "Sponsors visa", "Mentions STEM OPT" or "E-Verify employer". STEM OPT needs an E-Verify employer.</span>}
          </div>
        </Row>
        <Row label="Locations" desc="Cities you would work in.">
          <LocationPicker values={p.locations} onChange={(locations) => set({ locations })} />
        </Row>
        </Collapsible>
      </section>
      <section className="card pref-card">
        <Collapsible id="prefs.pay" className="pref-fold" defaultOpen={false} title={<>Pay<span className="small sub pref-why">Used to rank jobs; nothing is hidden unless you turn it on</span></>} summary={[p.minPay ? `$${p.minPay.toLocaleString()}+ per year` : "Any pay", p.hideNoPay ? "hiding jobs without pay" : "jobs without pay shown"].join(" · ")}>
        <Row label="Minimum pay" desc="Jobs below this are ranked lower. Jobs without pay follow the setting further down.">
          <div className="row" style={{ gap: 8 }}>
            <span className="sub">$</span>
            <input aria-label="Minimum base pay per year" className="input num" style={{ width: 150, height: 34 }} inputMode="numeric" value={p.minPay ? p.minPay.toLocaleString() : ""} placeholder="Any" onChange={(e) => { const n = parseInt(e.target.value.replace(/\D/g, ""), 10); set({ minPay: Number.isFinite(n) ? n : null }); }} />
            <span className="small sub">per year</span>
          </div>
        </Row>
        <Row label="Pay not listed" desc="Many postings leave pay out; in some states they must include it.">
          <div className="row" style={{ gap: 10 }}><Switch label="Hide jobs without pay" on={p.hideNoPay} onChange={(hideNoPay) => set({ hideNoPay })} /><span className="small">Hide jobs that don't list pay</span></div>
        </Row>
        </Collapsible>
      </section>
      <section className="card pref-card">
        <Collapsible id="prefs.list" className="pref-fold" defaultOpen={false} title={<>Your list<span className="small sub pref-why">Which jobs make it into For you</span></>} summary={[p.maxAgeDays ? `posted in the last ${p.maxAgeDays} days` : "any posting date", `match ${p.minMatch || 50}+`, p.exclude.length ? `skipping ${p.exclude.length} ${p.exclude.length === 1 ? "word" : "words"}` : ""].filter(Boolean).join(" · ")}>
        <Row label="How recent" desc="Only show jobs posted within this time. Changing it re-ranks your list right away; older postings come back if you widen it.">
          <div className="seg" role="radiogroup" aria-label="How recent">
            {([[3, "3 days"], [7, "1 week"], [14, "2 weeks"], [30, "1 month"], [90, "3 months"], [null, "Any time"]] as const).map(([v, l]) => (
              <button key={l} role="radio" aria-checked={(p.maxAgeDays ?? null) === v} onClick={() => set({ maxAgeDays: v })}>{l}</button>
            ))}
          </div>
        </Row>
        <Row label="Show in For you" desc="Lowest match score a job needs to appear in your list. Higher means fewer, closer matches.">
          <div className="seg" role="radiogroup" aria-label="Minimum match">
            {[[40, "40+ · broad"], [50, "50+"], [60, "60+"], [70, "70+"], [80, "80+ · close"]].map(([v, l]) => (
              <button key={v} role="radio" aria-checked={(p.minMatch || 50) === v} onClick={() => set({ minMatch: v as number })}>{l}</button>
            ))}
          </div>
        </Row>
        <Row label="Skip jobs that mention" desc="Any job with these words is hidden.">
          <Chips label="Add an exclusion" values={p.exclude} onChange={(exclude) => set({ exclude })} placeholder="e.g. clearance" />
        </Row>
        </Collapsible>
      </section>
    </div>
  );
}
