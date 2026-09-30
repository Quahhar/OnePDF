// Where the web build's native tools live, and which versions it needs.

import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const webRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const workspaceRoot = path.resolve(webRoot, "..");

export const paths = {
  /** OnePDFWeb/web: the npm package. */
  webRoot,
  /** OnePDFWeb: the Cargo workspace. */
  workspaceRoot,
  /** Downloaded tools; not committed. */
  toolsRoot: path.join(workspaceRoot, ".tools"),
  /** wasm-bindgen output, one folder per module; not committed. */
  wasmOut: path.join(webRoot, "src", "wasm"),
};

/** Release archive names for this machine, or `undefined` when none is published. */
export function platformTargets() {
  return {
    "win32-x64": { bindgen: "x86_64-pc-windows-msvc", binaryen: "x86_64-windows" },
    "linux-x64": { bindgen: "x86_64-unknown-linux-musl", binaryen: "x86_64-linux" },
    "linux-arm64": { bindgen: "aarch64-unknown-linux-gnu", binaryen: "aarch64-linux" },
    "darwin-x64": { bindgen: "x86_64-apple-darwin", binaryen: "x86_64-macos" },
    "darwin-arm64": { bindgen: "aarch64-apple-darwin", binaryen: "arm64-macos" },
  }[`${process.platform}-${process.arch}`];
}

/** The `wasm-bindgen` crate's version in the workspace lock file. */
export async function wasmBindgenVersion() {
  const lock = await readFile(path.join(workspaceRoot, "Cargo.lock"), "utf8");
  const match = /\[\[package\]\]\r?\nname = "wasm-bindgen"\r?\nversion = "([^"]+)"/.exec(lock);
  if (!match) throw new Error("OnePDFWeb/Cargo.lock has no wasm-bindgen package; build the workspace once first");
  return match[1];
}

/** The Binaryen release pinned in package.json. */
export async function binaryenVersion() {
  const manifest = JSON.parse(await readFile(path.join(webRoot, "package.json"), "utf8"));
  const version = manifest.config?.binaryen;
  if (!version) throw new Error("package.json has no config.binaryen");
  return String(version);
}

/** Paths of the installed tool binaries. */
export async function toolPaths() {
  const targets = platformTargets();
  if (!targets) throw new Error(`no prebuilt tools are published for ${process.platform}-${process.arch}`);
  const exe = process.platform === "win32" ? ".exe" : "";
  const bindgen = await wasmBindgenVersion();
  const binaryen = await binaryenVersion();
  return {
    wasmBindgen: path.join(paths.toolsRoot, `wasm-bindgen-${bindgen}-${targets.bindgen}`, `wasm-bindgen${exe}`),
    wasmOpt: path.join(paths.toolsRoot, `binaryen-version_${binaryen}`, "bin", `wasm-opt${exe}`),
  };
}
