import { useApp } from "../lib/store";
import { Icon } from "../components/ui";

export default function AssistantView() {
  const go = useApp((s) => s.go);
  return (
    <div className="page enter" style={{ maxWidth: 760 }}>
      <h1 className="h1">Assistant</h1>
      <p className="sub" style={{ marginTop: 6, maxWidth: "62ch" }}>
        Chat about your profile, jobs and applications is planned for the next build. It will answer from your local data with read-only tools, and ask before it does anything.
      </p>
      <div className="card card-pad stack" style={{ gap: 10, marginTop: 24 }}>
        <div className="row" style={{ gap: 8, fontWeight: 500 }}><Icon name="spark" size={14} />Available today</div>
        <div className="row wrap" style={{ gap: 8 }}>
          <button className="btn" onClick={() => go("jobs")}>Explain why a job matches</button>
          <button className="btn" onClick={() => go("jobs")}>Tailor my resume to a job</button>
          <button className="btn" onClick={() => go("profile")}>Check my resume's ATS score</button>
        </div>
      </div>
    </div>
  );
}
