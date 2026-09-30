/**
 * Marking words on a page: which rectangles a drag across text covers.
 *
 * A mark follows the words, not the paragraph. The engine reports each line of
 * a block with its own box, and `addPdfCanvasMarkup` takes one rectangle per
 * line of the selection, which is what makes a highlight sit on the text
 * rather than boxing the whole paragraph and the paper around it.
 */

import type { TitanPdfCanvasBounds, TitanPdfTextBlock } from "../engine/generated/api";

export interface Point {
  x: number;
  y: number;
}

/**
 * The columns a page's text is set in, left to right, each holding its own
 * lines top to bottom.
 *
 * Text in columns is read down one and then down the next, not across the page
 * a row at a time, so a drag down one column of a CV must not carry off the
 * sidebar beside it. A column is a band of lines that overlap one another
 * horizontally: where the page leaves a gutter with no text in it, one column
 * ends and the next begins. A line that spans a gutter: a heading across the
 * whole page: joins the bands it touches into one, which is exactly what a
 * single-column page looks like.
 */
export function textColumns(blocks: TitanPdfTextBlock[]): TitanPdfCanvasBounds[][] {
  const rects = blocks.flatMap((block) => block.lines.map((line) => line.bounds));
  if (rects.length === 0) return [];

  // Bands of overlapping horizontal extents, swept left to right.
  const byLeft = [...rects].sort((a, b) => a.left - b.left);
  const bands: Array<[number, number]> = [];
  for (const rect of byLeft) {
    const last = bands[bands.length - 1];
    if (last && rect.left <= last[1]) last[1] = Math.max(last[1], rect.left + rect.width);
    else bands.push([rect.left, rect.left + rect.width]);
  }

  const columns: TitanPdfCanvasBounds[][] = bands.map(() => []);
  for (const rect of rects) {
    let index = bands.findIndex(([left, right]) => rect.left >= left && rect.left <= right);
    if (index < 0) index = 0;
    columns[index]!.push(rect);
  }
  for (const column of columns) {
    column.sort((a, b) => {
      const sameRow = a.top < b.top + b.height && b.top < a.top + a.height;
      return sameRow ? a.left - b.left : a.top - b.top;
    });
  }
  return columns;
}

/** Every line of text on a page, in reading order: down each column in turn. */
export function textLines(blocks: TitanPdfTextBlock[]): TitanPdfCanvasBounds[] {
  return textColumns(blocks).flat();
}

/**
 * The rectangles a mark covers when a drag runs from `from` to `to` across a
 * page's text, in page points.
 *
 * A drag selects the way a reader expects: the rest of the line it started on,
 * every line between whole, and the start of the line it ended on. A drag that
 * starts and ends on one line marks only the stretch between them, and
 * dragging backwards, up the page, or right to left, selects the same text
 * as dragging forwards over it.
 *
 * A point in the gap between two lines is on neither, so it takes the nearest
 * edge of the text instead. A drag that stays inside one gap then runs from
 * the start of the line below to the end of the line above, which is nothing
 * at all, rather than marking a line it never touched.
 */
export function markupRegions(blocks: TitanPdfTextBlock[], from: Point, to: Point): TitanPdfCanvasBounds[] {
  const columns = textColumns(blocks);
  const lines = columns.flat();
  if (lines.length === 0) return [];

  // The search stays inside the point's own column, so a drag down one column
  // never reaches across the gutter.
  const placeOf = (at: Point): [number, number] => {
    let column = 0;
    let nearest = Infinity;
    let start = 0;
    let offset = 0;
    for (const [index, band] of columns.entries()) {
      const left = Math.min(...band.map((line) => line.left));
      const right = Math.max(...band.map((line) => line.left + line.width));
      const away = at.x < left ? left - at.x : at.x > right ? at.x - right : 0;
      if (away < nearest) {
        nearest = away;
        column = index;
        start = offset;
      }
      offset += band.length;
    }

    const band = columns[column]!;
    for (let index = 0; index < band.length; index++) {
      const line = band[index]!;
      const bottom = line.top + line.height;
      if (at.y >= line.top && at.y <= bottom) {
        // Inside a row: the line the point is on, or the next one along it.
        let best = index;
        for (let next = index; next < band.length; next++) {
          if (band[next]!.top >= bottom) break;
          if (band[next]!.left <= at.x) best = next;
        }
        return [start + best, at.x];
      }
      if (at.y < line.top) return [start + index, line.left];
    }
    const last = band[band.length - 1]!;
    return [start + band.length - 1, last.left + last.width];
  };

  let [startLine, startX] = placeOf(from);
  let [endLine, endX] = placeOf(to);
  if (startLine > endLine || (startLine === endLine && startX > endX)) {
    [startLine, endLine] = [endLine, startLine];
    [startX, endX] = [endX, startX];
  }

  const regions: TitanPdfCanvasBounds[] = [];
  for (let index = startLine; index <= endLine; index++) {
    const line = lines[index]!;
    const right = line.left + line.width;
    const leftAt = index === startLine ? Math.max(line.left, startX) : line.left;
    const rightAt = index === endLine ? Math.min(right, endX) : right;
    if (rightAt - leftAt <= 0.01) continue;
    regions.push({ left: leftAt, top: line.top, width: rightAt - leftAt, height: line.height });
  }
  return regions;
}
