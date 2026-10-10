/**
 * The recognition worker's work. PP-OCR's networks run in ONNX Runtime Web,
 * and everything around them runs in the OCR WebAssembly module.
 *
 * Two workers run this, one per build of ONNX Runtime (`worker-cpu.ts`,
 * `worker-gpu.ts`). Each loads the runtime's own glue file by its URL rather
 * than having it bundled in: the runtime starts its threads as workers of
 * that file, and a thread that started this one instead never answered the
 * runtime, which then waited for it for ever. That was every device with
 * four cores or more (two threads or more) from 2 October 2026 to the fix.
 */

import type * as Ort from "onnxruntime-web";

import type { TitanPdfOcrPageResult } from "../engine/generated/api";
import initOcr, { OcrPage, Recognizer } from "../wasm/ocr/ocr.js";
import { serve } from "../workers/rpc";
import { chooseRecognizers, scriptsOf } from "./languages";
import {
  download,
  loadDictionary,
  loadManifest,
  loadModelBytes,
  type DetectionModel,
  type ModelDescription,
  type ModelManifest,
  type RecognitionModel,
} from "./models";
import type { OcrBackend, OcrPageRequest, OcrProgress, OcrReady, OcrSetup } from "./protocol";

/** A build of ONNX Runtime, and where its files are served. */
export interface Runtime {
  ort: typeof Ort;
  backend: OcrBackend;
  /** The runtime's Emscripten glue: its threads are started from this file. */
  glueUrl: string;
  wasmUrl: string;
  /** The WebAssembly's size, decoded: counted into the loading progress. */
  wasmBytes: number;
  /** Why this build cannot run here, if it cannot; checked before anything is downloaded. */
  unavailable?: () => Promise<string | null>;
}

interface Network {
  session: Ort.InferenceSession;
  input: string;
  output: string;
}

interface Loaded {
  /** The setup it was loaded for, so asking again for the same is free. */
  key: string;
  ready: OcrReady;
  /** `settings` is the model's own, bounded by `OcrSetup.detectionMaxSide`. */
  detection: { model: DetectionModel; settings: DetectionModel["detection"]; network: Network };
  recognizers: Array<{ model: RecognitionModel; network: Network; recognizer: Recognizer }>;
  rereadBelow: number;
  engineLabel: string;
}

function find<K extends ModelDescription["kind"]>(
  models: ModelDescription[],
  id: string,
  kind: K,
): Extract<ModelDescription, { kind: K }> {
  const model = models.find((candidate) => candidate.id === id);
  if (!model) throw new Error(`${id} is not among the recognition models this site serves`);
  if (model.kind !== kind) throw new Error(`${id} is a ${model.kind} model, not a ${kind} model`);
  return model as Extract<ModelDescription, { kind: K }>;
}

/** Every recognition network the manifest lists, with the scripts it reads. */
async function scriptsOfModels(manifest: ModelManifest, base: URL): Promise<OcrReady["recognizers"]> {
  const out: OcrReady["recognizers"] = [];
  for (const model of manifest.models) {
    if (model.kind !== "recognition") continue;
    const recognizer = new Recognizer(model.id, await loadDictionary(model, base), undefined);
    try {
      out.push({ id: model.id, scripts: recognizer.scripts() as Record<string, number> });
    } finally {
      recognizer.free();
    }
  }
  return out;
}

/** Lines scoring below `below`, and lines not read at all. */
function weakLines(scores: Float32Array, below: number): Uint32Array {
  const lines: number[] = [];
  scores.forEach((score, line) => {
    if (!(score >= below)) lines.push(line);
  });
  return Uint32Array.from(lines);
}

interface Batch {
  data: Float32Array;
  width: number;
  height: number;
  lines: Array<{ line: number; scaledWidth: number }>;
}

/** Answer the recognition calls in this worker, running the networks on `runtime`. */
export function startRecognitionWorker(runtime: Runtime): void {
  const { ort } = runtime;
  // The runtime's warnings (which operations it placed on the CPU, say) are
  // notes for its developers; errors still reach the console.
  ort.env.logLevel = "error";
  const ocrReady = initOcr();
  let loaded: Loaded | null = null;
  // Set up once per worker: the runtime reads its settings on its first session.
  let runtimeSet = false;

  async function open(bytes: Uint8Array, id: string): Promise<Network> {
    try {
      const session = await ort.InferenceSession.create(bytes, {
        executionProviders: [runtime.backend],
        graphOptimizationLevel: "all",
        // Errors only (see `ort.env.logLevel`); sessions log on their own.
        logSeverityLevel: 3,
      });
      const [input] = session.inputNames;
      const [output] = session.outputNames;
      if (!input || !output) throw new Error("the network has no input or no output");
      return { session, input, output };
    } catch (error) {
      throw new Error(`cannot run ${id} on the ${runtime.backend === "webgpu" ? "GPU" : "CPU"}: ${error instanceof Error ? error.message : String(error)}`);
    }
  }

  async function release(): Promise<void> {
    if (!loaded) return;
    const current = loaded;
    loaded = null;
    await current.detection.network.session.release();
    for (const entry of current.recognizers) {
      await entry.network.session.release();
      entry.recognizer.free();
    }
  }

  async function prepare(setup: OcrSetup, progress: (value: OcrProgress) => void): Promise<OcrReady> {
    const why = await runtime.unavailable?.();
    if (why) throw new Error(why);
    await ocrReady;
    const { manifest, base } = await loadManifest(setup.manifestUrl);
    const detectionModel = find(manifest.models, setup.detection ?? manifest.defaults.detection, "detection");
    const recognizerIds = setup.recognizers?.length
      ? setup.recognizers
      : chooseRecognizers(await scriptsOfModels(manifest, base), manifest.defaults.recognition, scriptsOf(setup.languages ?? []));
    const recognitionModels = recognizerIds.map((id) => find(manifest.models, id, "recognition"));
    const key = JSON.stringify([
      detectionModel.sha256,
      ...recognitionModels.map((model) => model.sha256),
      setup.rereadBelow ?? 1,
      setup.detectionMaxSide ?? null,
    ]);
    if (loaded?.key === key) return loaded.ready;
    await release();

    // Everything that has to arrive before recognition can start, counted as
    // one: the runtime the first time, and every network.
    const total =
      (runtimeSet ? 0 : runtime.wasmBytes) + detectionModel.bytes + recognitionModels.reduce((sum, model) => sum + model.bytes, 0);
    let arrived = 0;
    let shown = -1;
    const count = (bytes: number) => {
      arrived += bytes;
      // A message a percent, not one a chunk: a 30 MB download is thousands of chunks.
      const percent = Math.floor((100 * arrived) / total);
      if (percent === shown) return;
      shown = percent;
      progress({ stage: "loading", loaded: arrived, total });
    };
    count(0);
    const [wasmBinary, detectionBytes, recognition] = await Promise.all([
      runtimeSet ? null : download(runtime.wasmUrl, "the text recognition runtime", count, runtime.wasmBytes),
      loadModelBytes(detectionModel, base, count),
      Promise.all(recognitionModels.map((model) => Promise.all([loadModelBytes(model, base, count), loadDictionary(model, base)]))),
    ]);

    progress({ stage: "starting" });
    if (!runtimeSet) {
      // The glue by its URL, so the runtime's threads start from it (see the
      // top of this file); the WebAssembly as the bytes counted above.
      ort.env.wasm.wasmPaths = { mjs: runtime.glueUrl };
      if (wasmBinary) ort.env.wasm.wasmBinary = wasmBinary;
      if (setup.threads) ort.env.wasm.numThreads = setup.threads;
      runtimeSet = true;
    }
    const detection = await open(detectionBytes, detectionModel.id);
    const recognizers = [];
    for (const [index, model] of recognitionModels.entries()) {
      const [bytes, dictionary] = recognition[index]!;
      const network = await open(bytes, model.id);
      recognizers.push({ model, network, recognizer: new Recognizer(model.id, dictionary, undefined) });
    }

    const ready: OcrReady = {
      backend: runtime.backend,
      detection: detectionModel.id,
      recognizers: recognizers.map(({ model, recognizer }) => ({
        id: model.id,
        scripts: recognizer.scripts() as Record<string, number>,
      })),
    };
    loaded = {
      key,
      ready,
      detection: {
        model: detectionModel,
        settings: {
          ...detectionModel.detection,
          maxSideLimit: Math.min(detectionModel.detection.maxSideLimit, setup.detectionMaxSide ?? Number.POSITIVE_INFINITY),
        },
        network: detection,
      },
      recognizers,
      rereadBelow: setup.rereadBelow ?? 1,
      engineLabel: `paddleocr/${[detectionModel.id, ...recognitionModels.map((model) => model.id)].join("+")}`,
    };
    return ready;
  }

  async function run(network: Network, data: Float32Array, dims: number[]): Promise<{ data: Float32Array; dims: readonly number[] }> {
    const feeds = { [network.input]: new ort.Tensor("float32", data, dims) };
    const results = await network.session.run(feeds);
    const output = results[network.output];
    if (!output) throw new Error("the network returned nothing");
    const values = await output.getData();
    const dimsOut = output.dims;
    output.dispose();
    if (!(values instanceof Float32Array)) throw new Error(`the network returned ${output.type}, not float32`);
    return { data: values, dims: dimsOut };
  }

  async function recognizePage(request: OcrPageRequest, progress: (value: OcrProgress) => void): Promise<TitanPdfOcrPageResult> {
    if (!loaded) throw new Error("recognition is not set up; call prepare first");
    const { detection, recognizers, rereadBelow, engineLabel } = loaded;
    const page = new OcrPage(request.pageIndex, request.rgba, request.width, request.height);
    try {
      progress({ stage: "detecting" });
      const input = page.detectionInput(detection.settings) as { data: Float32Array; width: number; height: number };
      const map = await run(detection.network, input.data, [1, 3, input.height, input.width]);
      const [, , mapHeight, mapWidth] = map.dims;
      if (mapHeight === undefined || mapWidth === undefined) throw new Error(`unexpected detection output shape [${map.dims.join(", ")}]`);
      page.readDetection(map.data, mapWidth, mapHeight, detection.settings);

      // The first recognizer reads every line; each later one rereads the lines
      // still weaker than asked for, so the number of runs is known one
      // recognizer at a time.
      let done = 0;
      let planned = 0;
      for (const [index, entry] of recognizers.entries()) {
        const lines = index === 0 ? undefined : weakLines(page.lineScores(), rereadBelow);
        if (lines?.length === 0) break;
        const settings = entry.model.recognition;
        // A batch is bounded by its line count; the value cap is what that many
        // of the widest lines take, so it adds no bound of its own.
        const batches = page.recognitionBatches(
          lines,
          settings,
          settings.batchSize,
          settings.batchSize * 3 * settings.imageHeight * settings.maxWidth,
        ) as Batch[];
        planned += batches.length;
        progress({ stage: "reading", done, total: planned });
        for (const batch of batches) {
          const output = await run(entry.network, batch.data, [batch.lines.length, 3, batch.height, batch.width]);
          const [count, steps, classes] = output.dims;
          if (count !== batch.lines.length || steps === undefined || classes === undefined) {
            throw new Error(`unexpected recognition output shape [${output.dims.join(", ")}]`);
          }
          page.readRecognition(entry.recognizer, output.data, steps, classes, batch.width, batch.lines);
          done += 1;
          progress({ stage: "reading", done, total: planned });
        }
      }
      return page.result(engineLabel) as TitanPdfOcrPageResult;
    } finally {
      page.free();
    }
  }

  serve(
    {
      prepare: ([setup], progress) => prepare(setup as OcrSetup, progress as (value: OcrProgress) => void),
      recognizePage: ([request], progress) =>
        recognizePage(request as OcrPageRequest, progress as (value: OcrProgress) => void),
      release: () => release(),
    },
    (error) => error instanceof WebAssembly.RuntimeError || error instanceof WebAssembly.CompileError,
  );
}
