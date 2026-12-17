// The questions application forms ask most often. Answers are saved on this computer and used by auto-apply.
// An empty answer means "ask me": auto-apply leaves that field for the user. Matching patterns live in autofill.js.
import { needsSponsor } from "./visa";

export type QKind = "choice" | "text";
export interface Question { key: string; section: string; question: string; kind: QKind; options?: string[]; placeholder?: string; note?: string; optional?: boolean }

const DECLINE = "Decline to self-identify";

export const SECTIONS = ["Work authorization", "Availability", "Pay", "Background", "Voluntary self-identification"] as const;

export const QUESTIONS: Question[] = [
  { key: "work_auth_us", section: "Work authorization", question: "Are you legally authorized to work in the United States?", kind: "choice", options: ["Yes", "No"] },
  { key: "sponsorship", section: "Work authorization", question: "Will you now or in the future require visa sponsorship?", kind: "choice", options: ["Yes", "No"], note: "Students on OPT or STEM OPT usually answer Yes, since H-1B comes later." },
  { key: "visa_status", section: "Work authorization", question: "What is your current work authorization?", kind: "choice", options: ["F-1 OPT", "F-1 STEM OPT", "F-1 CPT", "H-1B", "Green card holder", "US citizen", "Other"] },
  { key: "over_18", section: "Work authorization", question: "Are you at least 18 years old?", kind: "choice", options: ["Yes", "No"] },
  { key: "background_check", section: "Work authorization", question: "Are you willing to complete a background check?", kind: "choice", options: ["Yes", "No"] },

  { key: "start_date", section: "Availability", question: "When can you start?", kind: "text", placeholder: "January 2027, or 2 weeks after an offer" },
  { key: "notice", section: "Availability", question: "Notice period", kind: "choice", options: ["Immediately", "2 weeks", "1 month", "More than 1 month"] },
  { key: "relocate", section: "Availability", question: "Are you willing to relocate?", kind: "choice", options: ["Yes", "No"] },
  { key: "work_mode", section: "Availability", question: "Which work arrangement do you prefer?", kind: "choice", options: ["Remote", "Hybrid", "On-site", "Open to any"] },
  { key: "onsite_ok", section: "Availability", question: "Can you work on-site or in the office when asked?", kind: "choice", options: ["Yes", "No"] },
  { key: "travel", section: "Availability", question: "Are you willing to travel for work?", kind: "choice", options: ["Yes", "No"] },

  { key: "salary", section: "Pay", question: "Expected salary", kind: "text", placeholder: "$120,000", note: "Leave empty to be asked for each job." },

  { key: "years_exp", section: "Background", question: "Years of professional experience", kind: "text", placeholder: "2" },
  { key: "education_level", section: "Background", question: "Highest level of education", kind: "choice", options: ["High school", "Associate degree", "Bachelor's degree", "Master's degree", "Doctorate"] },
  { key: "worked_here", section: "Background", question: "Have you worked for the company before?", kind: "choice", options: ["No", "Yes"], note: "Used only when you haven't worked for any company you apply to." },
  { key: "non_compete", section: "Background", question: "Are you bound by a non-compete agreement?", kind: "choice", options: ["No", "Yes"] },
  { key: "hear_about", section: "Background", question: "How did you hear about the job?", kind: "choice", options: ["LinkedIn", "Company website", "Job board", "Referral", "Other"] },
  { key: "languages", section: "Background", question: "Languages you speak", kind: "text", placeholder: "English, Hindi, Telugu", optional: true },
  { key: "pronouns", section: "Background", question: "Pronouns", kind: "text", placeholder: "he/him", optional: true },

  { key: "gender", section: "Voluntary self-identification", question: "Gender", kind: "choice", options: ["Male", "Female", "Non-binary", DECLINE] },
  { key: "hispanic", section: "Voluntary self-identification", question: "Are you Hispanic or Latino?", kind: "choice", options: ["Yes", "No", DECLINE] },
  { key: "race", section: "Voluntary self-identification", question: "Race", kind: "choice", options: ["American Indian or Alaska Native", "Asian", "Black or African American", "Native Hawaiian or Other Pacific Islander", "White", "Two or more races", DECLINE] },
  { key: "veteran", section: "Voluntary self-identification", question: "Veteran status", kind: "choice", options: ["I am not a protected veteran", "I identify as a protected veteran", DECLINE] },
  { key: "disability", section: "Voluntary self-identification", question: "Disability status", kind: "choice", options: ["No, I don't have a disability", "Yes, I have a disability", DECLINE] },
];

export const SECTION_NOTE: Record<string, string> = {
  "Voluntary self-identification": "US employers ask these for equal-opportunity reporting. Answering is optional and doesn't affect your application.",
  "Work authorization": "Answer these the same way on every form. They decide which jobs you can be considered for.",
};

/** Suggested answers from what the user already set in Preferences, shown pre-selected but saved only when confirmed. */
export function suggestion(key: string, workAuth: string): string | undefined {
  if (!workAuth) return undefined;
  if (key === "work_auth_us") return workAuth === "other_visa" ? undefined : "Yes";
  if (key === "sponsorship") return needsSponsor(workAuth) ? "Yes" : "No";
  if (key === "visa_status") return ({ citizen: "US citizen", green_card: "Green card holder", opt: "F-1 OPT", stem_opt: "F-1 STEM OPT", h1b: "H-1B" } as Record<string, string>)[workAuth];
  return undefined;
}

export const isCustom = (key: string) => key.startsWith("custom:");
