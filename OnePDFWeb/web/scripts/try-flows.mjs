// Drive the screen's own flows in Chrome and check what the engine did.
//
//   node scripts/try-flows.mjs [--headed] [--keep <dir>]
//
// The flows the side-panel redesign added, each checked against the engine
// rather than the screen where it can be:
//
// 1. a tool chosen on the home screen asks for the file, then opens on it;
// 2. Add text with nothing typed leaves the box waiting while the panel asks;
// 3. a redaction marked on the page is applied from the panel, and the words
//    are gone from the page's text;
// 4. Convert saves every page as a PNG picture into a chosen folder;
// 5. Split refuses a page that is not there, and saves the pages it is given;
// 6. Merge adds another PDF's pages;
// 7. closing unsaved work asks first;
// 8. a PDF dropped anywhere opens, and a dropped picture becomes a PDF;
//    the name across the top renames the file, and dark mode darkens the
//    whole site but the pages, and is remembered.
//
// `--keep <dir>` writes screenshots there.

import { mkdir, readFile } from "node:fs/promises";
import path from "node:path";
import { chromium } from "playwright-core";
import { createServer } from "vite";

import { paths } from "./tools.mjs";

// Signed out, the account check (/api/me) is answered 401, which the browser logs
// as a failed resource: the expected answer, not a problem the page has.
const expectedLog = (text) => /status of 401/.test(text);

const args = process.argv.slice(2);
const keepAt = args.indexOf("--keep");
const out = keepAt >= 0 ? args[keepAt + 1] : undefined;
const headed = args.includes("--headed");
if (out) await mkdir(out, { recursive: true });
const fixtures = path.resolve(paths.workspaceRoot, "..", "tests", "fixtures");
const sample = path.join(fixtures, "titan-sample.pdf");

const failures = [];
const check = (ok, message) => {
  console.log(ok ? `  ok   ${message}` : `  FAIL ${message}`);
  if (!ok) failures.push(message);
};

const server = await createServer({ root: paths.webRoot, server: { port: 0, strictPort: false }, logLevel: "warn" });
await server.listen();
const origin = `http://localhost:${server.httpServer.address().port}`;
const browser = await chromium.launch(
  process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH, headless: !headed } : { channel: "chrome", headless: !headed },
);
const problems = [];
try {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, deviceScaleFactor: 1, acceptDownloads: true });
  // Saving and folder writes go through the file system API: capture them.
  await context.addInitScript(() => {
    window.__written = [];
    const sink = (name) => ({
      async createWritable() {
        const parts = [];
        return {
          async write(data) {
            parts.push(data);
          },
          async close() {
            window.__written.push({ name, size: new Blob(parts).size });
          },
        };
      },
    });
    window.showSaveFilePicker = async (options) => sink(options?.suggestedName ?? "saved.pdf");
    window.showDirectoryPicker = async () => ({
      name: "Chosen folder",
      async getFileHandle(name, options) {
        if (!options?.create) throw new DOMException("missing", "NotFoundError");
        return sink(name);
      },
    });
  });
  const page = await context.newPage();
  page.on("console", (m) => m.type() === "error" && !expectedLog(m.text()) && problems.push(m.text()));
  page.on("pageerror", (e) => problems.push(e.message));
  const shot = async (name) => {
    if (out) await page.screenshot({ path: path.join(out, `${name}.png`) });
  };
  const settled = () => page.waitForSelector(".page[aria-busy='false']", { timeout: 60000 });
  const engineCall = (fn, ...args) =>
    page.evaluate(
      async ([source, rest]) => {
        const { getEngine } = await import("/src/app/services.ts");
        const engine = getEngine();
        let id = null;
        for (let at = 1; at <= 64; at++) {
          try {
            if ((await engine.pdfCanvasPageCount(at)) > 0) id = at;
          } catch {}
        }
        // eslint-disable-next-line no-new-func
        return new Function("engine", "id", "args", `return (${source})(engine, id, ...args)`)(engine, id, rest);
      },
      [fn.toString(), args],
    );
  const status = () => page.locator(".status").textContent().catch(() => "");

  await page.goto(origin);
  await page.waitForSelector(".home");

  // 1. Choosing a tool before any file: the command bar asks for the file, then opens on the tool.
  console.log("a tool chosen on the home screen");
  await page.keyboard.press("Control+k");
  await page.waitForSelector(".palette");
  await page.keyboard.type("compress");
  const chooser = page.waitForEvent("filechooser");
  await page.keyboard.press("Enter");
  await (await chooser).setFiles(sample);
  await settled();
  await page.waitForSelector("h4.side-title:text('Compress')", { timeout: 10000 }).catch(() => null);
  check((await page.locator("h4.side-title").first().textContent()) === "Compress", "the file opens on the Compress page");
  await page.getByRole("button", { name: "Compress", exact: true }).click();
  await page.waitForSelector(".done-card", { timeout: 30000 });
  check(true, `compressing reports: ${(await page.locator(".done-card").innerText()).replace(/\s+/g, " ")}`);
  await shot("f01-compressed");
  await page.getByRole("button", { name: "All tools" }).click();

  // 2. Add text with nothing typed: the box waits and the panel asks.
  console.log("add text, box first");
  await page.getByRole("button", { name: "Add text", exact: true }).click();
  const sheet = await page.locator(".page").boundingBox();
  await page.mouse.move(sheet.x + sheet.width * 0.2, sheet.y + 420);
  await page.mouse.down();
  await page.mouse.move(sheet.x + sheet.width * 0.6, sheet.y + 460, { steps: 8 });
  await page.mouse.up();
  await page.waitForSelector(".control.waiting", { timeout: 5000 });
  const focused = await page.evaluate(() => document.activeElement?.tagName);
  check(focused === "TEXTAREA", `the panel asks for the words and has the keyboard (${focused})`);
  check((await page.locator(".page .drawing-box").count()) === 1, "the drawn box waits on the page");
  await page.keyboard.type("Placed from the panel");
  await shot("f02-waiting");
  await page.getByRole("button", { name: "Place it" }).click();
  await settled();
  await page.waitForTimeout(500);
  const texts = await engineCall(async (engine, id) => (await engine.pdfCanvasTextBlocks(id, 0)).map((b) => b.text));
  check(texts.some((text) => text.includes("Placed from the panel")), "the words were put on the page");
  check((await page.locator(".control.waiting").count()) === 0, "and the panel stops asking");
  await page.getByRole("button", { name: "All tools" }).click();

  // 3. Redaction: mark, then apply from the panel.
  console.log("redaction");
  await page.getByRole("button", { name: "Redact", exact: true }).click();
  const target = await engineCall(async (engine, id) => {
    const blocks = await engine.pdfCanvasTextBlocks(id, 0);
    const page1 = await engine.pdfCanvasPage(id, 0);
    const block = blocks.find((b) => b.text.includes("Words"));
    return { bounds: block.bounds, width: page1.width };
  });
  const scale = sheet.width / target.width;
  const b = target.bounds;
  await page.mouse.move(sheet.x + (b.left - 4) * scale, sheet.y + (b.top - 4) * scale);
  await page.mouse.down();
  await page.mouse.move(sheet.x + (b.left + b.width + 4) * scale, sheet.y + (b.top + b.height + 4) * scale, { steps: 6 });
  await page.mouse.up();
  await page.waitForTimeout(200);
  await shot("f03-marked");
  const apply = page.getByRole("button", { name: /^Apply 1 redaction/ });
  check((await apply.count()) === 1, "the panel offers to apply the mark");
  await apply.click();
  await page.waitForFunction(() => /Removed|refus|cannot|not/i.test(document.querySelector(".status")?.textContent ?? ""), null, { timeout: 30000 });
  const redacted = await status();
  check(/Removed 1 region/.test(redacted ?? ""), `applying reports: ${redacted}`);
  await settled();
  const after = await engineCall(async (engine, id) => (await engine.pdfCanvasTextBlocks(id, 0)).map((b) => b.text));
  check(!after.some((text) => text.includes("Words")), "the redacted words are gone from the page's text");
  check((await page.locator(".dirty-dot").count()) === 1, "and the file shows as unsaved");
  await shot("f04-redacted");
  await page.getByRole("button", { name: "All tools" }).click();

  // 4. Convert every page to a picture.
  console.log("convert");
  await page.getByRole("button", { name: "Convert", exact: true }).click();
  await page.locator(".option").filter({ has: page.locator(".option-label", { hasText: /^PNG$/ }) }).click();
  await page.getByRole("button", { name: /^Save 3 pictures/ }).click();
  await page.waitForSelector(".done-card", { timeout: 30000 });
  const pictures = await page.evaluate(() => window.__written.filter((f) => f.name.endsWith(".png")));
  check(pictures.length === 3 && pictures.every((f) => f.size > 1000), `every page saved as a picture into the chosen folder (${pictures.map((f) => f.name).join(", ")})`);
  await page.getByRole("button", { name: "All tools" }).click();

  // 5. Split: pick pages.
  console.log("split");
  await page.getByRole("button", { name: "Split", exact: true }).click();
  await page.getByRole("textbox", { name: "Pages" }).fill("9");
  check((await page.locator(".field-error").textContent())?.includes("no page 9") ?? false, "a page that is not there is refused in words");
  await page.getByRole("textbox", { name: "Pages" }).fill("2-3");
  const split = page.waitForEvent("download");
  await page.getByRole("button", { name: /^Save 2 pages as a file/ }).click();
  const splitFile = await split;
  const splitBytes = await readFile(await splitFile.path());
  const splitPages = await page.evaluate(async (bytes) => {
    const { getEngine } = await import("/src/app/services.ts");
    const engine = getEngine();
    const id = await engine.openDocument(new Uint8Array(bytes), "pdf", null);
    const count = await engine.pdfCanvasPageCount(id);
    await engine.closeDocument(id);
    return count;
  }, [...splitBytes]);
  check(splitPages === 2, `the split file has 2 pages (${splitFile.suggestedFilename()}: ${splitPages})`);
  await page.getByRole("button", { name: "All tools" }).click();

  // 6. Merge another PDF in.
  console.log("merge");
  await page.getByRole("button", { name: "Merge", exact: true }).click();
  const merging = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Add PDFs…" }).click();
  await (await merging).setFiles(path.join(fixtures, "titan-forms.pdf"));
  await page.waitForSelector(".merge-list li:nth-child(2)");
  const before = await engineCall(async (engine, id) => engine.pdfCanvasPageCount(id));
  await page.getByRole("button", { name: /^Merge 2 files/ }).click();
  await page.waitForSelector(".done-card", { timeout: 30000 });
  await settled();
  const merged = await engineCall(async (engine, id) => engine.pdfCanvasPageCount(id));
  check(merged > before, `the merged file has more pages (${before} → ${merged})`);
  check((await page.locator(".topbar .pager-label").textContent())?.includes(`of ${merged}`) ?? false, "and the pager says so");
  await shot("f05-merged");

  // 7. Leaving unsaved work asks first.
  console.log("leaving unsaved work");
  await page.getByRole("button", { name: "Close file" }).click();
  check((await page.locator("[role='alertdialog']").count()) === 1, "closing with unsaved changes asks first");
  await shot("f06-confirm");
  await page.getByRole("button", { name: "Discard changes" }).click();
  await page.waitForSelector(".home");

  // 8. A file dropped anywhere is opened.
  console.log("drop anywhere");
  const bytes = [...(await readFile(sample))];
  const transfer = await page.evaluateHandle((data) => {
    const dt = new DataTransfer();
    dt.items.add(new File([new Uint8Array(data)], "dropped.pdf", { type: "application/pdf" }));
    return dt;
  }, bytes);
  await page.dispatchEvent(".home-main", "dragenter", { dataTransfer: transfer });
  await page.waitForSelector(".drop-overlay", { timeout: 3000 });
  check(true, "carrying a file over the window says it will be opened");
  await shot("f07-dropping");
  await page.dispatchEvent(".home-main", "drop", { dataTransfer: transfer });
  await settled();
  check((await page.locator(".doc-name").textContent()) === "dropped.pdf", "dropping it opens it");
  check((await page.locator(".drop-overlay").count()) === 0, "and the overlay goes");

  // 8a. The name across the top renames the file: what it saves as, and what the library calls it.
  console.log("rename");
  await page.locator("button.doc-name").click();
  const nameField = page.getByLabel("File name", { exact: true });
  check((await nameField.evaluate((input) => input.value.slice(input.selectionStart, input.selectionEnd))) === "dropped", "clicking the name selects it without its .pdf");
  await page.keyboard.type("Okoh CV");
  await page.keyboard.press("Escape");
  check((await page.locator("button.doc-name").textContent()) === "dropped.pdf", "Escape keeps the name it had");
  await page.locator("button.doc-name").click();
  await page.keyboard.type("Okoh CV");
  await page.keyboard.press("Enter");
  check((await page.locator("button.doc-name").textContent()) === "Okoh CV.pdf", "Enter renames it, keeping .pdf");
  check((await page.title()).startsWith("Okoh CV.pdf"), "and the window says so");
  await page.keyboard.press("Control+s");
  await page.waitForFunction(() => window.__written.some((file) => file.name === "Okoh CV.pdf"), null, { timeout: 30000 });
  check(true, "saving writes it under the new name");
  await shot("f07a-renamed");

  // 8b. Dark mode is the whole site's but the pages', which keep their colours; it is remembered.
  console.log("dark mode");
  const theme = () => page.evaluate(() => document.documentElement.dataset.theme);
  const backgrounds = () =>
    page.evaluate(() =>
      [".topbar", ".side", ".canvas"].map((selector) => {
        const [r, g, b] = getComputedStyle(document.querySelector(selector)).backgroundColor.match(/\d+/g).map(Number);
        return (r + g + b) / 3;
      }),
    );
  check((await theme()) === "light", "the site starts light where the system is light");
  await page.locator(".topbar .theme-toggle").click();
  check((await theme()) === "dark", "the moon turns it dark");
  const dark = await backgrounds();
  check(dark.every((level) => level < 60), `the bar, the panel and the canvas all go dark (${dark.map(Math.round).join(", ")})`);
  check(
    (await page.locator(".page-canvas").evaluate((canvas) => getComputedStyle(canvas).filter)) === "none",
    "but the pages keep their own colours",
  );
  await shot("f07b-dark");

  // 9. A picture dropped becomes a PDF.
  const png = await page.evaluate(async () => {
    const canvas = new OffscreenCanvas(1200, 800);
    const c = canvas.getContext("2d");
    c.fillStyle = "#fff";
    c.fillRect(0, 0, 1200, 800);
    c.fillStyle = "#333";
    c.font = "80px sans-serif";
    c.fillText("A photo of words", 100, 400);
    return [...new Uint8Array(await (await canvas.convertToBlob({ type: "image/png" })).arrayBuffer())];
  });
  const pictureDrop = await page.evaluateHandle((data) => {
    const dt = new DataTransfer();
    dt.items.add(new File([new Uint8Array(data)], "whiteboard.png", { type: "image/png" }));
    return dt;
  }, png);
  await page.dispatchEvent(".canvas", "drop", { dataTransfer: pictureDrop });
  await page.waitForFunction(() => document.querySelector(".doc-name")?.textContent === "whiteboard.pdf", null, { timeout: 30000 });
  await settled();
  const made = await engineCall(async (engine, id) => {
    const p = await engine.pdfCanvasPage(id, 0);
    return { width: p.width, height: p.height, needsOcr: p.needsOcr };
  });
  check(Math.abs(Math.max(made.width, made.height) - 842) < 2 && made.width > made.height, `the picture became a landscape A4-long page (${made.width.toFixed(0)} × ${made.height.toFixed(0)} pt)`);
  check((await page.getByRole("button", { name: /Recognise text/ }).count()) === 1, "and it is offered for recognition");
  await shot("f08-picture");

  await page.getByRole("button", { name: "Close file" }).click();
  await page.getByRole("button", { name: "Discard changes" }).click().catch(() => {});
  await page.waitForSelector(".home");
  await page.waitForTimeout(600);
  await shot("f09-home");
  const cards = await page.locator(".file-card").count();
  check(cards >= 2, `the library lists what was opened (${cards} files)`);
  check((await page.locator(".file-name", { hasText: "Okoh CV" }).count()) === 1, "under the name it was given");

  // Dark mode reaches the home screen, outlives a reload, and turns off from there.
  const navLevel = () =>
    page.evaluate(() => {
      const [r, g, b] = getComputedStyle(document.querySelector(".home-nav")).backgroundColor.match(/\d+/g).map(Number);
      return (r + g + b) / 3;
    });
  check((await navLevel()) < 60, "the home screen is dark too");
  await page.reload();
  await page.waitForSelector(".home");
  check((await theme()) === "dark" && (await page.locator(".home-nav .theme-toggle").getAttribute("aria-pressed")) === "true", "and stays dark after a reload");
  await page.locator(".home-nav .theme-toggle").click();
  check((await theme()) === "light" && (await navLevel()) > 200, "the sun turns it light again");
} finally {
  await browser.close();
  await server.close();
}
check(problems.length === 0, `no console errors${problems.length ? `: ${problems.join(" | ")}` : ""}`);
console.log(failures.length ? `\n${failures.length} failed` : "\nall flows passed");
process.exit(failures.length ? 1 : 0);
