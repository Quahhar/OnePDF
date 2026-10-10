/**
 * Text recognition, as the app calls it, running in a worker of its own: one
 * worker per build of ONNX Runtime, the CPU's or the GPU's (`pipeline.ts`).
 */

import type { TitanPdfOcrPageResult } from "../engine/generated/api";
import type { Reviver, WorkerCrashedError } from "../workers/errors";
import { WorkerClient } from "../workers/rpc";
import type { OcrPageRequest, OcrProgress, OcrReady, OcrSetup } from "./protocol";

export type RecognizerKind = "cpu" | "gpu";

/** The worker's own words, which are written for the person, without the call's name before them. */
const revive: Reviver = (error) => {
  const revived = new Error(error.message);
  revived.name = error.name;
  return revived;
};

export interface TextRecognizer {
  readonly kind: RecognizerKind;
  /** Load the networks `setup` names, or the ones its languages need; asking again for the same is free. */
  prepare(setup: OcrSetup, onProgress?: (progress: OcrProgress) => void): Promise<OcrReady>;
  /**
   * Read one page. The page's pixels move to the worker: `request.rgba` is
   * empty afterwards.
   */
  recognizePage(request: OcrPageRequest, onProgress?: (progress: OcrProgress) => void): Promise<TitanPdfOcrPageResult>;
  release(): Promise<void>;
  onCrash(listener: (error: WorkerCrashedError) => void): () => void;
  /** Stop the worker at once, whatever it is doing; the next call starts a fresh one. */
  terminate(): void;
}

export function createTextRecognizer(kind: RecognizerKind): TextRecognizer {
  const client = new WorkerClient(
    kind === "gpu"
      ? () => new Worker(new URL("./worker-gpu.ts", import.meta.url), { type: "module", name: "OnePDF text recognition (GPU)" })
      : () => new Worker(new URL("./worker-cpu.ts", import.meta.url), { type: "module", name: "OnePDF text recognition" }),
    "Text recognition",
    revive,
  );
  const progress = (listener?: (progress: OcrProgress) => void) =>
    listener ? (value: unknown) => listener(value as OcrProgress) : undefined;
  return {
    kind,
    prepare: (setup, onProgress) =>
      client.call("prepare", [setup], { onProgress: progress(onProgress) }) as Promise<OcrReady>,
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
