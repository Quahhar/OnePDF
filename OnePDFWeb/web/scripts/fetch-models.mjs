// Downloads text recognition models into public/models and describes them in
// public/models/manifest.json, which the app reads to know what it can load.
//
//   node scripts/fetch-models.mjs                 # the models models.json bundles
//   node scripts/fetch-models.mjs --model <id>    # one more (repeatable)
//   node scripts/fetch-models.mjs --all           # every model in the catalog
//
// Every ONNX file is checked against the SHA-256 Hugging Face publishes for
// it. Sizes, thresholds and characters come from each model's own
// inference.yml; the catalog's `pipeline` fills only what a model leaves open.

import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, readdir, readFile, rename, writeFile } from "node:fs/promises";
import path from "node:path";
import { parse as parseYaml } from "yaml";

import { paths } from "./tools.mjs";

const catalog = JSON.parse(await readFile(path.join(paths.webRoot, "models.json"), "utf8"));
const modelsRoot = path.join(paths.webRoot, "public", "models");

const args = process.argv.slice(2);
const wanted = new Set();
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--all") catalog.models.forEach((model) => wanted.add(model.id));
  else if (args[i] === "--model") wanted.add(args[++i]);
  else fail(`unknown argument ${args[i]}`);
}
if (wanted.size === 0) catalog.models.filter((model) => model.bundled).forEach((model) => wanted.add(model.id));

for (const id of wanted) {
  const model = catalog.models.find((entry) => entry.id === id);
  if (!model) fail(`${id} is not in models.json`);
  await fetchModel(model);
}
await writeManifest();

async function fetchModel(model) {
  const dir = path.join(modelsRoot, model.id);
  const describedAt = path.join(dir, "model.json");
  const onnxAt = path.join(dir, "model.onnx");
  const expected = await publishedSha256(model.repo, "inference.onnx");
  await mkdir(dir, { recursive: true });

  // The configuration is small and is the source of every setting, so it is
  // read afresh each run; the network is downloaded only when it changed.
  const yml = (await download(url(model.repo, "inference.yml"))).toString("utf8");
  const config = parseYaml(yml);
  const declared = config?.Global?.model_name;
  if (declared !== model.id) fail(`${model.repo}: inference.yml names ${declared}, not ${model.id}`);

  const previous = existsSync(describedAt) ? JSON.parse(await readFile(describedAt, "utf8")) : null;
  if (previous?.sha256 === expected && existsSync(onnxAt)) {
    console.log(`${model.id}: network up to date`);
  } else {
    console.log(`${model.id}: downloading`);
    const onnx = await download(url(model.repo, "inference.onnx"));
    const sha256 = createHash("sha256").update(onnx).digest("hex");
    if (sha256 !== expected) fail(`${model.id}: checksum mismatch (published ${expected}, downloaded ${sha256})`);
    await writeFile(`${onnxAt}.part`, onnx);
    await rename(`${onnxAt}.part`, onnxAt);
    console.log(`${model.id}: ${(onnx.length / 1048576).toFixed(1)} MiB`);
  }
  const bytes = (await readFile(onnxAt)).length;

  const description = { id: model.id, kind: model.kind, repo: model.repo, file: `${model.id}/model.onnx`, bytes, sha256: expected };
  if (model.kind === "detection") {
    description.detection = detectionSettings(config, model.id);
  } else if (model.kind === "recognition") {
    const { settings, dictionary } = recognitionSettings(config, model.id);
    description.recognition = settings;
    description.dictionary = `${model.id}/dictionary.json`;
    description.dictionarySize = dictionary.length;
    await writeFile(path.join(dir, "dictionary.json"), JSON.stringify(dictionary));
  } else {
    fail(`${model.id}: unknown kind ${model.kind}`);
  }
  await writeFile(describedAt, JSON.stringify(description, null, 2));
}

/** The transform named `name` in a model's preprocessing list. */
function transform(config, name) {
  const ops = config?.PreProcess?.transform_ops ?? [];
  const op = ops.find((entry) => entry && Object.prototype.hasOwnProperty.call(entry, name));
  return op ? (op[name] ?? {}) : undefined;
}

function number(value, what) {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value === "string") {
    // PaddleOCR writes scales as fractions: "1./255.".
    const parts = value.replace(/\s/g, "").split("/");
    const parsed = parts.map((part) => Number(part.replace(/\.$/, "")));
    if (parsed.every(Number.isFinite)) {
      if (parsed.length === 1) return parsed[0];
      if (parsed.length === 2 && parsed[1] !== 0) return parsed[0] / parsed[1];
    }
  }
  fail(`${what} is not a number: ${JSON.stringify(value)}`);
}

function triple(value, what) {
  if (!Array.isArray(value) || value.length !== 3) fail(`${what} is not three numbers: ${JSON.stringify(value)}`);
  return value.map((item, index) => number(item, `${what}[${index}]`));
}

function detectionSettings(config, id) {
  const pipeline = catalog.pipeline.detection;
  const resize = transform(config, "DetResizeForTest") ?? {};
  const normalize = transform(config, "NormalizeImage");
  if (!normalize) fail(`${id}: inference.yml has no NormalizeImage`);
  const post = config.PostProcess ?? {};
  if (post.name !== "DBPostProcess") fail(`${id}: expected DBPostProcess, found ${post.name}`);
  const pick = (own, fallback, what) => number(own ?? fallback, `${id} ${what}`);
  return {
    limitSideLen: pick(resize.limit_side_len ?? resize.resize_long, pipeline.limitSideLen, "limit_side_len"),
    limitType: resize.limit_type ?? pipeline.limitType,
    maxSideLimit: pick(resize.max_side_limit, pipeline.maxSideLimit, "max_side_limit"),
    thresh: pick(post.thresh, undefined, "thresh"),
    boxThresh: pick(post.box_thresh, undefined, "box_thresh"),
    unclipRatio: pick(post.unclip_ratio, undefined, "unclip_ratio"),
    maxCandidates: pick(post.max_candidates, pipeline.maxCandidates, "max_candidates"),
    mean: triple(normalize.mean, `${id} mean`),
    std: triple(normalize.std, `${id} std`),
    scale: number(normalize.scale, `${id} scale`),
  };
}

function recognitionSettings(config, id) {
  const resize = transform(config, "RecResizeImg");
  const shape = resize?.image_shape;
  if (!Array.isArray(shape) || shape.length !== 3 || shape[0] !== 3) {
    fail(`${id}: RecResizeImg.image_shape is not [3, height, width]: ${JSON.stringify(shape)}`);
  }
  const post = config.PostProcess ?? {};
  if (post.name !== "CTCLabelDecode") fail(`${id}: expected CTCLabelDecode, found ${post.name}`);
  const characters = post.character_dict;
  if (!Array.isArray(characters) || characters.length === 0) fail(`${id}: inference.yml has no character_dict`);
  // PaddleOCR decodes with a space after the listed characters.
  const dictionary = [...characters.map(String), " "];
  return {
    settings: {
      imageHeight: number(shape[1], `${id} image height`),
      baseWidth: number(shape[2], `${id} image width`),
      maxWidth: catalog.pipeline.recognition.maxWidth,
      batchSize: catalog.pipeline.recognition.batchSize,
    },
    dictionary,
  };
}

async function writeManifest() {
  const models = [];
  const present = existsSync(modelsRoot) ? await readdir(modelsRoot, { withFileTypes: true }) : [];
  for (const entry of catalog.models) {
    if (!present.some((dirent) => dirent.isDirectory() && dirent.name === entry.id)) continue;
    const describedAt = path.join(modelsRoot, entry.id, "model.json");
    if (!existsSync(describedAt) || !existsSync(path.join(modelsRoot, entry.id, "model.onnx"))) continue;
    models.push(JSON.parse(await readFile(describedAt, "utf8")));
  }
  const manifest = { defaults: catalog.defaults, models };
  await writeFile(path.join(modelsRoot, "manifest.json"), JSON.stringify(manifest, null, 2));
  console.log(`manifest: ${models.map((model) => model.id).join(", ") || "no models"}`);
}

function url(repo, file) {
  return catalog.source.replace("{repo}", repo).replace("{file}", file);
}

async function publishedSha256(repo, file) {
  const listing = await download(`https://huggingface.co/api/models/${repo}/tree/main`);
  const entry = JSON.parse(listing.toString("utf8")).find((item) => item.path === file);
  const sha256 = entry?.lfs?.oid;
  if (!sha256) fail(`${repo}: Hugging Face publishes no checksum for ${file}`);
  return sha256;
}

async function download(address) {
  const response = await fetch(address, { redirect: "follow" });
  if (!response.ok) fail(`GET ${address}: ${response.status} ${response.statusText}`);
  return Buffer.from(await response.arrayBuffer());
}

function fail(message) {
  console.error(`fetch-models: ${message}`);
  process.exit(1);
}
