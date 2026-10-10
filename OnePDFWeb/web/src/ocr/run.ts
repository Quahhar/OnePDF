/**
 * Recognising an open document's scanned pages, the way the app runs it.
 *
 * The engine plans and draws the pages and takes the words; a recognizer reads
 * them (the flow the phone runs with ML Kit). Around that, three things the
 * person relies on:
 *
 * - **Where it runs.** In Chrome or Edge on a computer with WebGPU, the GPU
 *   first, and anything that goes wrong there is retried on the CPU, which
 *   every browser runs. Elsewhere the CPU: phones above all, where its build
 *   of the runtime is half the download and the memory, and the browser
 *   closes a tab that takes too much.
 * - **What it says.** "Loading OCR" with one percentage for everything
 *   downloaded, then what it is doing: starting, recognising, adding.
 * - **That it ends.** A step that stops moving for longer than it could take
 *   is given up and the worker stopped, and the person can cancel at any
 *   time. Either way the screen is free again rather than waiting for ever.
 */

import type { Engine } from "../engine/client";
import type { TitanPdfOcrApplyOutcome, TitanPdfOcrPageResult } from "../engine/generated/api";
import { msg, t } from "../i18n";
import type { RecognizerKind, TextRecognizer } from "./client";
import type { OcrBackend } from "./protocol";

export type RecognitionStep =
  | { stage: "loading"; percent: number }
  | { stage: "starting" }
  | { stage: "recognising"; percent: number; page: number; of: number }
  | { stage: "adding" };

/** The person cancelled: nothing to report as a failure. */
export class RecognitionCancelled extends Error {
  override readonly name = "RecognitionCancelled";
}

export interface RecognitionOptions {
  manifestUrl: string;
  /** `auto`: the GPU where it is tried (see above), else the CPU. */
  backend: "auto" | OcrBackend;
  /** ONNX Runtime's threads, when not its own choice. */
  threads: number | undefined;
  languages: readonly string[];
  /** How finely pages are drawn for reading, in dots per inch. */
  dpi: number;
  /** A phone: the CPU only, and the worker let go afterwards, with its memory. */
  phone: boolean;
  recognizer: (kind: RecognizerKind) => TextRecognizer;
  onStep: (step: RecognitionStep) => void;
}

export interface Recognition {
  /** The words added, or `null` when no page needed reading. */
  done: Promise<{ outcome: TitanPdfOcrApplyOutcome | null; backend: OcrBackend | null }>;
  /** Stop now. `done` rejects with {@link RecognitionCancelled}. */
  cancel(): void;
}

type Watch = "loading" | "starting" | "drawing" | "detecting" | "reading";

/**
 * How long each step may go without moving before it is given up, in
 * milliseconds. Generous on the CPU: finding the text on a page is one call
 * with nothing to report until it ends, and took 42 s on one thread of a
 * two-core server; a percent of the download is 450 KB. Shorter on the GPU,
 * where giving up only means carrying on on the CPU.
 */
const PATIENCE: Record<RecognizerKind, Record<Watch, number>> = {
  cpu: { loading: 90_000, starting: 120_000, drawing: 120_000, detecting: 300_000, reading: 180_000 },
  gpu: { loading: 90_000, starting: 60_000, drawing: 120_000, detecting: 90_000, reading: 60_000 },
};

const DOING: Record<Watch, string> = {
  loading: msg("Text recognition stopped responding while downloading."),
  starting: msg("Text recognition stopped responding while starting."),
  drawing: msg("Text recognition stopped responding while drawing the page."),
  detecting: msg("Text recognition stopped responding while finding the text."),
  reading: msg("Text recognition stopped responding while reading the text."),
};

const POINTS_PER_INCH = 72;

/**
 * The longest side text detection sees on a phone, in pixels. Detection's
 * memory grows with the page's area: a page at full size took the renderer
 * of a desktop browser to 780 MB, which a phone's browser may not allow a
 * tab; 2048 is about two thirds of the area, and still finds 8-point type.
 * The lines are read off the page at full size all the same.
 */
const PHONE_DETECTION_SIDE = 2048;

/** Once the GPU has failed here, this visit keeps to the CPU. */
let gpuFailed = false;

export function recognizeDocument(engine: Engine, documentId: number, options: RecognitionOptions): Recognition {
  let cancelled = false;
  let active: TextRecognizer | null = null;
  let cancelNow: (error: RecognitionCancelled) => void = () => {};
  const cancelling = new Promise<never>((_, reject) => (cancelNow = reject));
  cancelling.catch(() => {});

  // The GPU is tried only where it has been seen to work: Chrome and Edge on
  // a computer (`userAgentData` is theirs alone).
  const gpuWorth = !options.phone && !gpuFailed && "gpu" in navigator && "userAgentData" in navigator;
  const kinds: RecognizerKind[] =
    options.backend === "webgpu" ? ["gpu"] : options.backend === "wasm" || !gpuWorth ? ["cpu"] : ["gpu", "cpu"];

  async function attempt(
    recognizer: TextRecognizer,
    plan: Awaited<ReturnType<Engine["pdfOcrPlan"]>>,
    detectionLimit: number,
  ): Promise<{ results: TitanPdfOcrPageResult[]; backend: OcrBackend }> {
    let failStall: (error: Error) => void = () => {};
    const stalled = new Promise<never>((_, reject) => (failStall = reject));
    stalled.catch(() => {});
    let timer: ReturnType<typeof setTimeout> | undefined;
    const arm = (what: Watch) => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        // Before stopping the worker, whose calls then fail with words of their own.
        failStall(new Error(t(DOING[what])));
        recognizer.terminate();
      }, PATIENCE[recognizer.kind][what]);
    };
    const guard = <T>(work: Promise<T>): Promise<T> => Promise.race([work, stalled, cancelling]);
    const of = plan.pages.length;
    const at = (position: number, within: number) =>
      options.onStep({ stage: "recognising", percent: Math.floor((100 * (position + within)) / of), page: position + 1, of });
    try {
      arm("loading");
      const ready = await guard(
        recognizer.prepare(
          {
            manifestUrl: options.manifestUrl,
            languages: options.languages,
            ...(options.threads ? { threads: options.threads } : {}),
            ...(options.phone ? { detectionMaxSide: PHONE_DETECTION_SIDE } : {}),
          },
          (progress) => {
            if (progress.stage === "loading") {
              arm("loading");
              options.onStep({ stage: "loading", percent: Math.min(100, Math.floor((100 * progress.loaded) / Math.max(1, progress.total))) });
            } else if (progress.stage === "starting") {
              arm("starting");
              options.onStep({ stage: "starting" });
            }
          },
        ),
      );
      const results: TitanPdfOcrPageResult[] = [];
      for (const [position, page] of plan.pages.entries()) {
        arm("drawing");
        at(position, 0);
        const longest = Math.max(page.widthPoints, page.heightPoints);
        const scale = Math.min(options.dpi / POINTS_PER_INCH, detectionLimit / longest);
        const drawn = await guard(engine.drawPage(documentId, page.pageIndex, scale));
        arm("detecting");
        at(position, 0.05);
        results.push(
          await guard(
            recognizer.recognizePage(
              { pageIndex: page.pageIndex, rgba: drawn.pixels, width: drawn.width, height: drawn.height },
              (progress) => {
                if (progress.stage === "detecting") arm("detecting");
                else if (progress.stage === "reading") {
                  arm("reading");
                  at(position, 0.5 + (0.5 * progress.done) / Math.max(1, progress.total));
                }
              },
            ),
          ),
        );
      }
      return { results, backend: ready.backend };
    } finally {
      clearTimeout(timer);
    }
  }

  const done = (async () => {
    // The plan carries the document's revision and fingerprint: if either has
    // moved on by the time the words come back, the engine refuses them.
    const plan = await Promise.race([engine.pdfOcrPlan(documentId), cancelling]);
    if (plan.pages.length === 0) return { outcome: null, backend: null };
    const detectionLimit = await Promise.race([detectionSideLimit(options.manifestUrl), cancelling]);

    let read: { results: TitanPdfOcrPageResult[]; backend: OcrBackend } | null = null;
    let failure: unknown = null;
    for (const kind of kinds) {
      const recognizer = options.recognizer(kind);
      active = recognizer;
      try {
        read = await attempt(recognizer, plan, detectionLimit);
        break;
      } catch (error) {
        if (cancelled) throw new RecognitionCancelled("recognition was cancelled");
        failure = error;
        // A worker that failed may be holding anything; the next call starts a fresh one.
        recognizer.terminate();
        if (kind === "gpu") {
          gpuFailed = true;
          console.warn("OnePDF: recognition on the GPU failed, so it runs on the CPU:", error);
        }
      } finally {
        if (options.phone) recognizer.terminate();
      }
    }
    if (!read) throw failure;
    options.onStep({ stage: "adding" });
    const outcome = await Promise.race([
      engine.applyPdfOcr(documentId, plan.documentRevision, plan.sourceFingerprint, read.results),
      cancelling,
    ]);
    return { outcome, backend: read.backend };
  })();

  return {
    done,
    cancel: () => {
      if (cancelled) return;
      cancelled = true;
      active?.terminate();
      cancelNow(new RecognitionCancelled("recognition was cancelled"));
    },
  };
}

/** The detection network's own size limit, from the manifest: a page is drawn no larger. */
async function detectionSideLimit(manifestUrl: string): Promise<number> {
  const response = await fetch(manifestUrl);
  if (!response.ok) throw new Error(`text recognition is not available on this site (${response.status})`);
  const manifest = (await response.json()) as { defaults: { detection: string }; models: Array<{ id: string; detection?: { maxSideLimit: number } }> };
  const detection = manifest.models.find((model) => model.id === manifest.defaults.detection)?.detection;
  if (!detection) throw new Error("this site serves no text detection model");
  return detection.maxSideLimit;
}
