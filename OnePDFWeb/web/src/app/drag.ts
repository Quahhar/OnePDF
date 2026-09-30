/**
 * Moving a paragraph around its page: where one being dragged comes to rest,
 * and when the page itself has to move to let the drag carry on.
 *
 * The rule for coming to rest is the engine's own (`canvas.rs`
 * `snapped_delta`), so what the pointer sees and what a save writes agree.
 */

import type { TitanPdfCanvasBounds } from "../engine/generated/api";

export interface DropPlace {
  /** Where the paragraph now is, in page points. */
  bounds: TitanPdfCanvasBounds;
  /** How far it has actually travelled: the drag, lined up and kept on the page. */
  dx: number;
  dy: number;
  /**
   * The column and the row it came level with, when it came level with one, in
   * page points. What the guides drawn across the page are.
   */
  verticalGuide: number | null;
  horizontalGuide: number | null;
}

export interface DropQuery {
  /** The paragraph's frame where the page draws it. */
  frame: TitanPdfCanvasBounds;
  /** How far the pointer has travelled, in page points. */
  dx: number;
  dy: number;
  /** The other paragraphs on the page, to line up with. */
  others: TitanPdfCanvasBounds[];
  pageWidth: number;
  pageHeight: number;
  /** How near counts as level, in page points. */
  tolerance: number;
}

/**
 * Where a paragraph dragged by `dx`/`dy` lands.
 *
 * A pointer is not precise enough to line one paragraph up with another by
 * eye, so an edge or a centre that comes within `tolerance` of another's, or
 * of the page's own edges and middle: takes its place exactly, and the line it
 * took is reported so it can be drawn. The nearest of all of them wins, and
 * nothing moves further than the tolerance.
 *
 * The paragraph is then kept on its page. Text carried over the edge would be
 * text nobody can read or reach again.
 */
export function dropPlace({ frame, dx, dy, others, pageWidth, pageHeight, tolerance }: DropQuery): DropPlace {
  const columns = [0, pageWidth / 2, pageWidth];
  const rows = [0, pageHeight / 2, pageHeight];
  for (const other of others) {
    columns.push(other.left, other.left + other.width / 2, other.left + other.width);
    rows.push(other.top, other.top + other.height / 2, other.top + other.height);
  }
  const across = snapped([frame.left, frame.left + frame.width / 2, frame.left + frame.width], dx, tolerance, columns);
  const down = snapped([frame.top, frame.top + frame.height / 2, frame.top + frame.height], dy, tolerance, rows);

  // One that will not fit on the page keeps its own edge rather than being
  // pinned by an edge it is bigger than.
  const onPage = (start: number, span: number, within: number) =>
    span >= within ? start : Math.min(Math.max(start, 0), within - span);
  const movedLeft = frame.left + across.travel;
  const movedTop = frame.top + down.travel;
  const left = onPage(movedLeft, frame.width, pageWidth);
  const top = onPage(movedTop, frame.height, pageHeight);
  return {
    bounds: { left, top, width: frame.width, height: frame.height },
    dx: left - frame.left,
    dy: top - frame.top,
    // A guide the edge of the page pulled the paragraph back off is not one it
    // is standing on.
    verticalGuide: left === movedLeft ? across.guide : null,
    horizontalGuide: top === movedTop ? down.guide : null,
  };
}

/**
 * The travel nearest `requested` that puts one of `anchors` on one of
 * `guides`, and that guide, or `requested` itself when none is within
 * `tolerance`.
 */
function snapped(
  anchors: number[],
  requested: number,
  tolerance: number,
  guides: number[],
): { travel: number; guide: number | null } {
  let best: number | null = null;
  let onto: number | null = null;
  for (const anchor of anchors) {
    for (const guide of guides) {
      const adjustment = guide - (anchor + requested);
      if (Math.abs(adjustment) > tolerance) continue;
      if (best !== null && Math.abs(adjustment) >= Math.abs(best)) continue;
      best = adjustment;
      onto = guide;
    }
  }
  return best === null ? { travel: requested, guide: null } : { travel: requested + best, guide: onto };
}

/**
 * How far to scroll a view this frame to follow a pointer at `at` along an
 * axis `span` long: nothing until the pointer comes within `band` of one end,
 * then up to `speed` at the very edge.
 *
 * Positive scrolls towards the end of the axis: the view goes down when the
 * pointer is held at the bottom, bringing what is below it into sight. A view
 * with no room for two bands never scrolls itself: the whole of it is within
 * reach of the pointer already.
 */
export function edgePush(at: number, span: number, band: number, speed: number): number {
  if (span <= 2 * band || band <= 0) return 0;
  if (at < band) return -speed * (1 - Math.max(at, 0) / band);
  if (at > span - band) return speed * (1 - Math.max(span - at, 0) / band);
  return 0;
}

/** Which edge of a paragraph's box a drag has hold of. */
export type Edge = "left" | "right";

/**
 * Where a paragraph's box reaches when one of its side handles is dragged by
 * `dx` points.
 *
 * Only that edge moves: dragging the left handle leftwards lengthens the box
 * to the left and leaves the right edge where it was. A paragraph's box is its
 * wrapping frame, so a wider box means longer lines, never bigger type.
 *
 * The edge lines up with the other paragraphs' edges and centres, and with the
 * page's, by the same rule a move does, and the box is kept on the page and
 * never narrower than `least`.
 */
export function dragEdge({
  frame,
  edge,
  dx,
  others,
  pageWidth,
  tolerance,
  least = 24,
}: {
  frame: TitanPdfCanvasBounds;
  edge: Edge;
  dx: number;
  others: TitanPdfCanvasBounds[];
  pageWidth: number;
  tolerance: number;
  least?: number;
}): { bounds: TitanPdfCanvasBounds; verticalGuide: number | null } {
  const columns = [0, pageWidth / 2, pageWidth];
  for (const other of others) {
    columns.push(other.left, other.left + other.width / 2, other.left + other.width);
  }
  const right = frame.left + frame.width;
  const anchor = edge === "left" ? frame.left : right;
  const { travel, guide } = snapped([anchor], dx, tolerance, columns);

  const wanted = anchor + travel;
  const bounds =
    edge === "left"
      ? { ...frame, left: Math.min(Math.max(wanted, 0), right - least), width: 0 }
      : { ...frame, width: Math.min(Math.max(wanted, frame.left + least), pageWidth) - frame.left };
  if (edge === "left") bounds.width = right - bounds.left;
  const landed = edge === "left" ? bounds.left : bounds.left + bounds.width;
  return { bounds, verticalGuide: landed === wanted ? guide : null };
}
