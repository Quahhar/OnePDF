/**
 * The engine's worker: loads the WebAssembly engine and answers calls to any
 * function in `generated/api.ts` by name, plus the few calls that only make
 * sense on this side of the thread boundary (see {@link WorkerCalls}).
 */

import init, * as wasm from "../wasm/engine/engine.js";
import { serve } from "../workers/rpc";
import {
  engineFunctions,
  type EngineFunction,
  type TitanDocumentStats,
  type TitanEncodedDocument,
  type TitanRenderedPage,
} from "./generated/api";
import type { WorkerCalls } from "./worker-calls";

// Checked when this compiles: the module exports every function the API
// declares.
const exports: { readonly [K in EngineFunction]: (...args: never[]) => unknown } = wasm;

/**
 * Fetch a file while the engine waits for it, which a worker, unlike a page:
 * may do. The engine asks for a fallback face only the first time a
 * character needs one, from inside a call, and cannot await; the phone reads
 * the same faces from its disk at the same moment.
 */
function fetchFontSync(url: string): Uint8Array | undefined {
  const request = new XMLHttpRequest();
  request.open("GET", url, false);
  request.responseType = "arraybuffer";
  try {
    request.send();
  } catch {
    return undefined;
  }
  return request.status === 200 ? new Uint8Array(request.response as ArrayBuffer) : undefined;
}
(globalThis as typeof globalThis & { onepdfFetchFontSync?: typeof fetchFontSync }).onepdfFetchFontSync = fetchFontSync;

/**
 * Hand the engine the fonts this site serves for text a document's own fonts
 * cannot draw (`npm run fonts`). Before any call is answered: the engine
 * settles its fallback fonts the first time it looks for one. A site serving
 * none leaves the engine with the document's fonts and the standard ones.
 */
async function installFallbackFonts(): Promise<void> {
  const manifestUrl = new URL(`${import.meta.env.BASE_URL}fonts/manifest.json`, self.location.href);
  try {
    const response = await fetch(manifestUrl);
    if (!response.ok) return;
    const manifest = (await response.json()) as { faces: { file: string; languages: string[] }[] };
    wasm.installFallbackFonts(
      manifest.faces.map((face) => ({ url: new URL(face.file, manifestUrl).href, languages: face.languages })),
    );
  } catch (error) {
    console.warn("OnePDF: no fallback fonts:", error);
  }
}

const ready = init().then(installFallbackFonts);

/**
 * Each open document's bytes as last encoded, by revision. Drawing a page
 * needs the document as bytes; keeping them here means an edit is encoded
 * once, and the file never crosses threads just to be drawn.
 */
const encoded = new Map<number, { revision: number; bytes: Uint8Array }>();

/**
 * The password each open document was opened with. Its bytes stay encrypted
 * as saved, so drawing a page of a protected file needs the password too, and
 * nothing that asks for a page to be drawn should have to carry it.
 */
const passwords = new Map<number, string | null>();

function documentBytes(id: number): Uint8Array {
  const { revision } = wasm.documentStats(id) as TitanDocumentStats;
  const cached = encoded.get(id);
  if (cached?.revision === revision) return cached.bytes;
  const fresh = wasm.encodeDocument(id) as TitanEncodedDocument;
  encoded.set(id, { revision: fresh.revision, bytes: fresh.bytes });
  return fresh.bytes;
}

async function drawPage(id: number, pageIndex: number, scale: number): Promise<TitanRenderedPage> {
  const bytes = documentBytes(id);
  return (await wasm.renderPdfPageWithPassword(bytes, passwords.get(id) ?? null, pageIndex, scale)) as TitanRenderedPage;
}

const workerCalls: { [K in keyof WorkerCalls]: (...args: Parameters<WorkerCalls[K]>) => Promise<Awaited<ReturnType<WorkerCalls[K]>>> } = {
  drawPage,
  async renderPage(id, pageIndex, scale) {
    const page = await drawPage(id, pageIndex, scale);
    // The engine's buffers are ordinary, never shared, memory.
    const buffer = page.pixels.buffer as ArrayBuffer;
    const pixels = new Uint8ClampedArray(buffer, page.pixels.byteOffset, page.pixels.byteLength);
    return createImageBitmap(new ImageData(pixels, page.width, page.height));
  },
};

const handlers: Record<string, (args: unknown[]) => Promise<unknown>> = {};
for (const name of engineFunctions) {
  handlers[name] = async (args) => {
    await ready;
    const call = exports[name] as (...args: unknown[]) => unknown;
    const result = await call(...args);
    if (name === "openDocument") passwords.set(result as number, (args[2] as string | null | undefined) ?? null);
    if (name === "closeDocument") {
      encoded.delete(args[0] as number);
      passwords.delete(args[0] as number);
    }
    return result;
  };
}
for (const [name, call] of Object.entries(workerCalls)) {
  handlers[name] = async (args) => {
    await ready;
    return (call as (...args: unknown[]) => Promise<unknown>)(...args);
  };
}

// A trap leaves the instance unusable, a panic aborts, and so does a
// module that never loaded.
serve(handlers, (error) => error instanceof WebAssembly.RuntimeError || error instanceof WebAssembly.CompileError);
