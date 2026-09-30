import { describe, expect, it } from "vitest";

import { collisions, named, overlapping } from "../../src/app/collisions";

const box = (left: number, top: number, width: number, height: number) => ({ left, top, width, height });
const paragraph = (text: string, bounds: ReturnType<typeof box>) => ({ text, bounds });

describe("what a paragraph that grew runs into", () => {
  // The CV this was found on: a six-line paragraph gains a seventh and draws it
  // over the heading below.
  const heading = paragraph("Flutter Experience", box(261.5, 418.4, 97.2, 10));
  const date = paragraph("2022 - 2024", box(526.9, 417, 50.1, 9));
  const before = paragraph("Developed pure backend logic", box(274.9, 331.3, 295.1, 78));

  it("names what the new last line was drawn over", () => {
    const grown = paragraph("Developed pure backend logic, and more", box(274.9, 331.3, 295.1, 92));
    const hit = collisions(before, grown.text, [heading, grown, date]);
    expect(hit.map((block) => block.text)).toEqual(["Flutter Experience", "2022 - 2024"]);
  });

  it("says nothing when the paragraph still fits", () => {
    const shorter = paragraph("Developed pure backend", box(274.9, 331.3, 295.1, 64));
    expect(collisions(before, shorter.text, [heading, shorter, date])).toEqual([]);
  });

  it("leaves alone an overlap the page was designed with", () => {
    // A caption set over a picture's label from the start: not the edit's doing.
    const label = paragraph("Label", box(280, 350, 60, 10));
    const grown = paragraph("Developed pure backend logic, and more", box(274.9, 331.3, 295.1, 78));
    expect(collisions(before, grown.text, [label, grown])).toEqual([]);
  });

  it("says nothing when the paragraph cannot be found again", () => {
    expect(collisions(before, "something else", [heading, date])).toEqual([]);
  });

  it("does not count lines that only touch", () => {
    expect(overlapping(box(0, 0, 100, 10), box(0, 10, 100, 10))).toBe(false);
    expect(overlapping(box(0, 0, 100, 10), box(0, 9, 100, 10))).toBe(false);
    expect(overlapping(box(0, 0, 100, 10), box(0, 5, 100, 10))).toBe(true);
  });

  it("names a paragraph by its first words", () => {
    expect(named(paragraph("Mr Ogunlana", box(0, 0, 1, 1)))).toBe("“Mr Ogunlana”");
    expect(named(paragraph("Developed pure backend logic using Python and used libraries", box(0, 0, 1, 1)))).toBe(
      "“Developed pure backend logic u…”",
    );
  });
});
