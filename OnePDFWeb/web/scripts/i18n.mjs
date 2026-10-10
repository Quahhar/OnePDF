// The words OnePDF shows, and which of them each language's catalog has.
//
//   node scripts/i18n.mjs                 how complete each catalog is
//   node scripts/i18n.mjs missing es      the English still to translate, as JSON
//
// Every string passed to t(), tn() or msg() in src/ is a key (src/i18n/index.ts);
// each language's catalog is src/i18n/ui/<locale>.ts. tests/unit/i18n.test.ts
// holds every catalog to having every key, and nothing else.

import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SKIP = ["src/i18n/ui", "src/site/locales", "src/wasm", "src/engine/generated"];

const literal = String.raw`"((?:[^"\\\n]|\\.)*)"`;
const patterns = [
  new RegExp(String.raw`(?<![\w.$])t\(\s*${literal}`, "g"),
  new RegExp(String.raw`(?<![\w.$])msg\(\s*${literal}`, "g"),
  new RegExp(String.raw`(?<![\w.$])tn\(\s*${literal}\s*,\s*${literal}`, "g"),
];

function* sources(folder) {
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const at = path.join(folder, entry.name);
    const relative = path.relative(root, at);
    if (SKIP.some((skip) => relative === skip || relative.startsWith(`${skip}/`))) continue;
    if (entry.isDirectory()) yield* sources(at);
    else if (/\.(ts|tsx)$/.test(entry.name)) yield at;
  }
}

/** Every key in the source, with the first file it is in. */
export function keysInSource() {
  const keys = new Map();
  for (const file of sources(path.join(root, "src"))) {
    const text = readFileSync(file, "utf8");
    for (const pattern of patterns) {
      for (const match of text.matchAll(pattern)) {
        for (const raw of match.slice(1)) {
          if (raw === undefined) continue;
          const key = JSON.parse(`"${raw}"`);
          if (!keys.has(key)) keys.set(key, path.relative(root, file));
        }
      }
    }
  }
  return keys;
}

/** The `{name}`s a text fills in. */
export const placeholders = (text) => [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const keys = keysInSource();
  const [command, language] = process.argv.slice(2);
  const catalogOf = (code) => {
    const text = readFileSync(path.join(root, `src/i18n/ui/${code}.ts`), "utf8");
    const body = text.slice(text.indexOf("{", text.indexOf("Catalog =")));
    return new Function(`return ${body.replace(/;\s*$/, "")}`)();
  };
  if (command === "missing") {
    const catalog = catalogOf(language);
    const missing = Object.fromEntries([...keys.keys()].filter((key) => !(key in catalog)).map((key) => [key, key]));
    console.log(JSON.stringify(missing, null, 2));
  } else {
    console.log(`${keys.size} keys in the source`);
    for (const code of ["es", "pt", "fr", "de"]) {
      const catalog = catalogOf(code);
      const missing = [...keys.keys()].filter((key) => !(key in catalog)).length;
      const extra = Object.keys(catalog).filter((key) => !keys.has(key)).length;
      console.log(`${code}: ${missing} missing, ${extra} not used`);
    }
  }
}
