// What a posting says about work authorization. Mirrors matching::visa in the Rust core.
export interface Visa { sponsors: boolean; noSponsor: boolean; citizensOnly: boolean; opt: boolean; stemOpt: boolean; h1b: boolean; eVerify: boolean }

const NO = /(unable|not able|cannot|can't|can not|won't|will not|does not|do not|doesn't|don't|not)\s+(to\s+)?(currently\s+)?(provide|offer|support|sponsor)\w*\s*(any\s+)?(employment\s+)?(visa|sponsor|h-?1)|without\s+(the\s+)?(need\s+for\s+)?(current\s+or\s+future\s+|present\s+or\s+future\s+)?(employer\s+|visa\s+|employment\s+)?sponsorship|not\s+(be\s+)?(eligible|available|able)\s+(for|to)\s+(visa\s+)?sponsor|sponsorship\s+(is\s+)?(not|unavailable)|no\s+(visa\s+)?sponsorship/i;
const CITIZEN = /u\.?s\.?\s+citizen(ship)?\s+(is\s+)?required|must\s+be\s+(a\s+)?u\.?s\.?\s+citizen|(security|secret|top secret)\s+clearance|ts\/sci|green\s+card\s+holders?\s+only|only\s+(u\.?s\.?\s+)?citizens/i;
const YES = /visa\s+sponsorship\s+(is\s+)?(available|provided|offered)|(we|will|can|able to|happy to|open to|do)\s+(provide\s+|offer\s+)?(visa\s+)?sponsor(ship)?|sponsor(ing|s)?\s+(h-?1b|visas?|work\s+visas?)|h-?1b\s+(sponsorship|transfer)|sponsorship\s+(is\s+)?available|\bvisa:\s*yes|\bvisa\s+sponsorship\b/i;
const OPT = /\b(OPT|CPT)\b|optional\s+practical\s+training/;
const STEM = /stem[\s-]*opt/i;
const H1B = /\bh-?1-?b\b/i;
const EV = /\be-?verify/i;

const cache = new Map<string, Visa>();
export function visaOf(id: string, text: string): Visa {
  const hit = cache.get(id);
  if (hit) return hit;
  const noSponsor = NO.test(text);
  const v = { noSponsor, sponsors: !noSponsor && YES.test(text), citizensOnly: CITIZEN.test(text), opt: OPT.test(text), stemOpt: STEM.test(text), h1b: H1B.test(text), eVerify: EV.test(text) };
  cache.set(id, v);
  return v;
}

export const WORK_AUTH = [
  ["citizen", "US citizen"], ["green_card", "Green card"], ["opt", "F-1 OPT"], ["stem_opt", "STEM OPT"], ["h1b", "H-1B"], ["other_visa", "Other visa"],
] as const;

/** Whether this kind of authorization needs an employer who can sponsor (now or later). */
export const needsSponsor = (a: string) => ["opt", "stem_opt", "h1b", "other_visa"].includes(a);
