/**
 * Recognising a document's scanned pages: the engine plans and draws them,
 * the recognizer reads them, the engine takes the words: the same flow the
 * phone runs with ML Kit.
 */

import type { Engine } from "../engine/client";
import type { TitanPdfOcrApplyOutcome, TitanPdfOcrPageResult } from "../engine/generated/api";
import type { TextRecognizer } from "./client";
import type { OcrProgress } from "./protocol";

export interface ScanOptions {
  /**
   * How finely pages are drawn for reading, in dots per inch. The phone draws
   * at 216; a page is drawn smaller if it would otherwise be longer than
   * `longestSide` pixels.
   */
  dpi: number;
  /** The detection network's own size limit: it sees no more than this. */
  longestSide: number;
  onProgress?: (progress: ScanProgress) => void;
}

export type ScanProgress = { page: number; of: number; pageIndex: number } & ({ stage: "drawing" } | OcrProgress);

const POINTS_PER_INCH = 72;

/**
 * Recognise every page the engine says needs it, and apply the words.
 * Returns `null` when no page does.
 */
export async function recognizeScannedPages(
  engine: Engine,
  recognizer: TextRecognizer,
  documentId: number,
  options: ScanOptions,
): Promise<TitanPdfOcrApplyOutcome | null> {
  // The plan carries the document's revision and fingerprint: if either has
  // moved on by the time the words come back, the engine refuses them.
  const plan = await engine.pdfOcrPlan(documentId);
  if (plan.pages.length === 0) return null;

  const results: TitanPdfOcrPageResult[] = [];
  for (const [position, page] of plan.pages.entries()) {
    const where = { page: position + 1, of: plan.pages.length, pageIndex: page.pageIndex };
    options.onProgress?.({ ...where, stage: "drawing" });
    const longest = Math.max(page.widthPoints, page.heightPoints);
    const scale = Math.min(options.dpi / POINTS_PER_INCH, options.longestSide / longest);
    const drawn = await engine.drawPage(documentId, page.pageIndex, scale);
    results.push(
      await recognizer.recognizePage(
        { pageIndex: page.pageIndex, rgba: drawn.pixels, width: drawn.width, height: drawn.height },
        (progress) => options.onProgress?.({ ...where, ...progress }),
      ),
    );
  }
  return engine.applyPdfOcr(documentId, plan.documentRevision, plan.sourceFingerprint, results);
}
