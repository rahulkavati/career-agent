import { useEffect, useState } from "react";
import { api, type Discovered } from "../lib/api";
import { useApp } from "../lib/store";
import { sourceName } from "../lib/format";
import { Icon, Logo } from "./ui";

/** New companies the agent found in hiring posts. Nothing is watched until the user adds it. */
export function DiscoverSheet({ onClose }: { onClose: (changed: boolean) => void }) {
  const { fail, toast } = useApp();
  const [items, setItems] = useState<Discovered[] | null>(null);
  const [changed, setChanged] = useState(false);
  useEffect(() => { api.discovered().then(setItems).catch(fail); }, [fail]);
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose(changed);
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose, changed]);

  const decide = async (list: Discovered[], add: boolean) => {
    try {
      const n = await api.decideDiscovered(list.map((d) => [d.ats, d.slug]), add);
      setItems((xs) => xs?.filter((x) => !list.includes(x)) ?? null);
      setChanged(true);
      if (list.length > 1) toast(add ? `Watching ${n} new companies` : `Declined ${n} companies`);
    } catch (e) { fail(e); }
  };

  return (
    <div className="modal-back" onMouseDown={(e) => e.target === e.currentTarget && onClose(changed)}>
      <div className="sheet" role="dialog" aria-modal="true" aria-labelledby="disc-title">
        <header className="sheet-head">
          <span style={{ width: 64 }} />
          <div className="stack" style={{ alignItems: "center", gap: 2 }}>
            <h2 id="disc-title" className="sheet-title">New companies found</h2>
            <span className="small sub">{items ? `${items.length} waiting for your decision` : "Loading"}</span>
          </div>
          <button className="btn btn-quiet" style={{ width: 64, color: "var(--accent-text)" }} onClick={() => onClose(changed)}>Done</button>
        </header>
        <p className="small sub" style={{ padding: "0 24px 12px", textAlign: "center" }}>
          The agent spotted these hiring in Hacker News posts and checked that their job boards are open. Add the ones you want it to watch.
        </p>
        <div className="pane grow" style={{ padding: "0 20px" }}>
          {items && items.length === 0 && <div className="stack" style={{ alignItems: "center", padding: "40px 0", gap: 8 }}><Icon name="check" size={28} /><span className="sub">You're all caught up.</span></div>}
          <ul className="group">
            {items?.map((d) => (
              <li key={`${d.ats}:${d.slug}`} className="group-row">
                <Logo name={d.name} size={36} />
                <div className="grow" style={{ minWidth: 0 }}>
                  <div className="ellipsis" style={{ fontWeight: 600 }}>{d.name}</div>
                  <div className="small sub">{d.jobs} open job{d.jobs === 1 ? "" : "s"} · {sourceName[d.ats] ?? d.ats} · found on {d.source}</div>
                </div>
                <button className="btn btn-sm btn-quiet" onClick={() => void decide([d], false)}>Decline</button>
                <button className="btn btn-sm btn-soft" onClick={() => void decide([d], true)}><Icon name="plus" size={12} />Add</button>
              </li>
            ))}
          </ul>
        </div>
        {items && items.length > 1 && (
          <footer className="row" style={{ padding: "14px 20px", gap: 8, borderTop: "1px solid var(--line)" }}>
            <button className="btn" onClick={() => void decide(items, false)}>Decline all</button>
            <span className="grow" />
            <button className="btn btn-primary" onClick={() => void decide(items, true)}><Icon name="plus" size={14} />Add all {items.length}</button>
          </footer>
        )}
      </div>
    </div>
  );
}
