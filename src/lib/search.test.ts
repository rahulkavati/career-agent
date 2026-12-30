import { describe, expect, it } from "vitest";
import { matchesSearch } from "./search";

// The preview's search must behave like the native one (FTS5 prefix match on title, company and description).
const job = { title: "Senior Frontend Engineer", company: "Northbeam", description: "React, TypeScript and design systems. C++ a plus." };

describe("preview search matches the native contract", () => {
  it("matches everything when the search is empty or blank", () => {
    expect(matchesSearch(job, "")).toBe(true);
    expect(matchesSearch(job, "   ")).toBe(true);
    expect(matchesSearch(job, null)).toBe(true);
  });
  it("is case-insensitive and matches the start of words", () => {
    expect(matchesSearch(job, "FRONTEND")).toBe(true);
    expect(matchesSearch(job, "fronten")).toBe(true);
    expect(matchesSearch(job, "north")).toBe(true);
    expect(matchesSearch(job, "ontend")).toBe(false);
  });
  it("needs every word, from any of title, company or description", () => {
    expect(matchesSearch(job, "react northbeam")).toBe(true);
    expect(matchesSearch(job, "react zzzz")).toBe(false);
  });
  it("returns nothing for an unmatched term", () => {
    expect(matchesSearch(job, "zzzz")).toBe(false);
  });
  it("ignores punctuation the way the native search does", () => {
    expect(matchesSearch(job, "c++")).toBe(true);
    expect(matchesSearch(job, "typescript,")).toBe(true);
  });
});
