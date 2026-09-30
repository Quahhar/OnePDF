/** What the page and the recognition worker say to each other. */

export type OcrBackend = "webgpu" | "wasm";

export interface OcrSetup {
  /** Where `npm run models` put the manifest, relative to the page. */
  manifestUrl: string;
  /** The detection network; the manifest's default when absent. */
  detection?: string;
  /**
   * Recognition networks, in the order they read a line; the manifest's
   * default when absent or empty.
   */
  recognizers?: string[];
  /** `auto` runs on the GPU where the browser offers WebGPU and it works. */
  backend?: "auto" | OcrBackend;
  /**
   * A line the first recognizer reads with a score below this is read again
   * by each of the others, and keeps the best reading. At 1: the default,
   * every line is read by every recognizer; lower trades accuracy for time.
   */
  rereadBelow?: number;
}

export interface OcrReady {
  backend: OcrBackend;
  detection: string;
  recognizers: Array<{
    id: string;
    /** Characters it knows, by ISO 15924 script code. */
    scripts: Record<string, number>;
  }>;
}

export interface OcrPageRequest {
  pageIndex: number;
  /** The page drawn as recognition reads it, four bytes a pixel. */
  rgba: Uint8Array;
  width: number;
  height: number;
}

export type OcrProgress =
  | { stage: "loading"; model: string; loaded: number; total: number }
  | { stage: "detecting" }
  | { stage: "reading"; done: number; total: number };
