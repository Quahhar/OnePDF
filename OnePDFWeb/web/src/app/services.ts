/**
 * The app's long-lived workers, created on first use and shared by every
 * component: React may mount a component twice, and a second engine would be
 * a second copy of every open document.
 */

import { createEngine, type Engine } from "../engine/client";
import { createTextRecognizer, type TextRecognizer } from "../ocr/client";
import type { ModelManifest } from "../ocr/models";

let engine: Engine | undefined;
let recognizer: TextRecognizer | undefined;

export function getEngine(): Engine {
  engine ??= createEngine();
  return engine;
}

export function getRecognizer(): TextRecognizer {
  recognizer ??= createTextRecognizer();
  return recognizer;
}

/** Where `npm run models` put the recognition models, as an absolute URL for the worker. */
export const modelsManifestUrl = (): string =>
  new URL(`${import.meta.env.BASE_URL}models/manifest.json`, window.location.href).href;

export async function loadModelsManifest(): Promise<ModelManifest> {
  const response = await fetch(modelsManifestUrl());
  if (!response.ok) throw new Error(`text recognition is not available on this site (${response.status})`);
  return (await response.json()) as ModelManifest;
}

/**
 * Where recognition runs: `auto` (the GPU where WebGPU works), or forced with
 * `?ocr-backend=webgpu` or `?ocr-backend=wasm` in the address, for checking
 * one against the other.
 */
export function ocrBackend(): "auto" | "webgpu" | "wasm" {
  const asked = new URLSearchParams(window.location.search).get("ocr-backend");
  return asked === "webgpu" || asked === "wasm" ? asked : "auto";
}

/**
 * How finely a page is drawn for text recognition, in dots per inch: the
 * phone app's default, so both read pages the same way.
 */
export const RECOGNITION_DPI = 216;
