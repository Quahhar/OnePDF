import type { TitanRenderedPage } from "./generated/api";

/**
 * Calls the engine worker answers besides the engine's own API: work that
 * would otherwise carry a whole document across threads.
 */
export interface WorkerCalls {
  /**
   * Draw a page of an open document as it stands now, to pixels (8-bit RGBA,
   * rows from the top). `scale` is pixels per point.
   */
  drawPage(id: number, pageIndex: number, scale: number): TitanRenderedPage;
  /** The same, ready to paint. */
  renderPage(id: number, pageIndex: number, scale: number): ImageBitmap;
}

export const workerCallNames = ["drawPage", "renderPage"] as const satisfies readonly (keyof WorkerCalls)[];
