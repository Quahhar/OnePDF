/** What the page and the recognition worker say to each other. */

export type OcrBackend = "webgpu" | "wasm";

export interface OcrSetup {
  /** Where `npm run models` put the manifest, relative to the page. */
  manifestUrl: string;
  /** The detection network; the manifest's default when absent. */
  detection?: string;
  /**
   * Recognition networks, in the order they read a line. When absent or
   * empty: the manifest's default, then, for each script `languages` are
   * written in that it lacks, the served network knowing most of that script.
   */
  recognizers?: string[];
  /** The reader's languages, as `navigator.languages` gives them. */
  languages?: readonly string[];
  /**
   * A line the first recognizer reads with a score below this is read again
   * by each of the others, and keeps the best reading. At 1: the default,
   * every line is read by every recognizer; lower trades accuracy for time.
   */
  rereadBelow?: number;
  /**
   * Threads ONNX Runtime may use: its own choice when absent (half the
   * cores, at most four, where the page is cross-origin isolated).
   */
  threads?: number;
  /**
   * The longest side text detection sees, when less than the network's own
   * limit: what a phone's memory allows. Recognition still reads the lines
   * off the page at full size.
   */
  detectionMaxSide?: number;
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

/**
 * `loading` counts the bytes of everything recognition needs before it can
 * start (the runtime and the networks) together; `starting` is the runtime
 * compiling and the networks being set up, which takes seconds with no bytes
 * to count.
 */
export type OcrProgress =
  | { stage: "loading"; loaded: number; total: number }
  | { stage: "starting" }
  | { stage: "detecting" }
  | { stage: "reading"; done: number; total: number };
