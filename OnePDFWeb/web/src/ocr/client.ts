/**
 * Text recognition, as the app calls it, running in its own worker.
 */

import type { TitanPdfOcrPageResult } from "../engine/generated/api";
import type { WorkerCrashedError } from "../workers/errors";
import { WorkerClient } from "../workers/rpc";
import type { OcrPageRequest, OcrProgress, OcrReady, OcrSetup } from "./protocol";

export interface TextRecognizer {
  /** Load the networks `setup` names; call again to switch. */
  prepare(setup: OcrSetup, onProgress?: (progress: OcrProgress) => void): Promise<OcrReady>;
  /** Every recognition network the site serves, with the scripts each reads. */
  available(manifestUrl: string): Promise<OcrReady["recognizers"]>;
  /**
   * Read one page. The page's pixels move to the worker: `request.rgba` is
   * empty afterwards.
   */
  recognizePage(request: OcrPageRequest, onProgress?: (progress: OcrProgress) => void): Promise<TitanPdfOcrPageResult>;
  release(): Promise<void>;
  onCrash(listener: (error: WorkerCrashedError) => void): () => void;
  terminate(): void;
}

export function createTextRecognizer(): TextRecognizer {
  const client = new WorkerClient(
    () => new Worker(new URL("./worker.ts", import.meta.url), { type: "module", name: "OnePDF text recognition" }),
    "Text recognition",
  );
  const progress = (listener?: (progress: OcrProgress) => void) =>
    listener ? (value: unknown) => listener(value as OcrProgress) : undefined;
  return {
    prepare: (setup, onProgress) =>
      client.call("prepare", [setup], { onProgress: progress(onProgress) }) as Promise<OcrReady>,
    available: (manifestUrl) => client.call("available", [manifestUrl]) as Promise<OcrReady["recognizers"]>,
    recognizePage: (request, onProgress) =>
      client.call("recognizePage", [request], {
        transfer: [request.rgba.buffer],
        onProgress: progress(onProgress),
      }) as Promise<TitanPdfOcrPageResult>,
    release: () => client.call("release", []) as Promise<void>,
    onCrash: (listener) => client.onCrash(listener),
    terminate: () => client.terminate(),
  };
}
