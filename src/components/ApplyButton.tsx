import type { Job } from "../lib/api";
import { useApp } from "../lib/store";
import { Icon } from "./ui";

const STATUS: Record<string, string> = { applied: "Applied", assessment: "Assessment", interviewing: "Interviewing", offer: "Offer", rejected: "Closed", withdrawn: "Withdrawn" };
const DRAFT_NEEDS = new Set(["needs_input", "needs_login", "waiting_form", "attention", "blocked", "stopped"]);

/** The job's one action, live from its real state: Auto-apply → Continue (a draft) → Review & submit → Applied (status
 *  from Applications). Every state does something: opening the draft where it stopped, or the application's timeline. */
export function ApplyButton({ j, size = "sm", stop = true }: { j: Job; size?: "sm" | "md"; stop?: boolean }) {
  const { openBrowser, go } = useApp();
  const cls = size === "sm" ? "btn-sm" : "";
  const ico = size === "sm" ? 13 : 14;
  const click = (fn: () => void) => (e: React.MouseEvent) => { if (stop) e.stopPropagation(); fn(); };
  if (j.appStatus) {
    const label = STATUS[j.appStatus] ?? "Applied";
    const tone = j.appStatus === "offer" || j.appStatus === "interviewing" ? "applied-hot" : j.appStatus === "rejected" || j.appStatus === "withdrawn" ? "applied-closed" : "";
    return (
      <button className={`btn ${cls} btn-applied ${tone}`} title="Open this application's timeline" onClick={click(() => go("applications", j.id))}>
        <Icon name="check" size={ico} stroke={2.4} />{label}
      </button>
    );
  }
  if (j.draftStatus && j.draftStatus !== "confirmed") {
    const review = j.draftStatus === "review" || j.draftStatus === "submitted_on_page";
    return (
      <button className={`btn ${cls} ${review ? "btn-review" : "btn-draft"}`} title={review ? "Filled and waiting at the employer's Review page" : "An application in progress: pick up where it stopped"} onClick={click(() => openBrowser(j.id, false))}>
        {review ? <Icon name="check" size={ico} /> : <Icon name="play" size={ico} />}{review ? "Review & submit" : DRAFT_NEEDS.has(j.draftStatus) ? "Continue" : "In progress"}
      </button>
    );
  }
  return <button className={`btn btn-primary ${cls}`} onClick={click(() => openBrowser(j.id, true))}><Icon name="bolt" size={ico} />Auto-apply</button>;
}
