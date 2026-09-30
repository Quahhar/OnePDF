/**
 * The recognition worker. PP-OCR's networks run in ONNX Runtime Web: on the
 * GPU through WebGPU where it works, otherwise on the CPU in WebAssembly,
 * and everything around them runs in the OCR WebAssembly module.
 */

import * as ort from "onnxruntime-web/webgpu";

import type { TitanPdfOcrPageResult } from "../engine/generated/api";
import initOcr, { OcrPage, Recognizer } from "../wasm/ocr/ocr.js";
import { serve } from "../workers/rpc";
import {
  loadDictionary,
  loadManifest,
  loadModelBytes,
  type DetectionModel,
  type ModelDescription,
  type RecognitionModel,
} from "./models";
import type { OcrBackend, OcrPageRequest, OcrProgress, OcrReady, OcrSetup } from "./protocol";

interface Network {
  session: ort.InferenceSession;
  input: string;
  output: string;
}

interface Loaded {
  backend: OcrBackend;
  detection: { model: DetectionModel; network: Network };
  recognizers: Array<{ model: RecognitionModel; network: Network; recognizer: Recognizer }>;
  rereadBelow: number;
  engineLabel: string;
}

let loaded: Loaded | null = null;
const ocrReady = initOcr();

// The runtime's warnings (which operations it placed on the CPU, say) are
// notes for its developers; errors still reach the console.
ort.env.logLevel = "error";

async function webgpuWorks(): Promise<boolean> {
  const gpu = (navigator as Navigator & { gpu?: { requestAdapter(): Promise<unknown> } }).gpu;
  if (!gpu) return false;
  try {
    return (await gpu.requestAdapter()) !== null;
  } catch {
    return false;
  }
}

async function open(bytes: Uint8Array, backends: OcrBackend[], id: string): Promise<{ network: Network; backend: OcrBackend }> {
  const failures: string[] = [];
  for (const backend of backends) {
    try {
      const session = await ort.InferenceSession.create(bytes, {
        executionProviders: [backend],
        graphOptimizationLevel: "all",
        // Errors only (see `ort.env.logLevel`); sessions log on their own.
        logSeverityLevel: 3,
      });
      const [input] = session.inputNames;
      const [output] = session.outputNames;
      if (!input || !output) throw new Error("the network has no input or no output");
      return { network: { session, input, output }, backend };
    } catch (error) {
      failures.push(`${backend}: ${error instanceof Error ? error.message : String(error)}`);
    }
  }
  throw new Error(`cannot run ${id} (${failures.join("; ")})`);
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

async function prepare(setup: OcrSetup, progress: (value: OcrProgress) => void): Promise<OcrReady> {
  await ocrReady;
  await release();
  const { manifest, base } = await loadManifest(setup.manifestUrl);
  const detectionModel = find(manifest.models, setup.detection ?? manifest.defaults.detection, "detection");
  const recognizerIds = setup.recognizers?.length ? setup.recognizers : [manifest.defaults.recognition];
  const recognitionModels = recognizerIds.map((id) => find(manifest.models, id, "recognition"));

  const wanted = setup.backend ?? "auto";
  let backends: OcrBackend[] =
    wanted === "auto" ? ((await webgpuWorks()) ? ["webgpu", "wasm"] : ["wasm"]) : [wanted];

  const bytesOf = (model: ModelDescription) =>
    loadModelBytes(model, base, (done) => progress({ stage: "loading", model: model.id, loaded: done, total: model.bytes }));

  const detection = await open(await bytesOf(detectionModel), backends, detectionModel.id);
  // Every network runs where the first one could.
  backends = [detection.backend];
  const recognizers = [];
  for (const model of recognitionModels) {
    const [bytes, dictionary] = await Promise.all([bytesOf(model), loadDictionary(model, base)]);
    const { network } = await open(bytes, backends, model.id);
    recognizers.push({ model, network, recognizer: new Recognizer(model.id, dictionary, undefined) });
  }

  loaded = {
    backend: detection.backend,
    detection: { model: detectionModel, network: detection.network },
    recognizers,
    rereadBelow: setup.rereadBelow ?? 1,
    engineLabel: `paddleocr/${[detectionModel.id, ...recognitionModels.map((model) => model.id)].join("+")}`,
  };
  return {
    backend: loaded.backend,
    detection: detectionModel.id,
    recognizers: recognizers.map(({ model, recognizer }) => ({
      id: model.id,
      scripts: recognizer.scripts() as Record<string, number>,
    })),
  };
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

interface Batch {
  data: Float32Array;
  width: number;
  height: number;
  lines: Array<{ line: number; scaledWidth: number }>;
}

async function recognizePage(request: OcrPageRequest, progress: (value: OcrProgress) => void): Promise<TitanPdfOcrPageResult> {
  if (!loaded) throw new Error("recognition is not set up; call prepare first");
  const { detection, recognizers, rereadBelow, engineLabel } = loaded;
  const page = new OcrPage(request.pageIndex, request.rgba, request.width, request.height);
  try {
    progress({ stage: "detecting" });
    const input = page.detectionInput(detection.model.detection) as { data: Float32Array; width: number; height: number };
    const map = await run(detection.network, input.data, [1, 3, input.height, input.width]);
    const [, , mapHeight, mapWidth] = map.dims;
    if (mapHeight === undefined || mapWidth === undefined) throw new Error(`unexpected detection output shape [${map.dims.join(", ")}]`);
    page.readDetection(map.data, mapWidth, mapHeight, detection.model.detection);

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

/** Every recognition network the manifest lists, with the scripts it reads. */
async function available(manifestUrl: string): Promise<OcrReady["recognizers"]> {
  await ocrReady;
  const { manifest, base } = await loadManifest(manifestUrl);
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

serve(
  {
    prepare: ([setup], progress) => prepare(setup as OcrSetup, progress as (value: OcrProgress) => void),
    recognizePage: ([request], progress) =>
      recognizePage(request as OcrPageRequest, progress as (value: OcrProgress) => void),
    available: ([manifestUrl]) => available(manifestUrl as string),
    release: () => release(),
  },
  (error) => error instanceof WebAssembly.RuntimeError || error instanceof WebAssembly.CompileError,
);
