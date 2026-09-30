import { describe, expect, it } from "vitest";

import { markupRegions, textColumns, textLines } from "../../src/app/markup";
import type { TitanPdfCanvasBounds, TitanPdfTextBlock } from "../../src/engine/generated/api";

const box = (left: number, top: number, width: number, height: number): TitanPdfCanvasBounds => ({ left, top, width, height });

const block = (id: number, lines: TitanPdfCanvasBounds[]): TitanPdfTextBlock =>
  ({
    id,
    lines: lines.map((bounds) => ({ bounds, baseline: bounds.top + 8, elementIds: [], text: "x" })),
  }) as unknown as TitanPdfTextBlock;

// Two paragraphs: three lines at 100/112/124, then two at 200/212, all 100 wide at x=20.
const page = [
  block(1, [box(20, 100, 100, 12), box(20, 112, 100, 12), box(20, 124, 100, 12)]),
  block(2, [box(20, 200, 100, 12), box(20, 212, 100, 12)]),
];

describe("the text a drag marks", () => {
  it("marks only the stretch dragged along one line", () => {
    expect(markupRegions(page, { x: 40, y: 106 }, { x: 80, y: 106 })).toEqual([box(40, 100, 40, 12)]);
  });

  it("marks the same stretch dragged backwards", () => {
    expect(markupRegions(page, { x: 80, y: 106 }, { x: 40, y: 106 })).toEqual(
      markupRegions(page, { x: 40, y: 106 }, { x: 80, y: 106 }),
    );
  });

  it("runs to the end of the first line and the start of the last", () => {
    expect(markupRegions(page, { x: 60, y: 106 }, { x: 45, y: 128 })).toEqual([
      box(60, 100, 60, 12),
      box(20, 112, 100, 12),
      box(20, 124, 25, 12),
    ]);
  });

  it("crosses from one paragraph into the next", () => {
    expect(markupRegions(page, { x: 70, y: 130 }, { x: 60, y: 206 })).toEqual([
      box(70, 124, 50, 12),
      box(20, 200, 40, 12),
    ]);
  });

  it("marks every line between, whole", () => {
    const regions = markupRegions(page, { x: 20, y: 102 }, { x: 120, y: 214 });
    expect(regions.length).toBe(5);
    expect(regions[0]).toEqual(box(20, 100, 100, 12));
    expect(regions[4]).toEqual(box(20, 212, 100, 12));
  });

  it("marks nothing when a drag stays inside one gap", () => {
    expect(markupRegions(page, { x: 40, y: 150 }, { x: 80, y: 152 })).toEqual([]);
  });

  it("marks nothing on a page with no text", () => {
    expect(markupRegions([], { x: 0, y: 0 }, { x: 50, y: 50 })).toEqual([]);
  });

  it("drops a line the drag only grazes the edge of", () => {
    const regions = markupRegions(page, { x: 60, y: 106 }, { x: 20, y: 128 });
    expect(regions.length).toBe(2);
    expect(regions[1]).toEqual(box(20, 112, 100, 12));
  });
});

describe("the lines on a page", () => {
  it("come back top to bottom, and left to right within a row", () => {
    const rows = textLines([block(1, [box(120, 20, 60, 12), box(20, 21, 60, 12), box(20, 0, 60, 12)])]);
    expect(rows.map((r) => r.left)).toEqual([20, 20, 120]);
    expect(rows[0]!.top).toBe(0);
  });
});

describe("columns", () => {
  // A sidebar at x 20-120 and a main column at x 240-560, as a CV is set.
  const twoColumns = [
    block(1, [box(20, 100, 100, 12), box(20, 112, 100, 12)]),
    block(2, [box(240, 90, 320, 12), box(240, 102, 320, 12), box(240, 114, 320, 12)]),
  ];

  it("are found where the page leaves a gutter", () => {
    const columns = textColumns(twoColumns);
    expect(columns.length).toBe(2);
    expect(columns[0]!.length).toBe(2);
    expect(columns[1]!.length).toBe(3);
    expect(columns[0]![0]!.left).toBe(20);
    expect(columns[1]![0]!.left).toBe(240);
  });

  it("are read down one and then down the next", () => {
    expect(textLines(twoColumns).map((r) => r.top)).toEqual([100, 112, 90, 102, 114]);
  });

  it("keep a drag down one column out of the other", () => {
    const regions = markupRegions(twoColumns, { x: 300, y: 95 }, { x: 400, y: 118 });
    expect(regions.length).toBe(3);
    for (const region of regions) expect(region.left).toBeGreaterThanOrEqual(240);
  });

  it("let a drag from one column into the next take the rest of the first", () => {
    const regions = markupRegions(twoColumns, { x: 60, y: 105 }, { x: 400, y: 106 });
    expect(regions[0]).toEqual(box(60, 100, 60, 12));
    expect(regions[regions.length - 1]!.left).toBe(240);
    expect(regions.length).toBe(4);
  });

  it("become one column when a line spans the gutter", () => {
    expect(textColumns([...twoColumns, block(3, [box(20, 60, 540, 12)])]).length).toBe(1);
  });

  it("treats a page of one column as one column", () => {
    expect(textColumns([block(1, [box(20, 100, 100, 12)])]).length).toBe(1);
  });
});
