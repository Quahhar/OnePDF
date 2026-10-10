// Tell search engines which pages changed, the moment they are published,
// rather than waiting for each to come back and look (indexnow.org: Bing,
// Yandex, Seznam, Naver and others share what one is sent; Google does not
// take part, and reads the sitemap instead).
//
//   node scripts/indexnow.mjs [--all] [--dry-run] [origin-with-base]
//
// Reads the published sitemap and sends the pages whose <lastmod> is today,
// or every page with --all (for the first time, or after a move). Run it
// after a deploy (README, "Hosting"). The key is site.indexNowKey, which the
// build publishes as <key>.txt beside the pages: proof that the list comes
// from whoever publishes this site.

import { readFile } from "node:fs/promises";
import path from "node:path";

import { paths } from "./tools.mjs";

const args = process.argv.slice(2);
const all = args.includes("--all");
const dryRun = args.includes("--dry-run");
const home = new URL(args.find((arg) => !arg.startsWith("--")) ?? "https://tensoractivity.com/onepdf/");

const siteTs = await readFile(path.join(paths.webRoot, "src/site/site.ts"), "utf8");
const key = /indexNowKey: "([0-9a-f]{32})"/.exec(siteTs)?.[1];
if (!key) throw new Error("src/site/site.ts names no indexNowKey");
const keyLocation = new URL(`${key}.txt`, home).href;

// The key as published must be the key sent, or every engine refuses the list.
const published = await fetch(keyLocation);
if (!published.ok || (await published.text()).trim() !== key) {
  throw new Error(`${keyLocation} does not hold the key: publish the build first`);
}

const sitemap = await (await fetch(new URL("sitemap.xml", home))).text();
const today = new Date().toISOString().slice(0, 10);
const urls = [...sitemap.matchAll(/<loc>(.*?)<\/loc>\s*<lastmod>(.*?)<\/lastmod>/g)]
  .filter(([, , day]) => all || day === today)
  .map(([, loc]) => loc);

if (urls.length === 0) {
  console.log("No page changed today; nothing to send. --all sends every page.");
  process.exit(0);
}
console.log(`${urls.length} page${urls.length === 1 ? "" : "s"}:\n  ${urls.join("\n  ")}`);
if (dryRun) process.exit(0);

const response = await fetch("https://api.indexnow.org/indexnow", {
  method: "POST",
  headers: { "content-type": "application/json; charset=utf-8" },
  body: JSON.stringify({ host: home.host, key, keyLocation, urlList: urls }),
});
// 200: received. 202: received, the key still being checked. Anything else is a refusal.
console.log(`IndexNow answered ${response.status} ${response.statusText}`);
if (response.status !== 200 && response.status !== 202) {
  console.error(await response.text());
  process.exit(1);
}
