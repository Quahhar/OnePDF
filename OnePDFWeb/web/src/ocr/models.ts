/**
 * The recognition models this deployment serves, as `npm run models`
 * described them in `models/manifest.json`, and how their bytes are fetched:
 * once, checked against their SHA-256, then from the browser's cache.
 */

export interface DetectionSettings {
  limitSideLen: number;
  limitType: "min" | "max";
  maxSideLimit: number;
  thresh: number;
  boxThresh: number;
  unclipRatio: number;
  maxCandidates: number;
  mean: [number, number, number];
  std: [number, number, number];
  scale: number;
}

export interface RecognitionSettings {
  imageHeight: number;
  baseWidth: number;
  maxWidth: number;
  /** Lines a network run takes at most. */
  batchSize: number;
}

interface ModelBase {
  id: string;
  repo: string;
  /** Relative to the manifest. */
  file: string;
  bytes: number;
  sha256: string;
}

export interface DetectionModel extends ModelBase {
  kind: "detection";
  detection: DetectionSettings;
}

export interface RecognitionModel extends ModelBase {
  kind: "recognition";
  recognition: RecognitionSettings;
  /** Relative to the manifest: a JSON array, class `k + 1` at index `k`. */
  dictionary: string;
  dictionarySize: number;
}

export type ModelDescription = DetectionModel | RecognitionModel;

export interface ModelManifest {
  defaults: { detection: string; recognition: string };
  models: ModelDescription[];
}

const CACHE = "onepdf-ocr-models";

export async function loadManifest(url: string): Promise<{ manifest: ModelManifest; base: URL }> {
  const base = new URL(url, self.location.href);
  const response = await fetch(base);
  if (!response.ok) throw new Error(`recognition models are not available (${response.status} from ${base.pathname})`);
  return { manifest: (await response.json()) as ModelManifest, base };
}

async function sha256(bytes: ArrayBuffer): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

async function openCache(): Promise<Cache | null> {
  try {
    return typeof caches === "undefined" ? null : await caches.open(CACHE);
  } catch {
    // Private windows and some embedded browsers have no cache storage.
    return null;
  }
}

/**
 * A model's bytes, verified. The cache is keyed by checksum, so a model that
 * changes is fetched again, and a damaged cached copy is dropped and fetched
 * again rather than handed to the runtime.
 */
export async function loadModelBytes(model: ModelBase, base: URL, onProgress?: (loaded: number) => void): Promise<Uint8Array> {
  const cache = await openCache();
  const key = new URL(`${model.file}?sha256=${model.sha256}`, base).href;
  const cached = await cache?.match(key);
  if (cached) {
    const bytes = await cached.arrayBuffer();
    if ((await sha256(bytes)) === model.sha256) return new Uint8Array(bytes);
    await cache?.delete(key);
  }

  const response = await fetch(new URL(model.file, base));
  if (!response.ok || !response.body) throw new Error(`cannot download ${model.id} (${response.status})`);
  const reader = response.body.getReader();
  const bytes = new Uint8Array(model.bytes);
  let loaded = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    if (loaded + value.length > bytes.length) throw new Error(`${model.id} is larger than its manifest says`);
    bytes.set(value, loaded);
    loaded += value.length;
    onProgress?.(loaded);
  }
  if (loaded !== bytes.length) throw new Error(`${model.id} arrived incomplete (${loaded} of ${bytes.length} bytes)`);
  if ((await sha256(bytes.buffer)) !== model.sha256) throw new Error(`${model.id} does not match its checksum`);
  try {
    await cache?.put(key, new Response(bytes.slice()));
  } catch {
    // A full cache only costs a download next time.
  }
  return bytes;
}

export async function loadDictionary(model: RecognitionModel, base: URL): Promise<string[]> {
  const response = await fetch(new URL(model.dictionary, base));
  if (!response.ok) throw new Error(`cannot load the characters of ${model.id} (${response.status})`);
  const dictionary = (await response.json()) as string[];
  if (!Array.isArray(dictionary) || dictionary.length !== model.dictionarySize) {
    throw new Error(`the characters of ${model.id} do not match its manifest`);
  }
  return dictionary;
}
