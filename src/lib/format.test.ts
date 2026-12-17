import { describe, expect, it } from "vitest";
import { list, pay, tokens } from "./format";
import type { Job } from "./api";

const job = (min: number | null, max: number | null, currency = "USD") => ({ salaryMin: min, salaryMax: max, currency }) as Job;

describe("format", () => {
  it("formats pay ranges", () => {
    expect(pay(job(185000, 230000))).toBe("$185k–$230k");
    expect(pay(job(null, 90000, "EUR"))).toBe("€90k");
    expect(pay(job(null, null))).toBe("");
  });
  it("parses stored lists safely", () => {
    expect(list('["a","b"]')).toEqual(["a", "b"]);
    expect(list("not json")).toEqual([]);
    expect(list(null)).toEqual([]);
  });
  it("shortens token counts", () => {
    expect(tokens(412000)).toBe("412k");
    expect(tokens(3_000_000)).toBe("3.0M");
  });
});
