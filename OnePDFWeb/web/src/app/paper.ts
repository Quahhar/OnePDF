/**
 * The paper a paragraph is printed on, read off the page as drawn, so the
 * editor laid over it covers the old words with the page's own colour, not
 * the browser's white or a dark theme's grey.
 */

export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * The commonest colour on a ring of pixels just outside `rect` (in canvas
 * pixels). Colours are grouped to 4 bits a channel so scan noise does not
 * split one paper colour into many; the answer is the mean of the winning
 * group's members.
 */
export function paperColor(context: CanvasRenderingContext2D, rect: Rect, ring = 3): string | null {
  const { width, height } = context.canvas;
  const left = Math.max(0, Math.floor(rect.left - ring));
  const top = Math.max(0, Math.floor(rect.top - ring));
  const right = Math.min(width, Math.ceil(rect.left + rect.width + ring));
  const bottom = Math.min(height, Math.ceil(rect.top + rect.height + ring));
  if (right <= left || bottom <= top) return null;
  const pixels = context.getImageData(left, top, right - left, bottom - top).data;
  const rowWidth = right - left;
  const groups = new Map<number, { count: number; r: number; g: number; b: number }>();
  const innerLeft = rect.left - left;
  const innerTop = rect.top - top;
  const innerRight = innerLeft + rect.width;
  const innerBottom = innerTop + rect.height;
  for (let y = 0; y < bottom - top; y++) {
    for (let x = 0; x < rowWidth; x++) {
      if (x >= innerLeft && x < innerRight && y >= innerTop && y < innerBottom) continue;
      const at = (y * rowWidth + x) * 4;
      const r = pixels[at]!;
      const g = pixels[at + 1]!;
      const b = pixels[at + 2]!;
      const key = ((r >> 4) << 8) | ((g >> 4) << 4) | (b >> 4);
      const group = groups.get(key) ?? { count: 0, r: 0, g: 0, b: 0 };
      group.count += 1;
      group.r += r;
      group.g += g;
      group.b += b;
      groups.set(key, group);
    }
  }
  let best: { count: number; r: number; g: number; b: number } | undefined;
  for (const group of groups.values()) if (!best || group.count > best.count) best = group;
  if (!best) return null;
  const mean = (sum: number) => Math.round(sum / best.count);
  return `rgb(${mean(best.r)}, ${mean(best.g)}, ${mean(best.b)})`;
}
