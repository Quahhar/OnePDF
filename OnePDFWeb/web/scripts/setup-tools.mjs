// Installs the two native tools the WebAssembly build needs into
// OnePDFWeb/.tools, each checked against its published SHA-256:
//
// * wasm-bindgen: must be exactly the version of the `wasm-bindgen` crate in
//   OnePDFWeb/Cargo.lock, or the bindings it writes do not match the module,
//   so the version is read from the lock file.
// * wasm-opt (Binaryen): the release pinned in package.json `config.binaryen`.
//
// Usage: node scripts/setup-tools.mjs

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, rm, writeFile } from "node:fs/promises";
import path from "node:path";

import { binaryenVersion, paths, platformTargets, toolPaths, wasmBindgenVersion } from "./tools.mjs";

try {
  const targets = platformTargets();
  if (!targets) {
    throw new Error(
      `no prebuilt tools are published for ${process.platform}-${process.arch}; ` +
        "install wasm-bindgen-cli and binaryen yourself",
    );
  }
  const bindgen = await wasmBindgenVersion();
  const binaryen = await binaryenVersion();
  const tools = await toolPaths();

  const bindgenRelease = `https://github.com/wasm-bindgen/wasm-bindgen/releases/download/${bindgen}`;
  const bindgenArchive = `wasm-bindgen-${bindgen}-${targets.bindgen}.tar.gz`;
  await install({
    label: `wasm-bindgen ${bindgen}`,
    binary: tools.wasmBindgen,
    archive: bindgenArchive,
    url: `${bindgenRelease}/${bindgenArchive}`,
    checksumUrl: `${bindgenRelease}/${bindgenArchive}.sha256sum`,
  });

  const binaryenRelease = `https://github.com/WebAssembly/binaryen/releases/download/version_${binaryen}`;
  const binaryenArchive = `binaryen-version_${binaryen}-${targets.binaryen}.tar.gz`;
  await install({
    label: `binaryen ${binaryen}`,
    binary: tools.wasmOpt,
    archive: binaryenArchive,
    url: `${binaryenRelease}/${binaryenArchive}`,
    checksumUrl: `${binaryenRelease}/${binaryenArchive}.sha256`,
  });

  for (const [name, binary] of [
    ["wasm-bindgen", tools.wasmBindgen],
    ["wasm-opt", tools.wasmOpt],
  ]) {
    const result = spawnSync(binary, ["--version"], { encoding: "utf8" });
    if (result.status !== 0) throw new Error(`${name} does not run: ${result.stderr || result.error}`);
    console.log(`${name}: ${result.stdout.trim()}`);
  }
} catch (error) {
  console.error(`setup-tools: ${error.message}`);
  process.exit(1);
}

async function install({ label, binary, archive, url, checksumUrl }) {
  if (existsSync(binary)) {
    console.log(`${label}: already installed`);
    return;
  }
  console.log(`${label}: downloading ${url}`);
  const [bytes, checksumText] = await Promise.all([download(url), download(checksumUrl)]);
  const expected = checksumText.toString("utf8").trim().split(/\s+/)[0].toLowerCase();
  const actual = createHash("sha256").update(bytes).digest("hex");
  if (expected !== actual) {
    throw new Error(`${label}: checksum mismatch (published ${expected}, downloaded ${actual})`);
  }

  await mkdir(paths.toolsRoot, { recursive: true });
  await writeFile(path.join(paths.toolsRoot, archive), bytes);
  // A bare file name and a working directory, never a drive-letter path: GNU
  // tar (Git for Windows) reads `C:` as a remote host.
  const result = spawnSync("tar", ["-xzf", archive], { cwd: paths.toolsRoot, encoding: "utf8" });
  await rm(path.join(paths.toolsRoot, archive));
  if (result.status !== 0) throw new Error(`${label}: cannot unpack: ${result.stderr || result.error}`);
  if (!existsSync(binary)) throw new Error(`${label}: unpacked, but ${binary} is not there`);
  console.log(`${label}: installed`);
}

async function download(url) {
  const response = await fetch(url, { redirect: "follow" });
  if (!response.ok) throw new Error(`GET ${url}: ${response.status} ${response.statusText}`);
  return Buffer.from(await response.arrayBuffer());
}
