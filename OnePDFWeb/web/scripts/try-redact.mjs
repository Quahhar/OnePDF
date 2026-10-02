// Mark a region with the Redact tool on a real file, apply it, and report what
// the app says. Needs `npm run dev` running on localhost:5173.
//   node scripts/try-redact.mjs <file.pdf> <mode>   mode: words | loose | tight | partial
import { tmpdir } from "node:os";
import path from "node:path";
import { chromium } from "playwright-core";
const file = process.argv[2];
const mode = process.argv[3] ?? "loose";
const browser = await chromium.launch({ channel: "chrome", headless: true });
const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
const problems = [];
page.on("pageerror", (e) => problems.push(e.message));
page.on("console", (m) => m.type() === "error" && problems.push(m.text()));
await page.goto("http://localhost:5173/");
await page.waitForSelector(".home");
const chooser = page.waitForEvent("filechooser");
await page.getByRole("button", { name: "Open file" }).click();
await (await chooser).setFiles(file);
await page.waitForSelector(".page[aria-busy='false']", { timeout: 60000 });
await page.locator(".side").getByRole("button", { name: "Redact", exact: true }).click();
const sheet = await page.locator(".page").boundingBox();
// Pick a paragraph block from the overlay buttons? Redact page has none: use engine geometry.
const geo = await page.evaluate(async () => {
  const { getEngine } = await import("/src/app/services.ts");
  const engine = getEngine();
  let id = null;
  for (let at = 1; at <= 64; at++) { try { if ((await engine.pdfCanvasPageCount(at)) > 0) id = at; } catch {} }
  const blocks = await engine.pdfCanvasTextBlocks(id, 0);
  const p = await engine.pdfCanvasPage(id, 0);
  return { width: p.width, blocks: blocks.map((b) => ({ text: b.text.slice(0, 40), bounds: b.bounds, lines: b.lines.map((l) => l.bounds) })) };
});
const scale = sheet.width / geo.width;
const block = geo.blocks.find((b) => b.text.length > 20) ?? geo.blocks[0];
let box;
if (mode === "loose") box = { l: block.bounds.left - 4, t: block.bounds.top - 4, r: block.bounds.left + block.bounds.width + 4, b: block.bounds.top + block.bounds.height + 4 };
if (mode === "tight") box = { l: block.bounds.left, t: block.bounds.top, r: block.bounds.left + block.bounds.width, b: block.bounds.top + block.bounds.height };
if (mode === "partial") { const L = block.lines[0]; box = { l: L.left + L.width * 0.3, t: L.top - 2, r: L.left + L.width * 0.62, b: L.top + L.height + 2 }; }
if (mode === "words") { const L = block.lines[0]; box = { l: L.left - 3, t: L.top - 3, r: L.left + L.width + 3, b: L.top + L.height + 3 }; }
console.log("block:", block.text, JSON.stringify(block.bounds), "box", JSON.stringify(box));
// The sheet is taller than the window: scroll so the box is visible.
await page.locator(".canvas").evaluate((el, y) => el.scrollTo(0, Math.max(0, y - 200)), box.t * scale);
await page.waitForTimeout(200);
const s2 = await page.locator(".page").boundingBox();
await page.mouse.move(s2.x + box.l * scale, s2.y + box.t * scale);
await page.mouse.down();
await page.mouse.move(s2.x + box.r * scale, s2.y + box.b * scale, { steps: 8 });
await page.mouse.up();
await page.waitForTimeout(300);
const apply = page.getByRole("button", { name: /^Apply/ });
console.log("apply buttons:", await apply.count());
await apply.click();
await page.waitForFunction(() => document.querySelector(".status:not(.status-busy)"), null, { timeout: 60000 }).catch(() => {});
await page.waitForTimeout(500);
console.log("status:", await page.locator(".status").innerText().catch(() => "(none)"));
await page.screenshot({ path: path.join(tmpdir(), `redact-${mode}.png`) });
console.log(problems.length ? "console:\n" + problems.join("\n") : "no console errors");
await browser.close();
