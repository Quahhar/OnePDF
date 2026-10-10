// Write a gzip and a Brotli copy beside each file worth compressing, for
// nginx's gzip_static and brotli_static: the 40 MB of WebAssembly and the
// recognition models are compressed once, at their smallest, rather than for
// every visitor. Brotli makes the engine about a fifth smaller again than gzip.
//
//   node scripts/compress.mjs /var/www/onepdf-web/onepdf.new

import { readdir, readFile, stat, writeFile } from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";
import { brotliCompress, constants, gzip } from "node:zlib";

const root = process.argv[2];
if (!root) throw new Error("usage: node scripts/compress.mjs <folder>");

const worth = new Set([".wasm", ".js", ".css", ".json", ".html", ".svg", ".ttf", ".onnx", ".txt", ".webmanifest", ".ico"]);
const brotli = promisify(brotliCompress);
const gzipped = promisify(gzip);

async function* filesIn(folder) {
  for (const entry of await readdir(folder, { withFileTypes: true })) {
    const at = path.join(folder, entry.name);
    if (entry.isDirectory()) yield* filesIn(at);
    else if (worth.has(path.extname(entry.name)) && (await stat(at)).size > 1024) yield at;
  }
}

let before = 0;
let after = 0;
for await (const file of filesIn(root)) {
  const data = await readFile(file);
  const [gz, br] = await Promise.all([
    gzipped(data, { level: 9 }),
    brotli(data, {
      params: {
        [constants.BROTLI_PARAM_QUALITY]: 11,
        [constants.BROTLI_PARAM_LGWIN]: 24,
        [constants.BROTLI_PARAM_SIZE_HINT]: data.length,
      },
    }),
  ]);
  await writeFile(`${file}.gz`, gz);
  await writeFile(`${file}.br`, br);
  before += gz.length;
  after += br.length;
}
console.log(`compressed: ${(before / 1048576).toFixed(1)} MB as gzip, ${(after / 1048576).toFixed(1)} MB as Brotli`);
