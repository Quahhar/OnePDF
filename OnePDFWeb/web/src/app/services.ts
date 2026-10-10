/**
 * The app's long-lived workers, created on first use and shared by every
 * component: React may mount a component twice, and a second engine would be
 * a second copy of every open document.
 */

import { createEngine, type Engine } from "../engine/client";
import { createTextRecognizer, type RecognizerKind, type TextRecognizer } from "../ocr/client";

let engine: Engine | undefined;
const recognizers = new Map<RecognizerKind, TextRecognizer>();

export function getEngine(): Engine {
  engine ??= createEngine();
  return engine;
}

export function getRecognizer(kind: RecognizerKind): TextRecognizer {
  let recognizer = recognizers.get(kind);
  if (!recognizer) {
    recognizer = createTextRecognizer(kind);
    recognizers.set(kind, recognizer);
  }
  return recognizer;
}

/** Where `npm run models` put the recognition models, as an absolute URL for the worker. */
export const modelsManifestUrl = (): string =>
  new URL(`${import.meta.env.BASE_URL}models/manifest.json`, window.location.href).href;

/**
 * Where recognition runs: `auto` (ocr/run.ts says where), or forced with
 * `?ocr-backend=webgpu` or `?ocr-backend=wasm` in the address, for checking
 * one against the other.
 */
export function ocrBackend(): "auto" | "webgpu" | "wasm" {
  const asked = new URLSearchParams(window.location.search).get("ocr-backend");
  return asked === "webgpu" || asked === "wasm" ? asked : "auto";
}

/**
 * ONNX Runtime's threads when the address sets them (`?ocr-threads=4`), else
 * its own choice. For tests: a two-core machine is given one thread, and
 * every phone and computer people use is given more.
 */
export function ocrThreads(): number | undefined {
  const asked = Number(new URLSearchParams(window.location.search).get("ocr-threads"));
  return Number.isInteger(asked) && asked > 0 && asked <= 16 ? asked : undefined;
}

/** A phone or tablet, where memory is short and the browser closes a tab that takes too much. */
export function isPhone(): boolean {
  const hints = (navigator as Navigator & { userAgentData?: { mobile?: boolean } }).userAgentData;
  if (hints?.mobile) return true;
  // iPadOS asks for the desktop site, and says Macintosh; it has a touch screen.
  return /Android|iPhone|iPad|iPod|Mobile/i.test(navigator.userAgent) || (/Macintosh/.test(navigator.userAgent) && navigator.maxTouchPoints > 1);
}

/**
 * How finely a page is drawn for text recognition, in dots per inch: the
 * phone app's default, so both read pages the same way.
 */
export const RECOGNITION_DPI = 216;
