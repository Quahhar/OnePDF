// Draw the picture each page shows when its link is shared (Open Graph and
// Twitter cards, 1200 × 630): the page's heading and lead, its tool's icon,
// and what is true of every tool. Written to public/og/<slug>.jpg, home.jpg
// for the home page, and published with the site (src/site/head.ts names
// them while site.shareImages is on).
//
//   ONEPDF_BASE=/onepdf/ ONEPDF_ORIGIN=https://tensoractivity.com npm run share-images
//
// Run it again when a page's heading or lead changes, or a page is added:
// scripts/build-site.mjs refuses to publish a page without its picture. Drawn
// by Chrome (CHROME_PATH, else the installed Chrome), in Fraunces and Inter,
// which are downloaded once, pinned by checksum, into node_modules/.cache.

import { createHash } from "node:crypto";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import path from "node:path";

import { chromium } from "playwright-core";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

import { paths } from "./tools.mjs";

const root = paths.webRoot;
const out = path.join(root, "public/og");
const WIDTH = 1200;
const HEIGHT = 630;

/** The faces the pictures are set in (SIL Open Font License), pinned. */
const FONTS = [
  { family: "Fraunces", weight: 500, file: "fraunces-latin-500-normal.woff2", sha256: "93cb3b583effc712b0380d36212d6e3d1c94bf80660d31d0249853e557754526" },
  { family: "Inter", weight: 400, file: "inter-latin-400-normal.woff2", sha256: "dd05e326cf8eac3b55acecf29c842ed73e6e6dd06491cf47f7e8800680ab3e33" },
  { family: "Inter", weight: 600, file: "inter-latin-600-normal.woff2", sha256: "62553d159189834af73c9a6264704be5b2bee9a08da66a14768d8e5c6ffd2cdb" },
];

async function font({ family, file, sha256 }) {
  const cache = path.join(root, "node_modules/.cache/share-fonts");
  const local = path.join(cache, file);
  let bytes = await readFile(local).catch(() => null);
  if (!bytes) {
    const url = `https://cdn.jsdelivr.net/npm/@fontsource/${family.toLowerCase()}@5.1.0/files/${file}`;
    const response = await fetch(url);
    if (!response.ok) throw new Error(`${url}: ${response.status}`);
    bytes = Buffer.from(await response.arrayBuffer());
    await mkdir(cache, { recursive: true });
    await writeFile(local, bytes);
  }
  const digest = createHash("sha256").update(bytes).digest("hex");
  if (digest !== sha256) throw new Error(`${file} is not the font pinned here (sha256 ${digest})`);
  return bytes.toString("base64");
}

const escape = (text) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

const vite = await createServer({ root, server: { middlewareMode: true }, appType: "custom", logLevel: "warn" });
try {
  const { allPublishedPages, isWritten, home, pathOf, toolBySlug, loadSiteText, localeOfPage, siteIn } = await vite.ssrLoadModule("/src/site/pages.ts");
  const { locales, loadLocale, setLocale, t } = await vite.ssrLoadModule("/src/i18n/index.ts");
  await Promise.all(locales.flatMap((language) => [loadLocale(language), loadSiteText(language)]));
  const { site, absolute } = await vite.ssrLoadModule("/src/site/site.ts");
  const { shareImagePath, sharePromises } = await vite.ssrLoadModule("/src/site/head.ts");
  const { Icon } = await vite.ssrLoadModule("/src/app/icons.tsx");

  const faces = (await Promise.all(FONTS.map(async (face) => ({ ...face, data: await font(face) }))))
    .map(
      (face) =>
        `@font-face { font-family: "${face.family}"; font-weight: ${face.weight}; src: url(data:font/woff2;base64,${face.data}) format("woff2"); }`,
    )
    .join("\n");
  const address = absolute(pathOf(home)).replace(/^https?:\/\//, "").replace(/\/$/, "");
  const icon = (name, size) => renderToStaticMarkup(createElement(Icon, { name, size }));
  // The promises every picture makes, in the picture's language.
  const promises = () => sharePromises.filter((promise) => site.free || promise !== "Free").map((promise) => t(promise));

  /** What a page's picture says: a line above the heading, the heading, the lead, an icon. */
  const facts = (page) => {
    switch (page.kind) {
      case "home":
        return localeOfPage(page) === "en"
          ? { eyebrow: "PDF editor & converter", heading: "Every PDF tool, on your own device", lead: site.summary, icon: "file" }
          : { eyebrow: site.name, heading: page.h1, lead: page.description, icon: "file" };
      case "tool":
        return { eyebrow: siteIn(localeOfPage(page)).categoryName(page.category), heading: page.h1, lead: page.lead, icon: page.icon };
      default:
        return page.guide
          ? { eyebrow: "Guide", heading: page.h1, lead: page.guide.summary, icon: toolBySlug.get(page.guide.tools[0])?.icon ?? "file" }
          : { eyebrow: site.name, heading: page.h1, lead: page.description, icon: "file" };
    }
  };

  const card = (page) => {
    const { eyebrow, heading, lead, icon: iconName } = facts(page);
    return `<!doctype html><html><head><meta charset="utf-8"><style>
${faces}
* { box-sizing: border-box; }
html, body { margin: 0; width: ${WIDTH}px; height: ${HEIGHT}px; overflow: hidden; }
body {
  display: flex; flex-direction: column; justify-content: space-between;
  padding: 64px 72px 56px;
  background: radial-gradient(circle at 92% 8%, #f3dacb 0, rgba(243, 218, 203, 0) 46%), #faf6ef;
  color: #2a251f; font-family: Inter, sans-serif;
}
.brand { display: flex; align-items: baseline; gap: 14px; }
.brand b { font: 500 40px/1 Fraunces, serif; letter-spacing: -0.01em; }
.brand span { font-size: 22px; color: #6b6255; }
.main { display: flex; align-items: center; gap: 56px; }
.text { flex: 1; min-width: 0; }
.eyebrow { margin: 0 0 18px; font-size: 21px; font-weight: 600; letter-spacing: 0.08em; text-transform: uppercase; color: #903f1c; }
h1 { margin: 0; font: 500 ${heading.length > 48 ? 54 : heading.length > 26 ? 62 : 72}px/1.06 Fraunces, serif; letter-spacing: -0.015em; }
p { margin: 22px 0 0; font-size: 27px; line-height: 1.38; color: #4a4339;
    display: -webkit-box; -webkit-line-clamp: ${heading.length > 48 ? 2 : 3}; -webkit-box-orient: vertical; overflow: hidden; }
.art { position: relative; flex: none; width: 250px; height: 300px; }
.sheet { position: absolute; inset: 0; border-radius: 26px; background: #fffdf9;
         box-shadow: 0 24px 60px rgb(66 48 28 / 16%), 0 6px 16px rgb(66 48 28 / 8%); }
.sheet.back { transform: rotate(7deg) translate(18px, 6px); background: #f6f1e8; }
.tile { position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%);
        display: grid; place-items: center; width: 150px; height: 150px; border-radius: 40px;
        background: #f9ede5; color: #903f1c; }
.foot { display: flex; align-items: center; justify-content: space-between; }
.promises { display: flex; gap: 12px; }
.promises span { padding: 10px 20px; border-radius: 999px; background: #fffdf9; border: 2px solid #ebe3d6;
                 font-size: 21px; font-weight: 600; color: #4a4339; }
.address { font-size: 22px; font-weight: 600; color: #903f1c; }
</style></head><body>
<div class="brand"><b>${escape(site.name)}</b><span>by ${escape(site.company.name)}</span></div>
<div class="main">
  <div class="text"><div class="eyebrow">${escape(eyebrow)}</div><h1>${escape(heading)}</h1><p>${escape(lead)}</p></div>
  <div class="art"><div class="sheet back"></div><div class="sheet"></div><div class="tile">${icon(iconName, 76)}</div></div>
</div>
<div class="foot"><div class="promises">${promises().map((text) => `<span>${escape(text)}</span>`).join("")}</div><div class="address">${escape(address)}</div></div>
</body></html>`;
  };

  const browser = await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" });
  const tab = await browser.newPage({ viewport: { width: WIDTH, height: HEIGHT } });
  await rm(out, { recursive: true, force: true });
  await mkdir(out, { recursive: true });
  let drawn = 0;
  for (const page of allPublishedPages().filter(isWritten)) {
    setLocale(localeOfPage(page));
    await tab.setContent(card(page), { waitUntil: "load" });
    await tab.evaluate(() => document.fonts.ready);
    const file = path.join(out, path.relative(`${path.dirname(shareImagePath(home))}`, shareImagePath(page)));
    await mkdir(path.dirname(file), { recursive: true });
    await tab.screenshot({ path: file, type: "jpeg", quality: 88 });
    drawn++;
  }
  await browser.close();
  console.log(`drew ${drawn} pictures into ${path.relative(root, out)}/`);
} finally {
  await vite.close();
}
