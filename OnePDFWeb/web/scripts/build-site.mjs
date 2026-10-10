// Publish the site: the app built, and every page drawn to HTML ahead of time
// (src/entry-server.tsx), so it arrives with its title, its words and its
// links before any script has run, and the script takes over the page drawn.
//
//   ONEPDF_BASE=/onepdf/ ONEPDF_ORIGIN=https://tensoractivity.com node scripts/build-site.mjs
//
// Writes dist/: the home page as index.html, each other page as <slug>.html
// (and each of its other addresses), the missing page as 404.html, the
// sitemap, the IndexNow key, and adds the pages to what the service worker
// keeps. nginx serves <slug>.html for /<slug> (README, "Hosting").
//
// Also writes dist-nginx/redirects.conf, the server's permanent redirects
// from each page's other addresses to its own, and records in
// src/site/changed.json the day each page's words last changed, which the
// sitemap gives search engines.

import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { pathToFileURL } from "node:url";

import { build } from "vite";

import { paths } from "./tools.mjs";

const root = paths.webRoot;
// Where the site is written: dist/, or ONEPDF_OUT_DIR to build a staged copy
// beside the one last published from, without touching it.
const dist = process.env.ONEPDF_OUT_DIR ? path.resolve(process.env.ONEPDF_OUT_DIR) : path.join(root, "dist");
const server = path.join(root, "dist-ssr");
const base = process.env.ONEPDF_BASE ?? "/";

await build({ root, logLevel: "warn", build: { outDir: dist, emptyOutDir: true } });
await build({
  root,
  logLevel: "warn",
  build: { ssr: "src/entry-server.tsx", outDir: server, emptyOutDir: true },
});

const { loadEverything, renderSite, renderSitemap, siteFacts } = await import(pathToFileURL(path.join(server, "entry-server.js")).href);
await loadEverything();
const template = await readFile(path.join(dist, "index.html"), "utf8");
if (!template.includes("<!--site-head-->") || !template.includes("<!--site-body-->") || !template.includes('<html lang="en">')) {
  throw new Error('dist/index.html has lost its <!--site-head--> or <!--site-body--> marker, or its <html lang="en">');
}

/** Where an address of the site is inside dist/. */
const inside = (address) => (address.startsWith(base) ? address.slice(base.length) : address.replace(/^\//, ""));

/** The file a page's path is published as, inside dist/. */
const fileFor = (address) => {
  const file = inside(address);
  return file === "" ? "index.html" : `${file.replace(/\/$/, "")}.html`;
};

// The day each page last changed, by slug: kept with the source, so a page
// that has not changed keeps its day from build to build.
const changedFile = path.join(root, "src/site/changed.json");
const changed = JSON.parse(await readFile(changedFile, "utf8").catch(() => "{}"));
const today = new Date().toISOString().slice(0, 10);

let written = 0;
const pages = [];
const unpictured = [];
const redirects = [];
/** English pages also written in other languages, by slug (`""` the home page). */
const renderedTranslated = [];
for (const page of renderSite()) {
  // What the page says and links to, by which its change is noticed. The
  // scripts and styles the template adds are left out: their names change on
  // every build whether or not this page did.
  const fingerprint = createHash("sha256").update(page.head).update(page.body).digest("hex").slice(0, 16);
  if (changed[page.slug]?.fingerprint !== fingerprint) changed[page.slug] = { fingerprint, day: today };
  for (const alias of page.aliases) redirects.push([`${base}${alias}`, page.path]);
  if (page.english && page.translated && page.slug !== "") renderedTranslated.push(page.slug);
  if (page.shareImage && !existsSync(path.join(dist, inside(page.shareImage)))) unpictured.push(page.shareImage);
  // The service worker keeps every English page; a page in another language
  // is kept once it is visited, rather than every visitor fetching them all.
  if (page.path !== "/404" && page.english) pages.push(fileFor(page.path).replace(/\.html$/, "").replace(/^index$/, ""));
  // A function, not a string: a page's words may hold "$&", which a string
  // replacement would read as a pattern.
  const html = template
    .replace('<html lang="en">', () => `<html lang="${page.lang}">`)
    .replace("<!--site-head-->", () => page.head)
    .replace("<!--site-body-->", () => page.body);
  for (const address of [page.path, ...page.aliases.map((alias) => `${base}${alias}`)]) {
    await mkdir(path.dirname(path.join(dist, fileFor(address))), { recursive: true });
    await writeFile(path.join(dist, fileFor(address)), html);
    written++;
  }
}
// A shared link to a page with no picture shows a broken one.
if (unpictured.length > 0) {
  throw new Error(`No picture for ${unpictured.join(", ")}: run npm run share-images (scripts/share-images.mjs)`);
}
await writeFile(changedFile, `${JSON.stringify(changed, null, 2)}\n`);
// The sitemap, beside the pages; the host's robots.txt names it (README, "Hosting").
await writeFile(path.join(dist, "sitemap.xml"), renderSitemap((slug) => changed[slug]?.day ?? today));
// IndexNow's proof that a list of changed pages comes from this site (scripts/indexnow.mjs).
await writeFile(path.join(dist, `${siteFacts.indexNowKey}.txt`), siteFacts.indexNowKey);

// The server's redirects, included inside its `location` for the site
// (README, "Hosting"). An address people type for a page, like
// /combine-pdf, is sent on to the page's own; so is the same page asked for
// with .html, or as /index. One address per page is what search engines
// then see and count links to, rather than copies naming it as canonical.
// A visitor's language, from their country (nginx's $onepdf_country_lang,
// set from the country database in the server's http block, README
// "Hosting"): a first visit to an English page that is also written in their
// language is sent to that version. Never a search engine's crawler, which
// must reach every version to list it; never someone who has picked a
// language in the footer's menu (the onepdf_lang cookie, SiteChrome.tsx);
// and a 302, as the same address answers others differently.
//
// Worked out in maps, in the http block (geo.conf), so that inside the
// site's location there is only `if (…) { return …; }`: a `set` inside an
// `if` there would replace the location's try_files, and every page it
// matched would be "not found".
const escaped = renderedTranslated.map((slug) => slug.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|");
const geoConf = [
  "# Written by OnePDFWeb/web/scripts/build-site.mjs. Do not edit: build again.",
  "# Included in nginx's http block, after the map that sets $onepdf_country_lang.",
  "# Which English page this is: `home?query` or `page:slug?query`, if it is written in other languages too.",
  "map $request_uri $onepdf_geo_page {",
  '    default "";',
  `    "~^${base}(\\?.*)?$" "home$1";`,
  `    "~^${base}(${escaped})(\\?.*)?$" "page:$1$2";`,
  "}",
  "# Where to send this visitor: their country's language, unless a crawler or a language was picked.",
  'map "$onepdf_country_lang:$onepdf_is_bot:$cookie_onepdf_lang:$onepdf_geo_page" $onepdf_geo_target {',
  '    default "";',
  `    "~^(es|pt|fr|de):0::home(.*)$" "${base}$1$2";`,
  `    "~^(es|pt|fr|de):0::page:([^?]+)(.*)$" "${base}$1/$2$3";`,
  "}",
  "",
].join("\n");
const nginx = `${dist}-nginx`;
await mkdir(nginx, { recursive: true });
const homePath = base;
await writeFile(
  path.join(nginx, "redirects.conf"),
  [
    "# Written by OnePDFWeb/web/scripts/build-site.mjs from src/site/pages.ts. Do not edit:",
    "# build again. Included inside nginx's `location` for the site.",
    `location = ${base}404 { return 404; }`,
    // The visitor's language, from their country (geo.conf).
    'if ($onepdf_geo_target) { return 302 $onepdf_geo_target; }',
    // $request_uri, not $uri: the home page is served as index.html and the
    // missing page as 404.html from inside the server, and neither may be
    // sent away again.
    `if ($request_uri ~ "^${base}index(?:\\.html)?(\\?.*)?$") { return 301 ${homePath}$1; }`,
    `if ($request_uri ~ "^${base}([^?]+)\\.html(\\?.*)?$") { return 301 ${base}$1$2; }`,
    ...redirects.map(([from, to]) => `location = ${from} { return 301 ${to}$is_args$args; }`),
    "",
  ].join("\n"),
);
await writeFile(path.join(nginx, "geo.conf"), geoConf);
// The service worker keeps every page, so each opens offline as it was drawn
// (sw/sw.js); the build wrote its list of files, and the pages join it here.
const worker = path.join(dist, "sw.js");
const source = await readFile(worker, "utf8");
const [first, ...rest] = source.split("\n");
const prefix = "self.__BUILD__ = ";
if (!first.startsWith(prefix)) throw new Error("dist/sw.js does not start with its build facts");
const facts = JSON.parse(first.slice(prefix.length).replace(/;$/, ""));
facts.shell = [...new Set([...facts.shell, ...pages])];
await writeFile(worker, [`${prefix}${JSON.stringify(facts)};`, ...rest].join("\n"));
await rm(server, { recursive: true, force: true });
console.log(`published ${written} pages into ${path.relative(root, dist) || "."}/, and ${redirects.length} redirects into ${path.relative(root, nginx)}/`);
