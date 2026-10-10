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

/**
 * How long a download may go without a byte arriving before it is given up.
 * A phone that loses its signal mid-download otherwise waits on a read that
 * never ends, and the screen sits on the last percentage for good.
 */
export const STALL_MS = 45_000;

/**
 * Fetch `url` and read its whole body, reporting each chunk. Fails, rather
 * than waiting for ever, when no byte arrives for {@link STALL_MS}.
 * `expected`, when known, is how many bytes the body holds once decoded.
 */
export async function download(
  url: URL | string,
  what: string,
  onChunk?: (bytes: number) => void,
  expected?: number,
): Promise<Uint8Array> {
  const abort = new AbortController();
  let timer = setTimeout(() => abort.abort(), STALL_MS);
  const pet = () => {
    clearTimeout(timer);
    timer = setTimeout(() => abort.abort(), STALL_MS);
  };
  try {
    const response = await fetch(url, { signal: abort.signal });
    if (!response.ok || !response.body) throw new Error(`cannot download ${what} (${response.status})`);
    const reader = response.body.getReader();
    const chunks: Uint8Array[] = [];
    let length = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      pet();
      chunks.push(value);
      length += value.length;
      if (expected !== undefined && length > expected) throw new Error(`${what} is larger than expected`);
      onChunk?.(value.length);
    }
    if (expected !== undefined && length !== expected) throw new Error(`${what} arrived incomplete (${length} of ${expected} bytes)`);
    const only = chunks.length === 1 ? chunks[0]! : null;
    if (only && only.byteOffset === 0 && only.byteLength === only.buffer.byteLength) return only;
    const bytes = new Uint8Array(length);
    let at = 0;
    for (const chunk of chunks) {
      bytes.set(chunk, at);
      at += chunk.length;
    }
    return bytes;
  } catch (error) {
    if (abort.signal.aborted) throw new Error(`the connection stalled while downloading ${what}; check it and try again`);
    throw error;
  } finally {
    clearTimeout(timer);
  }
}

export async function loadManifest(url: string): Promise<{ manifest: ModelManifest; base: URL }> {
  const base = new URL(url, self.location.href);
  const bytes = await download(base, "the list of recognition models");
  return { manifest: JSON.parse(new TextDecoder().decode(bytes)) as ModelManifest, base };
}

async function sha256(bytes: ArrayBuffer | Uint8Array<ArrayBuffer>): Promise<string> {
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
 * again rather than handed to the runtime. `onChunk` hears every byte that
 * counts towards `model.bytes`, from the cache or the network.
 */
export async function loadModelBytes(model: ModelBase, base: URL, onChunk?: (bytes: number) => void): Promise<Uint8Array> {
  const cache = await openCache();
  const key = new URL(`${model.file}?sha256=${model.sha256}`, base).href;
  const cached = await cache?.match(key).catch(() => undefined);
  if (cached) {
    const bytes = await cached.arrayBuffer().catch(() => null);
    if (bytes && (await sha256(bytes)) === model.sha256) {
      onChunk?.(bytes.byteLength);
      return new Uint8Array(bytes);
    }
    await cache?.delete(key).catch(() => false);
  }

  const bytes = await download(new URL(model.file, base), "the text recognition model", onChunk, model.bytes);
  if ((await sha256(bytes as Uint8Array<ArrayBuffer>)) !== model.sha256) throw new Error(`${model.id} does not match its checksum`);
  try {
    await cache?.put(key, new Response(bytes.slice()));
  } catch {
    // A full cache only costs a download next time.
  }
  return bytes;
}

export async function loadDictionary(model: RecognitionModel, base: URL): Promise<string[]> {
  const bytes = await download(new URL(model.dictionary, base), "the characters recognition reads");
  const dictionary = JSON.parse(new TextDecoder().decode(bytes)) as string[];
  if (!Array.isArray(dictionary) || dictionary.length !== model.dictionarySize) {
    throw new Error(`the characters of ${model.id} do not match its manifest`);
  }
  return dictionary;
}
