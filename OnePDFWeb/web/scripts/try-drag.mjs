// Drive the app in Chrome and drag a paragraph on a real document, reporting
// what actually happens at each stage.
//
//   node scripts/try-drag.mjs <file.pdf> [--headed] [--keep <dir>]
//
// This is a diagnostic, not a gate: it prints where the paragraph was, where
// the pointer took it, what was drawn under the pointer, and where the engine
// put it, so a drag that does nothing can be told apart from one that is never
// recognised.

import path from "node:path";
import { chromium } from "playwright-core";
import { createServer } from "vite";

import { paths } from "./tools.mjs";

const args = process.argv.slice(2);
const file = args.find((value) => !value.startsWith("--"));
if (!file) {
  console.error("usage: node scripts/try-drag.mjs <file.pdf> [--headed] [--keep <dir>]");
  process.exit(2);
}
const headed = args.includes("--headed");
const keepAt = args.indexOf("--keep");
const keep = keepAt >= 0 ? args[keepAt + 1] : undefined;

const server = await createServer({ root: paths.webRoot, server: { port: 0, strictPort: false }, logLevel: "warn" });
await server.listen();
const origin = `http://localhost:${server.httpServer.address().port}`;
const browser = await chromium.launch(
  process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH, headless: !headed } : { channel: "chrome", headless: !headed },
);

try {
  const context = await browser.newContext({ viewport: { width: 1280, height: 1000 }, deviceScaleFactor: 1 });
  const page = await context.newPage();
  const problems = [];
  page.on("console", (message) => message.type() === "error" && problems.push(message.text()));
  page.on("pageerror", (error) => problems.push(error.message));

  await page.goto(origin);
  await page.setInputFiles('input[type="file"]', path.resolve(file));
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 120_000 });
  // A file opens to be read; its paragraphs answer once Edit text is chosen.
  await page.getByRole("button", { name: "Edit text", exact: true }).click();

  const smallCheck = async (when) => {
    // ---- a small paragraph is still editable ------------------------------
    console.log("");
    console.log(`clicking a small paragraph ${when}`);
    const small = [...(await onPage())].filter((b) => b.h > 0).sort((a, b) => a.w * a.h - b.w * b.h)[0];
    console.log(`  smallest box is ${small.w}x${small.h}: ${small.label.slice(0, 40)}…`);
    await page.evaluate((k) => {
      const b = [...document.querySelectorAll("button.block")].find((x) => (x.getAttribute("aria-label") ?? "") === k);
      b?.scrollIntoView({ block: "center" });
    }, small.label);
    await page.waitForTimeout(200);
    await page.locator(`button.block[aria-label="${small.label.replace(/"/g, '\\"')}"]`).click({ timeout: 10_000 }).catch((error) => {
      console.log(`  the click itself failed: ${String(error).split(String.fromCharCode(10))[0]}`);
    });
    const opened = await page
      .locator("div.editor-text")
      .waitFor({ timeout: 8_000 })
      .then(() => true)
      .catch(() => false);
    console.log(`  editor opened = ${opened}`);
    if (!opened) {
      const what = await page.evaluate(() => {
        const el = document.elementFromPoint(window.innerWidth / 2, window.innerHeight / 2);
        return el ? `${el.tagName.toLowerCase()}.${el.className}` : "nothing";
      });
      console.log(`  what is under the middle of the view: ${what}`);
    }
    if (keep) await page.screenshot({ path: path.join(keep, "small-click.png") });
    // Leave the page as it was found: an open editor refuses every drag.
    if (opened) {
      await page.keyboard.press("Escape");
      await page.locator("div.editor-text").waitFor({ state: "detached", timeout: 10_000 }).catch(() => {});
    }
  
  };

  const all = page.locator("button.block");
  const free = page.locator("button.block:not([disabled])");
  console.log(`paragraphs drawn: ${await all.count()} (${await free.count()} not locked)`);
  if ((await free.count()) === 0) {
    console.log("nothing on this page can be moved; stopping");
    process.exit(0);
  }

  // Where every paragraph sits on the page itself, in page pixels. Screen
  // coordinates are useless across a drag: the view scrolls under it.
  const onPage = () =>
    page.evaluate(() => {
      const sheet = document.querySelector(".page").getBoundingClientRect();
      return [...document.querySelectorAll("button.block")].map((b) => {
        const r = b.getBoundingClientRect();
        return {
          label: b.getAttribute("aria-label") ?? "",
          x: Math.round((r.x - sheet.x) * 10) / 10,
          y: Math.round((r.y - sheet.y) * 10) / 10,
          w: Math.round(r.width),
          h: Math.round(r.height),
        };
      });
    });

  await smallCheck("on a fresh page (nothing dragged yet)");

  const before = await onPage();
  const biggest = [...before].sort((a, b) => b.w * b.h - a.w * a.h)[0];
  const key = biggest.label.slice(0, 40);
  console.log(`dragging: ${key}…`);
  console.log(`  on the page at ${biggest.x},${biggest.y} (${biggest.w}x${biggest.h})`);

  // Put it in the middle of the view, so the drag never reaches the edge band
  // and the page never scrolls under it.
  await page.locator("button.block").filter({ hasText: "" }).first().scrollIntoViewIfNeeded().catch(() => {});
  await page.evaluate((k) => {
    const b = [...document.querySelectorAll("button.block")].find((x) => (x.getAttribute("aria-label") ?? "").startsWith(k));
    b?.scrollIntoView({ block: "center" });
  }, key);
  await page.waitForTimeout(250);

  const grab = await page.evaluate((k) => {
    const b = [...document.querySelectorAll("button.block")].find((x) => (x.getAttribute("aria-label") ?? "").startsWith(k));
    const r = b.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
  }, key);

  const travel = { x: 40, y: 45 };
  await page.mouse.move(grab.x, grab.y);
  await page.mouse.down();
  await page.mouse.move(grab.x + 3, grab.y, { steps: 2 });
  console.log(`  after 3px:   carried = ${(await page.locator(".carry").count()) > 0} (slop is 4px, so false is right)`);
  await page.mouse.move(grab.x + travel.x, grab.y + travel.y, { steps: 12 });
  const lift = await page.locator("img.carry-lift").boundingBox();
  console.log(`  mid-drag:    carried = ${(await page.locator(".carry").count()) > 0}, picture = ${lift ? `${Math.round(lift.width)}x${Math.round(lift.height)}` : "NONE"}, guides = ${await page.locator(".carry-guide").count()}`);
  if (keep) await page.screenshot({ path: path.join(keep, "mid-drag.png") });
  const scrolled = await page.evaluate(() => window.scrollY);
  await page.mouse.up();

  await page.waitForSelector(".page[aria-busy='false']", { timeout: 120_000 });
  await page.waitForTimeout(800);
  console.log(`  the view scrolled ${await page.evaluate(() => window.scrollY) - scrolled}px during the drag (0 is what we want)`);

  const after = await onPage();
  // The paragraph by its text, however the rewrite respaced it.
  const start = biggest.label.slice("Edit: ".length, "Edit: ".length + 24);
  const landed = after.filter((b) => b.label.includes(start));
  if (landed.length === 0) console.log("  the text is GONE from the page");
  for (const b of landed) {
    console.log(`  landed at ${b.x},${b.y}, moved ${Math.round((b.x - biggest.x) * 10) / 10},${Math.round((b.y - biggest.y) * 10) / 10} css px; asked for ${travel.x},${travel.y}`);
    console.log(`  label ${b.label === biggest.label ? "unchanged" : "CHANGED"} by the rewrite`);
  }
  console.log(`  blocks on the page: ${before.length} before, ${after.length} after`);
  if (keep) await page.screenshot({ path: path.join(keep, "after-drop.png") });

  // ---- the handles on the box ------------------------------------------
  console.log("");
  console.log("handles");
  const other = after.find((b) => !b.label.includes(start) && b.w > 120);
  const otherKey = other.label.slice(0, 40);
  await page.evaluate((k) => {
    const b = [...document.querySelectorAll("button.block")].find((x) => (x.getAttribute("aria-label") ?? "").startsWith(k));
    b?.scrollIntoView({ block: "center" });
  }, otherKey);
  await page.waitForTimeout(250);
  const over = await page.evaluate((k) => {
    const b = [...document.querySelectorAll("button.block")].find((x) => (x.getAttribute("aria-label") ?? "").startsWith(k));
    const r = b.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2, left: r.x, right: r.x + r.width, mid: r.y + r.height / 2, top: r.y };
  }, otherKey);
  await page.mouse.move(over.x, over.y);
  await page.waitForTimeout(150);
  console.log(`  hovering ${otherKey}…`);
  console.log(`  box showing = ${(await page.locator(".frame").count()) > 0}, grips = ${await page.locator(".grip").count()} (left, right, keyframe)`);
  for (const which of ["grip-left", "grip-right", "grip-move"]) {
    const g = await page.locator(`.${which}`).boundingBox();
    console.log(`    ${which.padEnd(10)} ${g ? `${Math.round(g.width)}x${Math.round(g.height)} centred at ${Math.round(g.x + g.width / 2)},${Math.round(g.y + g.height / 2)}` : "MISSING"}`);
  }
  if (keep) await page.screenshot({ path: path.join(keep, "handles.png") });

  // Drag the right circle outwards: the box should lengthen that way only.
  const beforeStretch = (await onPage()).find((b) => b.label.startsWith(otherKey));
  const grip = await page.locator(".grip-right").boundingBox();
  await page.mouse.move(grip.x + grip.width / 2, grip.y + grip.height / 2);
  await page.mouse.down();
  await page.mouse.move(grip.x + grip.width / 2 + 60, grip.y + grip.height / 2, { steps: 12 });
  if (keep) await page.screenshot({ path: path.join(keep, "stretching.png") });
  await page.mouse.up();
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 120_000 });
  await page.waitForTimeout(800);
  const stretched = (await onPage()).find((b) => b.label.includes(otherKey.slice("Edit: ".length, "Edit: ".length + 20)));
  if (!stretched) console.log("  the paragraph is GONE after the stretch");
  else {
    console.log(`  right edge dragged +60: left ${beforeStretch.x} -> ${stretched.x} (should not move), width ${beforeStretch.w} -> ${stretched.w}`);
    console.log(`  lines re-wrapped: height ${beforeStretch.h} -> ${stretched.h}`);
  }
  if (keep) await page.screenshot({ path: path.join(keep, "after-stretch.png") });

  await smallCheck("after a drag has happened");

  // ---- marking words ----------------------------------------------------
  console.log("");
  console.log("highlighting (on a fresh load, so nothing above confuses it)");
  // A reload, not another setInputFiles: the same file in the same input does
  // not always reach the app, and then this measures the edited document.
  await page.goto(origin);
  await page.setInputFiles('input[type="file"]', path.resolve(file));
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 120_000 });
  await page.getByRole("button", { name: "Edit text", exact: true }).click();
  await page.locator("button.block").first().waitFor({ timeout: 30_000 });
  // The paragraphs are measured while Edit text lays them over the page;
  // Highlight is armed after, and arming does not move the page.
  // Find the widest paragraph, scroll it into view and measure it in one go,
  // so nothing can change between finding it and using it.
  const widest = await page.evaluate(() => {
    const boxes = [...document.querySelectorAll("button.block")].map((b) => ({ b, r: b.getBoundingClientRect() }));
    if (boxes.length === 0) return null;
    boxes.sort((p, q) => q.r.width * q.r.height - p.r.width * p.r.height);
    boxes[0].b.scrollIntoView({ block: "center" });
    return boxes[0].b.getAttribute("aria-label");
  });
  if (!widest) throw new Error("no paragraphs to mark");
  // Scrolled first, measured after: a rect taken before the scroll settles
  // points at whatever has moved into that place since.
  await page.waitForTimeout(400);
  const span = await page.evaluate((label) => {
    const all = [...document.querySelectorAll("button.block")];
    const b =
      all.find((x) => x.getAttribute("aria-label") === label) ??
      all.sort((p, q) => {
        const a = p.getBoundingClientRect();
        const c = q.getBoundingClientRect();
        return c.width * c.height - a.width * a.height;
      })[0];
    if (!b) return null;
    const r = b.getBoundingClientRect();
    return { x1: r.x + 8, y1: r.y + 6, x2: r.x + r.width - 8, y2: r.y + r.height - 6, label: b.getAttribute("aria-label") };
  }, widest);
  if (!span) throw new Error("the paragraph went away before it could be marked");
  await page.getByRole("button", { name: "All tools" }).click();
  await page.getByRole("button", { name: "Highlight" }).click();
  console.log(`  across: ${String(span.label).slice(0, 48)}…`);
  await page.mouse.move(span.x1, span.y1);
  await page.mouse.down();
  await page.mouse.move(span.x2, span.y2, { steps: 14 });
  const marks = await page.locator(".mark").count();
  console.log(`  dragged across the paragraph: ${marks} line(s) marked in the preview`);
  if (keep) await page.screenshot({ path: path.join(keep, "marking.png") });
  await page.mouse.up();
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 120_000 });
  await page.waitForTimeout(600);
  console.log(`  after release: preview cleared = ${(await page.locator(".mark").count()) === 0}`);
  const undoOn = await page.getByRole("button", { name: "Undo" }).isEnabled();
  console.log(`  the engine took it (undo is live) = ${undoOn}`);
  if (keep) await page.screenshot({ path: path.join(keep, "highlighted.png") });

  if (problems.length) console.log(`console errors: ${problems.join(" | ")}`);
} finally {
  await browser.close();
  await server.close();
}
