import { describe, expect, it } from "vitest";

import type { TitanPdfCanvasBounds, TitanPdfTextBlock } from "../../src/engine/generated/api";
import { findInBlocks } from "../../src/app/find";

const box = (top: number): TitanPdfCanvasBounds => ({ left: 10, top, width: 200, height: 12 });

/** A paragraph of the given lines, each 14 points below the last. */
function block(lines: string[], pageIndex = 0): TitanPdfTextBlock {
  const bounds = { left: 10, top: 100, width: 200, height: 14 * lines.length };
  return {
    id: 1,
    pageIndex,
    bounds,
    rotationDegrees: 0,
    frame: bounds,
    text: lines.join("\n"),
    elementIds: [],
    lines: lines.map((text, index) => ({ bounds: box(100 + 14 * index), baseline: 110 + 14 * index, elementIds: [], text })),
    fontName: null,
    fontSize: 12,
    color: null,
    lineHeight: 14,
    alignment: "left",
    firstLineIndent: 0,
    listMarker: false,
    bold: false,
    italic: false,
    serif: false,
    monospace: false,
    fontKey: null,
    fontFamily: null,
    fontWeight: 400,
    spans: [],
    refusal: null,
  };
}

describe("finding words on a page", () => {
  it("finds every match, ignoring capitals unless asked", () => {
    const found = findInBlocks([block(["The cat and the hat"])], "the", false);
    expect(found.map((hit) => hit.match)).toEqual(["The", "the"]);
    expect(findInBlocks([block(["The cat and the hat"])], "the", true).map((hit) => hit.match)).toEqual(["the"]);
  });

  it("points at the line a match starts on, even when it wraps", () => {
    const found = findInBlocks([block(["first line ends with grand", "total at last"])], "grand\ntotal", false);
    expect(found).toHaveLength(1);
    expect(found[0]!.bounds.top).toBe(100);
    const second = findInBlocks([block(["first line", "second line"])], "second", false);
    expect(second[0]!.bounds.top).toBe(114);
  });

  it("takes the query as words, not as a pattern", () => {
    expect(findInBlocks([block(["a.b and axb"])], "a.b", false).map((hit) => hit.match)).toEqual(["a.b"]);
    expect(findInBlocks([block(["costs $5 (each)"])], "$5 (each)", false)).toHaveLength(1);
  });

  it("keeps offsets right after letters whose lower case is longer", () => {
    // "İ" lower-cases to two code units; matching a lower-cased copy put every
    // later match one letter out.
    const found = findInBlocks([block(["İstanbul naira ₦500"])], "₦500", false);
    expect(found[0]!.match).toBe("₦500");
    expect(found[0]!.before.endsWith("naira ")).toBe(true);
  });

  it("shows the words either side, shortened with an ellipsis", () => {
    const long = "word ".repeat(20) + "needle" + " more".repeat(20);
    const [hit] = findInBlocks([block([long])], "needle", false);
    expect(hit!.before.startsWith("…")).toBe(true);
    expect(hit!.after.endsWith("…")).toBe(true);
    expect(hit!.before.length).toBeLessThanOrEqual(33);
  });

  it("finds nothing for an empty query", () => {
    expect(findInBlocks([block(["anything"])], "  ", false)).toEqual([]);
  });
});
