import { describe, expect, it } from "vitest";

import { parsePageRanges } from "../../src/app/pageRanges";

const pages = (written: string, count = 10) => {
  const read = parsePageRanges(written, count);
  return "pages" in read ? read.pages : read.error;
};

describe("pages written the way people write them", () => {
  it("reads single pages and ranges, zero-based, in the order written", () => {
    expect(pages("1-3, 5")).toEqual([0, 1, 2, 4]);
    expect(pages("5, 1-2")).toEqual([4, 0, 1]);
    expect(pages(" 7 ")).toEqual([6]);
    expect(pages("2;4")).toEqual([1, 3]);
  });

  it("runs an open end to the first or last page", () => {
    expect(pages("8-")).toEqual([7, 8, 9]);
    expect(pages("-2")).toEqual([0, 1]);
  });

  it("reads a backwards range forwards, and any dash as a dash", () => {
    expect(pages("5-2")).toEqual([1, 2, 3, 4]);
    expect(pages("1–3")).toEqual([0, 1, 2]);
    expect(pages("1 — 2")).toEqual([0, 1]);
  });

  it("keeps each page once", () => {
    expect(pages("3, 3, 1-3")).toEqual([2, 0, 1]);
  });

  it("says what is wrong rather than guessing", () => {
    expect(pages("")).toMatch(/Type the pages/);
    expect(pages("11")).toMatch(/no page 11/);
    expect(pages("0")).toMatch(/no page 0/);
    expect(pages("9-12")).toMatch(/reaches past/);
    expect(pages("two")).toMatch(/not a page/);
    expect(pages("-")).toMatch(/not a page/);
  });
});
