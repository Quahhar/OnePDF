// Downloads the fonts text falls back on into public/fonts and lists them, in
// their fallback order, in public/fonts/manifest.json, which the engine's
// worker reads to know what it can fetch.
//
//   node scripts/fetch-fonts.mjs
//
// Every file is checked against the SHA-256 fonts.json pins for it, and one
// already present with the right checksum is not downloaded again.

import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import path from "node:path";

import { paths } from "./tools.mjs";

const catalog = JSON.parse(await readFile(path.join(paths.webRoot, "fonts.json"), "utf8"));
const fontsRoot = path.join(paths.webRoot, "public", "fonts");
if (process.argv.length > 2) fail(`takes no arguments, was given ${process.argv.slice(2).join(" ")}`);

await mkdir(fontsRoot, { recursive: true });
const faces = [];
for (const font of catalog.fonts) {
  const at = path.join(fontsRoot, font.file);
  const present = existsSync(at) ? await readFile(at) : null;
  if (present && sha256(present) === font.sha256) {
    console.log(`${font.file}: up to date`);
  } else {
    const address = catalog.source.replace("{family}", font.family).replace("{file}", font.file);
    const bytes = await download(address);
    const got = sha256(bytes);
    if (got !== font.sha256) fail(`${font.file}: checksum mismatch (pinned ${font.sha256}, downloaded ${got})`);
    await writeFile(`${at}.part`, bytes);
    await rename(`${at}.part`, at);
    console.log(`${font.file}: ${(bytes.length / 1024).toFixed(0)} KiB`);
  }
  faces.push({ file: font.file, languages: font.languages });
}
await writeFile(path.join(fontsRoot, "manifest.json"), JSON.stringify({ faces }, null, 2));
console.log(`manifest: ${faces.length} faces`);

function sha256(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

async function download(address) {
  const response = await fetch(address, { redirect: "follow" });
  if (!response.ok) fail(`GET ${address}: ${response.status} ${response.statusText}`);
  return Buffer.from(await response.arrayBuffer());
}

function fail(message) {
  console.error(`fetch-fonts: ${message}`);
  process.exit(1);
}
