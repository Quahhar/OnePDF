import type { TitanPdfCanvasBounds } from "../engine/generated/api";

/** What a paragraph is here: where it is and what it says. */
interface Paragraph {
  text: string;
  bounds: TitanPdfCanvasBounds;
}

/**
 * How much two boxes have to share, in points each way, to count as one
 * running into the other. A paragraph's box is its ink, so neighbouring lines
 * never share this much; a line set on top of another always does.
 */
const MEETS = 2;

export function overlapping(a: TitanPdfCanvasBounds, b: TitanPdfCanvasBounds): boolean {
  const across = Math.min(a.left + a.width, b.left + b.width) - Math.max(a.left, b.left);
  const down = Math.min(a.top + a.height, b.top + b.height) - Math.max(a.top, b.top);
  return across > MEETS && down > MEETS;
}

/**
 * The paragraphs an edit ran a paragraph into.
 *
 * A PDF has no flow: a paragraph that grows by a line is drawn over whatever
 * was below it, and nothing below moves to make room. Moving it for them would
 * be a guess: the dots, rules and bullets drawn beside a paragraph are not
 * text and would stay where they were, so the person is told instead, and can
 * shorten it, set it smaller, or carry it somewhere with room.
 *
 * `before` is the paragraph as it was; `after` the page's paragraphs now. The
 * paragraph itself is the one reading `text`. A paragraph it already overlapped
 * before the edit is the page's own design, not something the edit did.
 */
export function collisions<P extends Paragraph>(before: Paragraph, text: string, after: readonly P[]): P[] {
  const edited = after.find((block) => block.text === text);
  if (!edited) return [];
  return after.filter(
    (block) => block !== edited && overlapping(edited.bounds, block.bounds) && !overlapping(before.bounds, block.bounds),
  );
}

/** A paragraph's first words, to name it in a sentence. */
export function named(block: Paragraph): string {
  const text = block.text.replace(/\s+/g, " ").trim();
  return `“${text.length > 32 ? `${text.slice(0, 30).trimEnd()}…` : text}”`;
}
