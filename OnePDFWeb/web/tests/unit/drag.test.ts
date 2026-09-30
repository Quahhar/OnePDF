import { describe, expect, it } from "vitest";

import { dragEdge, dropPlace, edgePush } from "../../src/app/drag";
import type { TitanPdfCanvasBounds } from "../../src/engine/generated/api";

const box = (left: number, top: number, width: number, height: number): TitanPdfCanvasBounds => ({ left, top, width, height });

const dropped = (
  frame: TitanPdfCanvasBounds,
  dx: number,
  dy: number,
  others: TitanPdfCanvasBounds[] = [],
  tolerance = 4,
) => dropPlace({ frame, dx, dy, others, pageWidth: 600, pageHeight: 800, tolerance });

describe("where a carried paragraph lands", () => {
  it("lands where the pointer left it when nothing is near", () => {
    const place = dropped(box(100, 100, 200, 40), 37, -23);
    expect(place.bounds).toEqual(box(137, 77, 200, 40));
    expect([place.dx, place.dy]).toEqual([37, -23]);
    expect(place.verticalGuide).toBeNull();
    expect(place.horizontalGuide).toBeNull();
  });

  it("lines its left edge up with another paragraph it comes near", () => {
    const place = dropped(box(100, 400, 200, 40), -27, 0, [box(70, 60, 300, 20)]);
    expect(place.bounds.left).toBe(70);
    expect(place.verticalGuide).toBe(70);
  });

  it("leaves a paragraph alone when nothing is within reach", () => {
    const place = dropped(box(100, 400, 200, 40), -25, 0, [box(70, 60, 300, 20)]);
    expect(place.bounds.left).toBe(75);
    expect(place.verticalGuide).toBeNull();
  });

  it("takes the nearest of two lines within reach", () => {
    const place = dropped(box(100, 400, 200, 40), -2, 0, [box(96, 60, 300, 20), box(99, 90, 300, 20)]);
    expect(place.bounds.left).toBe(99);
    expect(place.verticalGuide).toBe(99);
  });

  it("lines a right edge up with another right edge", () => {
    const place = dropped(box(100, 400, 200, 40), 3, 0, [box(60, 60, 245, 20)]);
    expect(place.bounds.left + place.bounds.width).toBe(305);
    expect(place.verticalGuide).toBe(305);
  });

  it("lines centres up with each other", () => {
    const place = dropped(box(100, 400, 200, 40), 50, 0, [box(200, 60, 100, 20)]);
    expect(place.bounds.left + place.bounds.width / 2).toBe(250);
    expect(place.verticalGuide).toBe(250);
  });

  it("lines up with the middle of the page", () => {
    const place = dropped(box(100, 400, 200, 40), 98, 0);
    expect(place.bounds.left + place.bounds.width / 2).toBe(300);
    expect(place.verticalGuide).toBe(300);
  });

  it("lines rows up as well as columns, each on its own", () => {
    const place = dropped(box(100, 400, 200, 40), 60, -38, [box(20, 360, 40, 20)]);
    expect(place.bounds.top).toBe(360);
    expect(place.horizontalGuide).toBe(360);
    expect(place.bounds.left).toBe(160);
    expect(place.verticalGuide).toBeNull();
  });

  it("keeps a paragraph dragged off the top on the page", () => {
    const place = dropped(box(100, 30, 200, 40), 0, -90);
    expect(place.bounds.top).toBe(0);
    expect([place.dx, place.dy]).toEqual([0, -30]);
  });

  it("keeps one dragged off the right on the page", () => {
    const place = dropped(box(380, 100, 200, 40), 300, 0);
    expect(place.bounds.left + place.bounds.width).toBe(600);
    expect(place.bounds.width).toBe(200);
  });

  it("draws no guide for an edge the page pushed back", () => {
    // A neighbour hanging off the foot of the page would have taken the
    // paragraph with it; the page keeps it, so it is not on that line.
    const place = dropped(box(100, 760, 180, 40), 0, 4, [box(0, 795, 10, 10)]);
    expect(place.bounds.top).toBe(760);
    expect([place.dx, place.dy]).toEqual([0, 0]);
    expect(place.horizontalGuide).toBeNull();
  });

  it("lets a paragraph wider than the page keep its own left edge", () => {
    const place = dropped(box(-20, 100, 700, 40), 5, 0);
    expect(place.bounds.left).toBe(-15);
  });
});

describe("the view under a pointer at the edge", () => {
  it("stands still under a pointer in the middle", () => {
    expect(edgePush(400, 800, 64, 14)).toBe(0);
  });

  it("goes up at its fastest under a pointer at the very top", () => {
    expect(edgePush(0, 800, 64, 14)).toBe(-14);
  });

  it("goes down under a pointer at the bottom", () => {
    expect(edgePush(800, 800, 64, 14)).toBe(14);
  });

  it("goes slower the further from the edge the pointer is", () => {
    expect(edgePush(32, 800, 64, 14)).toBe(-7);
    expect(edgePush(800 - 32, 800, 64, 14)).toBe(7);
  });

  it("stands still for a pointer just inside the band", () => {
    expect(edgePush(64, 800, 64, 14)).toBe(0);
  });

  it("never scrolls a view with no room for two bands", () => {
    expect(edgePush(4, 120, 64, 14)).toBe(0);
  });

  it("goes no faster than its fastest for a pointer past the edge", () => {
    expect(edgePush(-40, 800, 64, 14)).toBe(-14);
    expect(edgePush(900, 800, 64, 14)).toBe(14);
  });
});

describe("lengthening a paragraph's box by its side handles", () => {
  const stretch = (
    frame: TitanPdfCanvasBounds,
    edge: "left" | "right",
    dx: number,
    others: TitanPdfCanvasBounds[] = [],
    tolerance = 4,
  ) => dragEdge({ frame, edge, dx, others, pageWidth: 600, tolerance });

  it("moves only the left edge, keeping the right where it was", () => {
    const { bounds } = stretch(box(100, 100, 200, 40), "left", -30);
    expect(bounds.left).toBe(70);
    expect(bounds.width).toBe(230);
    expect(bounds.left + bounds.width).toBe(300);
    expect(bounds.top).toBe(100);
    expect(bounds.height).toBe(40);
  });

  it("moves only the right edge, keeping the left where it was", () => {
    const { bounds } = stretch(box(100, 100, 200, 40), "right", 50);
    expect(bounds.left).toBe(100);
    expect(bounds.width).toBe(250);
  });

  it("shortens the box when the handle is dragged inwards", () => {
    const { bounds } = stretch(box(100, 100, 200, 40), "right", -60);
    expect(bounds.width).toBe(140);
  });

  it("never lets a box become narrower than a box can be", () => {
    const { bounds } = stretch(box(100, 100, 200, 40), "right", -400);
    expect(bounds.width).toBe(24);
    expect(bounds.left).toBe(100);
  });

  it("never lets the left edge pass the right one", () => {
    const { bounds } = stretch(box(100, 100, 200, 40), "left", 400);
    expect(bounds.left).toBe(276);
    expect(bounds.width).toBe(24);
  });

  it("keeps the box on the page", () => {
    const { bounds } = stretch(box(100, 100, 200, 40), "left", -200);
    expect(bounds.left).toBe(0);
    expect(bounds.width).toBe(300);
  });

  it("lines the edge up with another paragraph's edge", () => {
    const { bounds, verticalGuide } = stretch(box(100, 100, 200, 40), "left", -28, [box(70, 400, 300, 20)]);
    expect(bounds.left).toBe(70);
    expect(verticalGuide).toBe(70);
  });

  it("leaves the edge alone when nothing is within reach", () => {
    const { bounds, verticalGuide } = stretch(box(100, 100, 200, 40), "left", -25, [box(70, 400, 300, 20)]);
    expect(bounds.left).toBe(75);
    expect(verticalGuide).toBeNull();
  });

  it("lines up with the middle of the page", () => {
    const { bounds, verticalGuide } = stretch(box(100, 100, 150, 40), "right", 52);
    expect(bounds.left + bounds.width).toBe(300);
    expect(verticalGuide).toBe(300);
  });

  it("draws no guide for an edge the page pushed back", () => {
    const { bounds, verticalGuide } = stretch(box(100, 100, 200, 40), "left", -102, [box(-3, 400, 10, 10)]);
    expect(bounds.left).toBe(0);
    expect(verticalGuide).toBeNull();
  });
});
