import { useEffect, useMemo, useRef, useState } from "react";
import { api, type Answer } from "../lib/api";
import { useApp } from "../lib/store";
import { QUESTIONS, SECTIONS, SECTION_NOTE, isCustom, suggestion, type Question } from "../lib/questions";
import { Collapsible, Icon } from "./ui";
import { Sheet } from "./Sheet";

type Values = Record<string, string>;
const ASK = "Ask me each time";
const answered = (v: string | undefined) => !!v && v.trim() !== "" && v !== ASK;

/** Profile › Application answers: every common question, how many are answered, and a guided way to answer the rest. */
export function AnswersTab() {
  const { settings, fail, toast } = useApp();
  const [rows, setRows] = useState<Answer[] | null>(null);
  const [ask, setAsk] = useState<{ keys: string[]; start: number } | null>(null);
  const [editCustom, setEditCustom] = useState<Answer | null>(null);
  const load = () => api.listAnswers().then(setRows).catch(fail);
  useEffect(() => { void load(); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const values: Values = useMemo(() => Object.fromEntries((rows ?? []).map((a) => [a.key, a.value])), [rows]);
  const custom = (rows ?? []).filter((a) => isCustom(a.key) && a.value);
  const required = QUESTIONS.filter((q) => !q.optional);
  const done = required.filter((q) => answered(values[q.key])).length;
  const missing = QUESTIONS.filter((q) => !answered(values[q.key]) && !q.optional).map((q) => q.key);
  const save = async (list: Answer[], msg?: string) => {
    try { await api.saveAnswers(list); await load(); if (msg) toast(msg); } catch (e) { fail(e); }
  };
  if (!rows) return <p className="sub">Loading…</p>;
  const pct = Math.round((done / required.length) * 100);
  return (
    <div style={{ maxWidth: 760 }} className="stack answers">
      <section className="card card-pad row answers-hero" style={{ gap: 18 }}>
        <div className="answers-ring" style={{ ["--p" as string]: pct }}><span className="num">{done}/{required.length}</span></div>
        <div className="grow">
          <div style={{ fontWeight: 650, fontSize: 15 }}>{missing.length ? `${missing.length} ${missing.length === 1 ? "question" : "questions"} left` : "All common questions answered"}</div>
          <p className="small sub" style={{ marginTop: 2 }}>Auto-apply fills these on every form. Anything you leave empty is left for you to answer on the form, never guessed.</p>
        </div>
        {missing.length > 0
          ? <button className="btn btn-primary" onClick={() => setAsk({ keys: missing, start: 0 })}><Icon name="spark" size={14} />Answer {missing.length === 1 ? "it" : `the ${missing.length}`} now</button>
          : <button className="btn" onClick={() => setAsk({ keys: QUESTIONS.map((q) => q.key), start: 0 })}>Review all</button>}
      </section>

      {SECTIONS.map((sec) => {
        const qs = QUESTIONS.filter((q) => q.section === sec);
        const firstMissing = SECTIONS.find((x) => QUESTIONS.some((q) => q.section === x && !q.optional && !answered(values[q.key])));
        const req = qs.filter((q) => !q.optional);
        const left = req.filter((q) => !answered(values[q.key])).length;
        return (
          // Folded sections keep the page short; a section with a required question left open shows itself.
          <Collapsible key={sec} id={`answers.${sec}`} className="answers-sec" title={sec} defaultOpen={sec === firstMissing}
            summary={left ? `${left} required ${left === 1 ? "question" : "questions"} left` : qs.filter((q) => answered(values[q.key])).map((q) => values[q.key]).slice(0, 4).join(" · ") || "Optional"}
            actions={<span className={`small ${left ? "error-text" : "sub"}`}>{req.length ? `${req.length - left}/${req.length}` : `${qs.filter((q) => answered(values[q.key])).length}/${qs.length}`}</span>}>
            <div className="group">
              {qs.map((q) => {
                const v = values[q.key];
                const need = !q.optional && !answered(v);
                return (
                  <button key={q.key} className="group-row answer-row" data-missing={need || undefined} onClick={() => setAsk({ keys: [q.key], start: 0 })}>
                    <div className="grow" style={{ minWidth: 0, textAlign: "left" }}>
                      <div style={{ fontWeight: 500 }}>{q.question}</div>
                    </div>
                    <span className={`answer-val ${answered(v) ? "" : "empty"}`}>{answered(v) ? v : q.optional ? "Optional" : "Not answered"}</span>
                    <Icon name="chev" size={14} />
                  </button>
                );
              })}
            </div>
            {SECTION_NOTE[sec] && <p className="small sub group-foot">{SECTION_NOTE[sec]}</p>}
          </Collapsible>
        );
      })}

      <Collapsible id="answers.custom" className="answers-sec" defaultOpen={false} title="Answers saved from application forms" summary={`${custom.length} saved`} actions={<span className="small sub">{custom.length}</span>}>
        <div className="group">
          {custom.length === 0 && <div className="group-row small sub">When a form asks something new, answer it in the auto-apply panel and tick "Save for next time". It shows up here.</div>}
          {custom.map((a) => (
            <button key={a.key} className="group-row answer-row" onClick={() => setEditCustom(a)}>
              <div className="grow" style={{ minWidth: 0, textAlign: "left", fontWeight: 500 }} >{a.question}</div>
              <span className="answer-val ellipsis" style={{ maxWidth: 260 }}>{a.value}</span>
              <Icon name="chev" size={14} />
            </button>
          ))}
        </div>
      </Collapsible>

      {ask && <AskSheet keys={ask.keys} start={ask.start} values={values} workAuth={settings?.prefs.workAuth ?? ""} onClose={() => setAsk(null)} onSave={(a) => save([a])} />}
      {editCustom && <CustomSheet a={editCustom} onClose={() => setEditCustom(null)} onSave={(a, msg) => { setEditCustom(null); void save([a], msg); }} />}
    </div>
  );
}

/** One question at a time, Apple-style: big choices that advance on tap, Back and Skip, progress on top. */
export function AskSheet({ keys, start, values, workAuth, onClose, onSave }: { keys: string[]; start: number; values: Values; workAuth: string; onClose: () => void; onSave: (a: Answer) => Promise<void> | void }) {
  const qs = keys.map((k) => QUESTIONS.find((q) => q.key === k)).filter(Boolean) as Question[];
  const [i, setI] = useState(start);
  const [local, setLocal] = useState<Values>(values);
  const q = qs[i];
  const single = qs.length === 1;
  const cur = local[q.key] && local[q.key] !== ASK ? local[q.key] : "";
  const sugg = suggestion(q.key, workAuth);
  const [text, setText] = useState(cur);
  const txt = useRef<HTMLInputElement>(null);
  useEffect(() => { setText(local[q.key] && local[q.key] !== ASK ? local[q.key] : ""); if (q.kind === "text") setTimeout(() => txt.current?.focus(), 30); }, [i]); // eslint-disable-line react-hooks/exhaustive-deps
  const next = () => (i + 1 < qs.length ? setI(i + 1) : onClose());
  const put = async (value: string) => {
    setLocal({ ...local, [q.key]: value });
    await onSave({ key: q.key, question: q.question, value });
    if (single) onClose(); else next();
  };
  return (
    <Sheet title={single ? q.section : `Question ${i + 1} of ${qs.length}`} onCancel={onClose} cancelLabel={single ? "Cancel" : "Done"} width={560}>
      {!single && <div className="ask-progress"><div style={{ width: `${(i / qs.length) * 100}%` }} /></div>}
      <div className="ask">
        <div className="small sub" style={{ textTransform: "uppercase", letterSpacing: ".04em", fontWeight: 600 }}>{q.section}</div>
        <h2 className="ask-q">{q.question}</h2>
        {q.note && <p className="small sub">{q.note}</p>}
        {q.kind === "choice" ? (
          <div className="ask-options" role="radiogroup" aria-label={q.question}>
            {q.options!.map((o) => (
              <button key={o} role="radio" aria-checked={cur === o} className={`ask-opt ${cur === o ? "on" : ""}`} onClick={() => void put(o)}>
                <span className={`radio ${cur === o ? "on" : ""}`} />{o}
                {!cur && sugg === o && <span className="tag tag-orange" style={{ marginLeft: "auto" }}>From your Preferences</span>}
              </button>
            ))}
          </div>
        ) : (
          <form className="stack" style={{ gap: 10 }} onSubmit={(e) => { e.preventDefault(); void put(text.trim()); }}>
            <input ref={txt} className="input ask-input" value={text} placeholder={q.placeholder} onChange={(e) => setText(e.target.value)} />
            <div><button className="btn btn-primary" disabled={!text.trim() && !cur}>{text.trim() ? "Save" : "Clear answer"}</button></div>
          </form>
        )}
        <div className="row ask-foot">
          {!single && <button className="btn btn-quiet" disabled={i === 0} onClick={() => setI(i - 1)}><Icon name="back" size={14} />Back</button>}
          <span className="grow" />
          {cur && <button className="btn btn-quiet" onClick={() => void put("")}>{q.optional ? "Clear" : "Ask me on each form"}</button>}
          {!single && <button className="btn btn-quiet" onClick={next}>{i + 1 < qs.length ? "Skip" : "Finish"}<Icon name="forward" size={14} /></button>}
        </div>
      </div>
    </Sheet>
  );
}

function CustomSheet({ a, onClose, onSave }: { a: Answer; onClose: () => void; onSave: (a: Answer, msg: string) => void }) {
  const [v, setV] = useState(a.value);
  return (
    <Sheet title="Saved answer" onCancel={onClose} onSave={() => onSave({ ...a, value: v.trim() }, "Saved")} canSave={!!v.trim()} width={560}>
      <div className="ask">
        <h2 className="ask-q" style={{ fontSize: 17 }}>{a.question}</h2>
        <textarea className="input" rows={3} value={v} onChange={(e) => setV(e.target.value)} aria-label="Answer" />
        <div><button className="btn btn-danger btn-sm" onClick={() => onSave({ ...a, value: "" }, "Answer removed")}><Icon name="trash" size={13} />Remove this answer</button></div>
      </div>
    </Sheet>
  );
}
