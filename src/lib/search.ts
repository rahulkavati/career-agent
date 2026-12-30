/**
 * The preview's copy of the native search (SQLite FTS5 over title, company and description, porter + unicode61): every
 * word must start a word in the job, case-insensitive, punctuation ignored. Without it the preview ignored the search.
 */
export function matchesSearch(j: { title: string; company: string; description?: string | null }, search?: string | null): boolean {
  const terms = (search ?? "").split(/\s+/).map((w) => w.replace(/[^\p{L}\p{N}]/gu, "").toLowerCase()).filter(Boolean);
  if (!terms.length) return true;
  const words = `${j.title} ${j.company} ${j.description ?? ""}`.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  return terms.every((t) => words.some((w) => w.startsWith(t)));
}
