import type { Job } from "./api";

export const score = (j: Job) => Math.round(j.finalScore || (j.aiScore ?? j.localScore));

export function pay(j: Job): string {
  if (!j.salaryMin && !j.salaryMax) return "";
  const sym = j.currency === "EUR" ? "€" : j.currency === "GBP" ? "£" : "$";
  const k = (n: number | null) => (n ? `${sym}${Math.round(n / 1000)}k` : "");
  return j.salaryMin && j.salaryMax ? `${k(j.salaryMin)}–${k(j.salaryMax)}` : k(j.salaryMin ?? j.salaryMax);
}

export function ago(iso: string | null | undefined): string {
  if (!iso) return "";
  const s = (Date.now() - new Date(iso).getTime()) / 1000;
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  const d = Math.floor(s / 86400);
  return d === 1 ? "yesterday" : `${d}d ago`;
}

export function clock(iso: string | null | undefined): string {
  if (!iso) return "";
  return new Date(iso).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
}

export function list(json: string | null): string[] {
  if (!json) return [];
  try {
    const v = JSON.parse(json);
    return Array.isArray(v) ? v.map(String) : [];
  } catch {
    return [];
  }
}

export const sourceName: Record<string, string> = { greenhouse: "Greenhouse", lever: "Lever", ashby: "Ashby", workable: "Workable", smartrecruiters: "SmartRecruiters", recruitee: "Recruitee", breezy: "Breezy", workday: "Workday", hn: "Hacker News" };

export function tokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(n >= 10_000_000 ? 0 : 1)}M`;
  if (n >= 1000) return `${Math.round(n / 1000)}k`;
  return String(n);
}

export const greeting = () => {
  const h = new Date().getHours();
  return h < 12 ? "Good morning" : h < 18 ? "Good afternoon" : "Good evening";
};
