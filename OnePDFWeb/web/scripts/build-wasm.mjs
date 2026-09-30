// Builds the browser's WebAssembly modules and their JavaScript bindings.
//
//   node scripts/build-wasm.mjs                     # release: what ships
//   node scripts/build-wasm.mjs --profile web-dev   # faster to build, slower to run
//   node scripts/build-wasm.mjs --only engine       # one module
//
// For each module: `cargo build` for wasm32, wasm-bindgen into src/wasm/<name>,
// and, for release, wasm-opt, told exactly the WebAssembly features the
// compiler used (read from the module's `target_features` section).

import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, readFile, rm, stat } from "node:fs/promises";
import path from "node:path";
import { gzipSync, brotliCompressSync } from "node:zlib";

import { paths, toolPaths } from "./tools.mjs";

const modules = [
  { name: "engine", crate: "one_pdf_web" },
  { name: "ocr", crate: "one_pdf_ocr" },
];

const args = parseArgs(process.argv.slice(2));
const selected = args.only ? modules.filter((module) => module.name === args.only) : modules;
if (selected.length === 0) fail(`no module named ${args.only}; choose from ${modules.map((m) => m.name).join(", ")}`);

const tools = await toolPaths();
for (const [name, binary] of Object.entries(tools)) {
  if (!existsSync(binary)) fail(`${name} is not installed; run \`npm run setup\``);
}

const manifest = path.join(paths.workspaceRoot, "Cargo.toml");
run("cargo", [
  "build",
  "--manifest-path", manifest,
  "--target", "wasm32-unknown-unknown",
  "--profile", args.profile,
  ...selected.flatMap((module) => ["-p", module.crate]),
]);

const metadata = JSON.parse(
  run("cargo", ["metadata", "--format-version", "1", "--no-deps", "--manifest-path", manifest], { capture: true }),
);
// Cargo names the output folder after the profile, except that `dev` builds
// land in `debug`.
const profileDir = args.profile === "dev" ? "debug" : args.profile;
const artifacts = path.join(metadata.target_directory, "wasm32-unknown-unknown", profileDir);

for (const module of selected) {
  const input = path.join(artifacts, `${module.crate}.wasm`);
  const outDir = path.join(paths.wasmOut, module.name);
  await rm(outDir, { recursive: true, force: true });
  await mkdir(outDir, { recursive: true });

  const features = targetFeatures(await readFile(input));
  run(tools.wasmBindgen, ["--target", "web", "--out-dir", outDir, "--out-name", module.name, input]);

  const wasm = path.join(outDir, `${module.name}_bg.wasm`);
  if (args.profile === "release") {
    run(tools.wasmOpt, [wasm, "-o", wasm, "-O3", ...features.map(binaryenFlag)]);
  }
  const bytes = await readFile(wasm);
  console.log(
    `${module.name}: ${kib((await stat(wasm)).size)} ` +
      `(gzip ${kib(gzipSync(bytes, { level: 9 }).length)}, brotli ${kib(brotliCompressSync(bytes).length)})` +
      `, features: ${features.join(", ") || "none"}`,
  );
}

/**
 * The features a module was compiled with, from its `target_features` custom
 * section: a vector of (prefix, name), where prefix `+` means used and `-`
 * means disallowed.
 */
function targetFeatures(bytes) {
  const reader = { bytes, at: 8 };
  while (reader.at < bytes.length) {
    const id = bytes[reader.at++];
    const size = leb(reader);
    const end = reader.at + size;
    if (id === 0) {
      const name = string(reader);
      if (name === "target_features") {
        const count = leb(reader);
        const used = [];
        for (let i = 0; i < count; i++) {
          const prefix = String.fromCharCode(bytes[reader.at++]);
          const feature = string(reader);
          if (prefix === "+") used.push(feature);
        }
        return used;
      }
    }
    reader.at = end;
  }
  fail("the module has no target_features section, so its features are unknown");
}

function leb(reader) {
  let result = 0;
  let shift = 0;
  for (;;) {
    const byte = reader.bytes[reader.at++];
    result += (byte & 0x7f) * 2 ** shift;
    if ((byte & 0x80) === 0) return result;
    shift += 7;
  }
}

function string(reader) {
  const length = leb(reader);
  const text = new TextDecoder().decode(reader.bytes.subarray(reader.at, reader.at + length));
  reader.at += length;
  return text;
}

/** A compiler (LLVM) feature name as wasm-opt spells its switch. */
function binaryenFlag(feature) {
  const renamed = {
    simd128: "simd",
    "nontrapping-fptoint": "nontrapping-float-to-int",
    atomics: "threads",
  };
  return `--enable-${renamed[feature] ?? feature}`;
}

function parseArgs(argv) {
  const parsed = { profile: "release", only: undefined };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--profile") parsed.profile = argv[++i];
    else if (arg === "--only") parsed.only = argv[++i];
    else fail(`unknown argument ${arg}`);
  }
  if (!parsed.profile) fail("--profile needs a value");
  return parsed;
}

function run(command, commandArgs, { capture = false } = {}) {
  const result = spawnSync(command, commandArgs, {
    cwd: paths.webRoot,
    encoding: "utf8",
    stdio: capture ? ["ignore", "pipe", "inherit"] : "inherit",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (result.error) fail(`${command}: ${result.error.message}`);
  if (result.status !== 0) fail(`${path.basename(command)} exited with ${result.status}`);
  return result.stdout;
}

function kib(size) {
  return `${(size / 1024).toFixed(0)} KiB`;
}

function fail(message) {
  console.error(`build-wasm: ${message}`);
  process.exit(1);
}
