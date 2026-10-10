// Lists the words the app shows through t()/tn() that no catalog translates
// yet, as the JSON skeleton i18n/app.json takes.
//   node --experimental-strip-types tool/i18n_missing.mjs
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const app = join(dirname(fileURLToPath(import.meta.url)), "..");
const web = join(app, "..", "OnePDFWeb", "web");
const own = JSON.parse(readFileSync(join(app, "i18n", "app.json"), "utf8"));
const es = { ...(await import(pathToFileURL(join(web, "src/i18n/ui/es.ts")).href)).catalog };
{
  const pages = readFileSync(join(web, "src/site/pages.ts"), "utf8");
  const { text } = await import(pathToFileURL(join(web, "src/site/locales/es.ts")).href);
  for (const m of pages.matchAll(/slug: "([^"]+)",[\s\S]{0,400}?name: "([^"]+)"/g)) if (text.tools?.[m[1]]) es[m[2]] = text.tools[m[1]].name;
  Object.assign(es, text.categories ?? {});
}

const keys = new Set();
const walk = (dir) => {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) { if (name !== "rust") walk(path); continue; }
    if (!name.endsWith(".dart") || name.endsWith(".g.dart")) continue;
    const text = readFileSync(path, "utf8");
    for (const m of text.matchAll(/(?<![\w.])tn?\(\s*'((?:[^'\\]|\\.)*)'(?:\s*,\s*'((?:[^'\\]|\\.)*)')?/g)) {
      keys.add(m[1].replace(/\\'/g, "'"));
      if (m[0].startsWith("tn") && m[2]) keys.add(m[2].replace(/\\'/g, "'"));
    }
  }
};
walk(join(app, "lib"));
// Labels kept in tables and passed through t() by name.
for (const m of readFileSync(join(app, "lib/src/app/catalog.dart"), "utf8").matchAll(/(?:english: |ToolJob\(|Section\(|ToolCategory\()\s*'((?:[^'\\]|\\.)*)'/g)) keys.add(m[1]);
for (const m of readFileSync(join(app, "lib/src/ui/tools.dart"), "utf8").matchAll(/^\s+\w+\('((?:[^'\\]|\\.)*)'/gm)) keys.add(m[1]);
for (const m of readFileSync(join(app, "lib/src/app/file_panels.dart"), "utf8").matchAll(/^\s+\w+\('((?:[^'\\]|\\.)*)', /gm)) keys.add(m[1]);
for (const m of readFileSync(join(app, "lib/src/ui/rich_text.dart"), "utf8").matchAll(/^\s+\w+\('((?:[^'\\]|\\.)*)'/gm)) keys.add(m[1]);
for (const m of readFileSync(join(app, "lib/src/ui/text_toolbar.dart"), "utf8").matchAll(/TitanPdfTextAlignment\.\w+: '((?:[^'\\]|\\.)*)'/g)) keys.add(m[1]);
for (const m of readFileSync(join(app, "lib/src/ui/panels/security_panel.dart"), "utf8").matchAll(/^\s+'((?:[^'\\]|\\.)*)': \(/gm)) keys.add(m[1]);
const missing = [...keys].filter((k) => !(k in es) && !(k in own)).sort();
console.log(JSON.stringify(missing, null, 1));
console.error(`${keys.size} words, ${missing.length} untranslated`);
