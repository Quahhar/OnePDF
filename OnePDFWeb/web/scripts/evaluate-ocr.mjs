// Measures recognition against text that is known: runs the same pipeline the
// app runs: the OCR module and ONNX Runtime (its WebAssembly backend, in
// Node): on pages drawn by the engine, and compares what was read with what
// the page says.
//
//   node scripts/evaluate-ocr.mjs <scanned.pdf> --truth "<text>" [--det <id>] [--rec <id>]... [--dpi 216]
//   node scripts/evaluate-ocr.mjs <born-digital.pdf> [...]     # truth: the PDF's own text
//
// Prints each line read, the character error rate, and, for every character
// read with less than 95% confidence: the network's next likeliest reads.

import { readFile } from "node:fs/promises";
import path from "node:path";
import * as ort from "onnxruntime-web";

import { paths } from "./tools.mjs";

const args = process.argv.slice(2);
const input = args[0];
if (!input) {
  console.error("usage: evaluate-ocr.mjs <file.pdf> [--truth text] [--det id] [--rec id]... [--dpi n]");
  process.exit(1);
}
const values = (name) => args.flatMap((arg, i) => (arg === name && args[i + 1] !== undefined ? [args[i + 1]] : []));
const modelsRoot = path.join(paths.webRoot, "public", "models");
const manifest = JSON.parse(await readFile(path.join(modelsRoot, "manifest.json"), "utf8"));
const detectionId = values("--det")[0] ?? manifest.defaults.detection;
const recognizerIds = values("--rec").length ? values("--rec") : [manifest.defaults.recognition];
const dpi = Number(values("--dpi")[0] ?? 216);

const engine = await import("../src/wasm/engine/engine.js");
engine.initSync({ module: await readFile(path.join(paths.wasmOut, "engine", "engine_bg.wasm")) });
const ocr = await import("../src/wasm/ocr/ocr.js");
ocr.initSync({ module: await readFile(path.join(paths.wasmOut, "ocr", "ocr_bg.wasm")) });
ort.env.logLevel = "error";

const describe = (id) => {
  const model = manifest.models.find((entry) => entry.id === id);
  if (!model) throw new Error(`${id} is not downloaded (npm run models -- --model ${id})`);
  return model;
};
const session = async (model) =>
  ort.InferenceSession.create(await readFile(path.join(modelsRoot, model.file)), {
    executionProviders: ["wasm"],
    graphOptimizationLevel: "all",
    logSeverityLevel: 3,
  });

const bytes = new Uint8Array(await readFile(input));
const id = engine.openDocument(bytes, "pdf", null);
const plan = engine.pdfOcrPlan(id);
const truth = values("--truth")[0] ?? engine.fullText(id);
const pageIndex = plan.pages[0]?.pageIndex ?? 0;
const pageInfo = engine.pdfCanvasPage(id, pageIndex);
const scale = dpi / 72;
const drawn = await engine.renderPdfPage(bytes, pageIndex, scale);
console.log(`page ${pageIndex + 1}: ${drawn.width}×${drawn.height} at ${dpi} dpi (${pageInfo.width}×${pageInfo.height} pt)`);

const detectionModel = describe(detectionId);
const detection = await session(detectionModel);
// Each recognizer reads a page of its own, so no reading carries over.
const freshPage = () => new ocr.OcrPage(pageIndex, drawn.pixels, drawn.width, drawn.height);
let page = freshPage();
let started = performance.now();
const det = page.detectionInput(detectionModel.detection);
const detOut = (await detection.run({ [detection.inputNames[0]]: new ort.Tensor("float32", det.data, [1, 3, det.height, det.width]) }))[
  detection.outputNames[0]
];
const lines = page.readDetection(detOut.data, detOut.dims[3], detOut.dims[2], detectionModel.detection);
console.log(`${detectionId}: ${lines} lines in ${(performance.now() - started).toFixed(0)} ms`);
page.free();

for (const recognizerId of recognizerIds) {
  page = freshPage();
  page.readDetection(detOut.data, detOut.dims[3], detOut.dims[2], detectionModel.detection);
  const model = describe(recognizerId);
  const dictionary = JSON.parse(await readFile(path.join(modelsRoot, model.dictionary), "utf8"));
  const network = await session(model);
  const recognizer = new ocr.Recognizer(model.id, dictionary, undefined);
  const settings = model.recognition;
  started = performance.now();
  const batches = page.recognitionBatches(undefined, settings, settings.batchSize, settings.batchSize * 3 * settings.imageHeight * settings.maxWidth);
  const doubts = [];
  for (const batch of batches) {
    const output = (
      await network.run({ [network.inputNames[0]]: new ort.Tensor("float32", batch.data, [batch.lines.length, 3, batch.height, batch.width]) })
    )[network.outputNames[0]];
    const [count, steps, classes] = output.dims;
    // The characters the network was unsure of, with its next choices.
    for (let n = 0; n < count; n++) {
      let previous = 0;
      for (let step = 0; step < steps; step++) {
        const row = output.data.subarray((n * steps + step) * classes, (n * steps + step + 1) * classes);
        const ranked = [...row.keys()].sort((a, b) => row[b] - row[a]).slice(0, 4);
        const best = ranked[0];
        if (best !== 0 && best !== previous && row[best] < 0.95) {
          const name = (k) => (k === 0 ? "∅" : JSON.stringify(dictionary[k - 1]));
          doubts.push(`line ${batch.lines[n].line}: ${ranked.map((k) => `${name(k)} ${(row[k] * 100).toFixed(1)}%`).join(", ")}`);
        }
        previous = best;
      }
    }
    page.readRecognition(recognizer, output.data, steps, classes, batch.width, batch.lines);
  }
  const elapsed = performance.now() - started;
  const result = page.result(`evaluate/${detectionId}+${recognizerId}`);
  const read = result.blocks.flatMap((block) => block.lines.map((line) => line.text));
  const cer = errorRate(normalize(truth), normalize(read.join(" ")));
  console.log(`\n${recognizerId}: ${(elapsed).toFixed(0)} ms, character error rate ${(cer * 100).toFixed(2)}%`);
  for (const line of read) console.log(`  ${line}`);
  if (doubts.length) console.log(`  unsure:\n    ${doubts.join("\n    ")}`);
  recognizer.free();
  await network.release();
  page.free();
}

function normalize(text) {
  return text.replace(/\s+/g, " ").trim();
}

function errorRate(reference, hypothesis) {
  const a = [...reference];
  const b = [...hypothesis];
  let previous = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const current = [i];
    for (let j = 1; j <= b.length; j++) {
      current[j] = Math.min(previous[j] + 1, current[j - 1] + 1, previous[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
    }
    previous = current;
  }
  return previous[b.length] / Math.max(1, a.length);
}
