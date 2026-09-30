/**
 * Finding words on the pages, as the engine reads them into paragraphs.
 *
 * A match is looked for in the paragraph's whole text, so a phrase that wraps
 * onto the next line is still found; it is then pointed at by the line it
 * starts on, which is what a person's eye goes to.
 */

import type { TitanPdfCanvasBounds, TitanPdfTextBlock } from "../engine/generated/api";

export interface Found {
  pageIndex: number;
  bounds: TitanPdfCanvasBounds;
  /** The words either side of the match, with the match itself between. */
  before: string;
  match: string;
  after: string;
}

/** How much of the paragraph to show either side of a match, in characters. */
const CONTEXT = 32;

/** Every match of `query` in one page's paragraphs, in reading order. */
export function findInBlocks(blocks: readonly TitanPdfTextBlock[], query: string, matchCase: boolean): Found[] {
  if (query.trim() === "") return [];
  // Matched on the text as it is rather than on a lower-cased copy: lower
  // casing can change a string's length ("İ" becomes two code units), and
  // every offset after it would then point at the wrong letters.
  const pattern = new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), matchCase ? "gu" : "giu");
  const found: Found[] = [];
  for (const block of blocks) {
    // Where each line starts in the paragraph's text, found in order so a
    // line repeated in the paragraph maps to the right occurrence.
    const starts: number[] = [];
    let cursor = 0;
    for (const line of block.lines) {
      const at = block.text.indexOf(line.text, cursor);
      starts.push(at);
      if (at >= 0) cursor = at + line.text.length;
    }
    for (const hit of block.text.matchAll(pattern)) {
      const at = hit.index;
      const end = at + hit[0].length;
      let line = -1;
      for (let index = 0; index < starts.length; index++) {
        const start = starts[index]!;
        if (start >= 0 && start <= at) line = index;
      }
      found.push({
        pageIndex: block.pageIndex,
        bounds: line >= 0 ? block.lines[line]!.bounds : block.bounds,
        before: (at > CONTEXT ? "…" : "") + block.text.slice(Math.max(0, at - CONTEXT), at).replace(/\s+/g, " "),
        match: hit[0],
        after: block.text.slice(end, end + CONTEXT).replace(/\s+/g, " ") + (end + CONTEXT < block.text.length ? "…" : ""),
      });
    }
  }
  return found;
}
