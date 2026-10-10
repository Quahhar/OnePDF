// End-to-end: the app in a real browser, driven like a person would.
//
//   node scripts/browser-test.mjs [--headed] [--backend auto|webgpu|wasm] [--keep <dir>]
//
// Starts the dev server, opens Chrome (the installed one: nothing is
// downloaded), and checks that:
//
// 1. a born-digital PDF opens, draws, and a paragraph can be retyped in
//    place, undone, and saved;
// 2. a scanned receipt: made here by printing an HTML receipt with Chrome,
//    drawing it, and wrapping the pictures in a PDF: is recognised, and what
//    was read matches the receipt's text closely;
// 3. a recognised word can then be edited like any other.
//
// `--keep <dir>` writes the scanned PDF, the saved PDF and screenshots there.
// `--backend` picks where recognition runs (the app's `?ocr-backend=`).

import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { chromium } from "playwright-core";
import { createServer } from "vite";

import { paths } from "./tools.mjs";

// Signed out, the account check (/api/me) is answered 401, which the browser logs
// as a failed resource: the expected answer, not a problem the page has.
const expectedLog = (text) => /status of 401/.test(text);

const args = process.argv.slice(2);
const option = (name) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : undefined;
};
const headed = args.includes("--headed");
const keep = option("--keep");
const backend = option("--backend") ?? "auto";

const fixtures = path.resolve(paths.workspaceRoot, "..", "tests", "fixtures");
const failures = [];
const check = (condition, message) => {
  if (condition) console.log(`  ok  ${message}`);
  else {
    console.log(`  FAIL ${message}`);
    failures.push(message);
  }
};
// A shortfall that is known and tracked: reported every run, fixed elsewhere.
const gap = (condition, message, why) => console.log(condition ? `  ok  ${message}` : `  GAP  ${message}: ${why}`);

const server = await createServer({ root: paths.webRoot, server: { port: 0, strictPort: false }, logLevel: "warn" });
await server.listen();
const address = server.httpServer.address();
const origin = `http://localhost:${address.port}`;

const browser = await chromium.launch({
  ...(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" }),
  headless: !headed,
  args: ["--enable-unsafe-webgpu", "--enable-features=Vulkan"],
});

try {
  const context = await browser.newContext({ viewport: { width: 1280, height: 1000 }, deviceScaleFactor: 1 });
  // Saving goes through the file system API; capture what would be written.
  await context.addInitScript(() => {
    window.showSaveFilePicker = async () => ({
      async createWritable() {
        const parts = [];
        return {
          async write(data) {
            parts.push(data);
          },
          async close() {
            const blob = new Blob(parts);
            window.__saved = Array.from(new Uint8Array(await blob.arrayBuffer()));
          },
        };
      },
    });
  });

  const page = await context.newPage();
  // Wait for `selector`; on a timeout, say what the page shows instead.
  // Where something has come to rest on screen. React replaces the page's
  // buttons whenever the document changes: a handle taken a moment ago may
  // already be gone, and the first box that appears after an edit can still be
  // the old one, so this waits for two readings in a row to agree.
  const boxOf = async (selector, timeout = 30_000) => {
    const until = Date.now() + timeout;
    let last = null;
    for (;;) {
      const box = await page.locator(selector).boundingBox().catch(() => null);
      if (box && last && box.x === last.x && box.y === last.y) return box;
      if (Date.now() > until) return box ?? last;
      last = box;
      await page.waitForTimeout(150);
    }
  };

  const expect = async (selector, timeout = 30_000) => {
    try {
      return await page.waitForSelector(selector, { timeout });
    } catch (error) {
      const shown = await page.evaluate(() => ({
        status: document.querySelector(".status")?.textContent ?? null,
        refusal: document.querySelector(".editor-refusal")?.textContent ?? null,
        blocks: [...document.querySelectorAll("button.block")].map((button) => button.getAttribute("data-text")),
      }));
      if (keep) await page.screenshot({ path: path.join(keep, "timeout.png") });
      throw new Error(`${selector} did not appear: ${JSON.stringify(shown, null, 2)}
console: ${problems.join(" | ")}`, { cause: error });
    }
  };
  const problems = [];
  page.on("console", (message) => {
    if (message.type() === "error" && !expectedLog(message.text())) problems.push(message.text());
  });
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("response", (response) => {
    // Signed out, `/api/me` answers 401: that is how the app learns it.
    const signedOut = response.status() === 401 && new URL(response.url()).pathname.endsWith("/api/me");
    if (response.status() >= 400 && !signedOut) problems.push(`${response.status()} ${response.url()}`);
  });

  await page.goto(origin);
  check((await page.evaluate(() => self.crossOriginIsolated)) === true, "the page is cross-origin isolated (threads for recognition)");

  // 1. A born-digital PDF.
  console.log("born-digital PDF");
  await page.setInputFiles('input[type="file"]', path.join(fixtures, "titan-sample.pdf"));
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });
  // A file opens to be read; its paragraphs answer only once Edit text is chosen.
  check((await page.locator("button.block").count()) === 0, "the file opens to be read, with nothing on the page editable");
  await page.getByRole("button", { name: "Edit text", exact: true }).click();
  const blocks = page.locator("button.block:not([disabled])");
  await blocks.first().waitFor({ timeout: 30_000 });
  // `data-text` is the paragraph exactly; `aria-label` is a short name for
  // the control, so it is not what a test should match a paragraph by.
  const before = await blocks.first().getAttribute("aria-label");
  check(Boolean(before?.startsWith("Edit: ")), `paragraphs are laid over the page (${before})`);
  const original = await blocks.first().getAttribute("data-text");

  await blocks.first().click();
  const editor = page.locator("div.editor-text");
  await editor.waitFor();
  check((await editor.innerText()).trim() === original, "the editor opens on the paragraph's text");
  const replacement = "Retyped in the browser";
  await editor.fill(replacement);
  await editor.press("Control+Enter");
  await expect(`button.block[data-text="${replacement}"]`);
  check(true, "the paragraph is rewritten by the engine");
  if (keep) await page.screenshot({ path: path.join(keep, "edited.png") });

  await page.getByRole("button", { name: "Undo" }).click();
  await expect(`button.block[data-text="${original}"]`);
  check(true, "undo brings the original back");
  await page.getByRole("button", { name: "Redo" }).click();
  await expect(`button.block[data-text="${replacement}"]`);

  // Moving: drag the paragraph across the page and check it is drawn, and
  // reported by the engine, where it was let go.
  const carried = `button.block[data-text="${replacement}"]`;
  const from = await boxOf(carried);
  const travel = { x: 34, y: 61 };
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(from.x + from.width / 2 + travel.x, from.y + from.height / 2 + travel.y, { steps: 12 });
  const lifted = await page.locator("img.carry-lift").boundingBox();
  check(Boolean(lifted), "the paragraph itself is drawn under the pointer while it is carried");
  await page.mouse.up();
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });
  const to = await boxOf(carried);
  // Lining up with a neighbour moves it by a few pixels either way.
  const slack = 12;
  check(
    Math.abs(to.x - from.x - travel.x) <= slack && Math.abs(to.y - from.y - travel.y) <= slack,
    `the paragraph is where it was dropped (moved ${Math.round(to.x - from.x)}, ${Math.round(to.y - from.y)} of ${travel.x}, ${travel.y})`,
  );
  if (keep) await page.screenshot({ path: path.join(keep, "moved.png") });
  await page.getByRole("button", { name: "Undo" }).click();
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });
  const back = await boxOf(carried);
  check(
    Math.abs(back.x - from.x) <= 1 && Math.abs(back.y - from.y) <= 1,
    `undo puts it back where it was (${Math.round(back.x - from.x)}, ${Math.round(back.y - from.y)} away)`,
  );
  await page.getByRole("button", { name: "Redo" }).click();
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });
  await boxOf(carried);

  // Formatting: bold the paragraph, and read it back off the engine by
  // opening the paragraph again: the button is lit by what the spans say.
  await page.locator(`button.block[data-text="${replacement}"]`).click();
  await editor.waitFor();
  const bold = page.getByRole("button", { name: /^Bold/ });
  await page.keyboard.press("Control+a");
  await bold.click();
  check((await bold.getAttribute("aria-pressed")) === "true", "the formatting button lights up");
  await editor.press("Control+Enter");
  await expect(`button.block[data-text="${replacement}"]`);
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });
  await page.locator(`button.block[data-text="${replacement}"]`).click();
  await editor.waitFor();
  await page.keyboard.press("Control+a");
  check(
    (await bold.getAttribute("aria-pressed")) === "true",
    "the paragraph reads back bold after being set bold",
  );
  await editor.press("Escape");
  if (keep) await page.screenshot({ path: path.join(keep, "bolded.png") });

  // Everything else a person can change about the type: the face, the size,
  // the colour and the tracking. Each is read back off the engine's own spans
  // by opening the paragraph again, so what is checked is what was written
  // into the document rather than what the browser was told to show.
  await page.locator(`button.block[data-text="${replacement}"]`).click();
  await editor.waitFor();
  await page.keyboard.press("Control+a");
  const face = page.getByLabel("Font", { exact: true });
  const options = await face.locator("option").allTextContents();
  check(
    options.some((name) => /Helvetica/i.test(name)) && options.some((name) => /Courier/i.test(name)),
    `the font list offers the standard faces (${options.slice(0, 6).join(", ")})`,
  );
  await face.selectOption("Courier");
  await page.keyboard.press("Control+a");
  await page.getByLabel("Font size", { exact: true }).selectOption("20");
  await page.keyboard.press("Control+a");
  // A colour input takes a value rather than a click on a native picker.
  // React listens for "input", not "change", and reads the value through its
  // own descriptor, so the native setter has to be the one called.
  await page.getByLabel("Text colour", { exact: true }).evaluate((input) => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set;
    setter?.call(input, "#cc0022");
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await page.keyboard.press("Control+a");
  const tracking = page.locator(".format-row", { hasText: "Letter spacing" });
  await tracking.getByTitle("More letter spacing").click();
  await editor.press("Control+Enter");
  await expect(`button.block[data-text="${replacement}"]`);
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });

  await page.locator(`button.block[data-text="${replacement}"]`).click();
  await editor.waitFor();
  const drawn = await page.evaluate(() => {
    const span = document.querySelector("div.editor-text span");
    if (!span) return null;
    const style = getComputedStyle(span);
    return {
      family: style.fontFamily,
      size: Number.parseFloat(style.fontSize),
      color: style.color,
      tracking: Number.parseFloat(style.letterSpacing),
    };
  });
  check(Boolean(drawn), "the paragraph reopens showing how the engine now draws it");
  check(/courier|mono/i.test(drawn?.family ?? ""), `the face was kept (${drawn?.family})`);
  check(
    (drawn?.size ?? 0) > 0 && (drawn?.size ?? 0) > 1.4 * (await page.evaluate(() => Number.parseFloat(getComputedStyle(document.body).fontSize))),
    `the size was kept (${drawn?.size}px drawn)`,
  );
  check(/rgb\(\s*20[0-9]/.test(drawn?.color ?? ""), `the colour was kept (${drawn?.color})`);
  check((drawn?.tracking ?? 0) > 0, `the letter spacing was kept (${drawn?.tracking}px)`);
  if (keep) await page.screenshot({ path: path.join(keep, "restyled.png") });
  await editor.press("Escape");

  // Formatting put on text that replaced the whole paragraph. Typing over a
  // select-all leaves text belonging to no run of the page's own, so there is
  // nothing to compare it against; until the comparison fell back to the run
  // it will be drawn like, the formatting was silently dropped.
  await page.locator(`button.block[data-text="${replacement}"]`).click();
  await editor.waitFor();
  const grown = "Wholly retyped";
  await editor.fill(grown);
  await page.keyboard.press("Control+a");
  await page.getByRole("button", { name: /^Italic/ }).click();
  await editor.press("Control+Enter");
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });
  await expect(`button.block[data-text="${grown}"]`);
  await page.locator(`button.block[data-text="${grown}"]`).click();
  await editor.waitFor();
  const slant = await page.evaluate(() => {
    const root = document.querySelector("div.editor-text");
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const node = walker.currentNode;
      if ((node.nodeValue ?? "").includes("retyped")) return getComputedStyle(node.parentElement).fontStyle;
    }
    return null;
  });
  check(slant === "italic", `text that replaced the whole paragraph keeps its formatting (${slant})`);
  await editor.press("Escape");
  await page.getByRole("button", { name: "Undo" }).click();
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });

  await page.getByRole("button", { name: "Undo" }).click();
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });

  // Letters the document's fonts do not have: a currency sign, Yoruba's dotted
  // letters and a stacked accent. A browser has no fonts the engine can read,
  // so these reach it through the site's own (`npm run fonts`); without them
  // the edit was refused as undrawable.
  const beyond = "Olúyẹdé paid ₦500 at Ọ̀dà";
  await page.locator(`button.block[data-text="${replacement}"]`).click();
  await editor.waitFor();
  await editor.fill(beyond);
  await editor.press("Control+Enter");
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });
  const refused = await page.locator(".editor-refusal").innerText().catch(() => "");
  check(!refused, `letters the document's fonts lack are accepted${refused ? `: ${refused}` : ""}`);
  if (!refused) {
    await expect(`button.block[data-text="${beyond}"]`);
    check(true, "and read back exactly as typed");
    if (keep) await page.screenshot({ path: path.join(keep, "beyond.png") });
    await page.getByRole("button", { name: "Undo" }).click();
    await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });
  } else {
    await editor.press("Escape");
  }

  await page.getByRole("button", { name: "Save", exact: true }).click();
  await page.waitForFunction(() => Array.isArray(window.__saved), null, { timeout: 30_000 });
  const saved = Uint8Array.from(await page.evaluate(() => window.__saved));
  const sampleBytes = await readFile(path.join(fixtures, "titan-sample.pdf"));
  check(new TextDecoder().decode(saved.subarray(0, 5)) === "%PDF-", "save writes a PDF");
  check(
    saved.length > sampleBytes.length && Buffer.from(saved.subarray(0, sampleBytes.length)).equals(sampleBytes),
    "the save is an incremental update of the original bytes",
  );
  if (keep) await writeFile(path.join(keep, "saved.pdf"), saved);

  // 2. A scanned receipt.
  console.log("scanned receipt");
  const { pdf: scanned, text: receiptText } = await makeScannedReceipt(context);
  if (keep) await writeFile(path.join(keep, "scanned-receipt.pdf"), scanned);
  const scratch = await mkdtemp(path.join(tmpdir(), "onepdf-"));
  const scannedPath = path.join(scratch, "scanned-receipt.pdf");
  await writeFile(scannedPath, scanned);
  await page.goto(`${origin}/?ocr-backend=${backend}`);
  await page.setInputFiles('input[type="file"]', scannedPath);
  await rm(scratch, { recursive: true, force: true });
  const recognise = page.getByRole("button", { name: /Recognise text/ });
  await recognise.waitFor({ timeout: 60_000 });
  check(true, "the scanned page is offered for recognition");
  const started = Date.now();
  await recognise.click();
  // Ten minutes: on the CPU of a busy two-core server, recognising one page
  // has taken more than five.
  await page.waitForFunction(
    () => /Recognised \d+ words|Recognition failed|No page/.test(document.querySelector(".status")?.textContent ?? ""),
    null,
    { timeout: 600_000 },
  );
  const status = await page.locator(".status").textContent();
  const seconds = ((Date.now() - started) / 1000).toFixed(1);
  check(/Recognised \d+ words/.test(status ?? ""), `recognition finished in ${seconds}s: ${status}`);

  await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });
  // The recognised words are paragraphs to edit once Edit text is chosen.
  const editText = page.getByRole("button", { name: "Edit text", exact: true });
  if ((await editText.count()) === 0) await page.getByRole("button", { name: "All tools" }).click();
  await page.getByRole("button", { name: "Edit text", exact: true }).click();
  await page.waitForSelector("button.block", { timeout: 30_000 });
  const read = await page.$$eval("button.block", (buttons) =>
    buttons.map((button) => (button.getAttribute("aria-label") ?? "").replace(/^(Edit|Locked): /, "")),
  );
  const readText = read.join(" ");
  const cer = characterErrorRate(normalize(receiptText), normalize(readText));
  console.log(`  ..  read: ${readText}`);
  check(cer <= 0.05, `what was read matches the receipt (character error rate ${(cer * 100).toFixed(1)}%)`);
  gap(
    readText.includes("₦"),
    "the naira sign is read as ₦",
    "PP-OCR's networks read it as N or # (scripts/evaluate-ocr.mjs shows no model ranks ₦); needs glyph verification",
  );
  if (keep) await page.screenshot({ path: path.join(keep, "recognised.png") });

  // 3. Edit a recognised word.
  const target = page.locator(`button.block[aria-label*="Grand"]`).first();
  if ((await target.count()) === 0) {
    check(false, "a recognised paragraph with 'Grand' exists to edit");
  } else {
    const label = (await target.getAttribute("aria-label")).slice("Edit: ".length);
    await target.click();
    await editor.waitFor();
    const edited = label.replace("Grand", "Final");
    await editor.fill(edited);
    await editor.press("Control+Enter");
    const outcome = await Promise.race([
      page.waitForSelector(`button.block[data-text="${edited}"]`, { timeout: 60_000 }).then(() => "rewritten"),
      page.waitForSelector(".editor-refusal", { timeout: 60_000 }).then(async (node) => `refused: ${await node.textContent()}`),
    ]);
    check(outcome === "rewritten", `a recognised word on the scan is retyped (${outcome})`);
    await page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });
    if (keep) await page.screenshot({ path: path.join(keep, "scan-edited.png") });
  }

  check(problems.length === 0, `no errors in the console${problems.length ? `: ${problems.join(" | ")}` : ""}`);
} finally {
  await browser.close();
  await server.close();
}

if (failures.length) {
  console.log(`\n${failures.length} check(s) failed`);
  process.exit(1);
}
console.log("\nall checks passed");

/**
 * A receipt printed by Chrome, drawn at 200 DPI, saved as a picture and
 * wrapped in a PDF with no text layer: a scan, without the scanner.
 */
async function makeScannedReceipt(context) {
  const lines = [
    "PalmPay Transaction Receipt",
    "Amount ₦500.00",
    "Recipient AYOKUNLE ALAYDE",
    "Reference 8141u883522",
    "Date 2026-09-16 20:41:51",
    "Status Successful",
    "Grand total ₦12,450.75",
  ];
  const html = `<!doctype html><meta charset="utf-8"><style>
    body { font-family: Arial, Helvetica, sans-serif; margin: 48px; color: #111; }
    h1 { font-size: 22px; margin: 0 0 24px; }
    p { font-size: 15px; margin: 0 0 14px; }
    .total { font-weight: 700; font-size: 18px; margin-top: 24px; }
  </style>
  <h1>${lines[0]}</h1>
  ${lines.slice(1, -1).map((line) => `<p>${line}</p>`).join("\n")}
  <p class="total">${lines.at(-1)}</p>`;
  const printer = await context.newPage();
  await printer.setContent(html);
  const printed = await printer.pdf({ format: "A5", printBackground: true });
  await printer.close();

  // Draw and wrap it with the engine itself, in a page of the app.
  const worker = await context.newPage();
  await worker.goto(origin);
  const scanned = await worker.evaluate(async (printedBytes) => {
    const { getEngine } = await import("/src/app/services.ts");
    const engine = getEngine();
    const id = await engine.openDocument(new Uint8Array(printedBytes), "pdf", null);
    const drawn = await engine.drawPage(id, 0, 200 / 72);
    await engine.closeDocument(id);
    const canvas = new OffscreenCanvas(drawn.width, drawn.height);
    canvas.getContext("2d").putImageData(new ImageData(new Uint8ClampedArray(drawn.pixels), drawn.width, drawn.height), 0, 0);
    // PNG, so the scan holds exactly what was drawn.
    const png = new Uint8Array(await (await canvas.convertToBlob({ type: "image/png" })).arrayBuffer());
    const result = await engine.imagesToPdfDocument([png], { dpi: 200, margin: 0, pageWidth: null, pageHeight: null });
    return Array.from(result.bytes);
  }, Array.from(printed));
  await worker.close();
  return { pdf: Uint8Array.from(scanned), text: lines.join(" ") };
}

function normalize(text) {
  return text.replace(/\s+/g, " ").trim();
}

/** Levenshtein distance over the reference's length. */
function characterErrorRate(reference, hypothesis) {
  const a = [...reference];
  const b = [...hypothesis];
  let previous = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const current = [i];
    for (let j = 1; j <= b.length; j++) {
      current[j] = Math.min(previous[j] + 1, current[j - 1] + 1, previous[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
    }
    previous = current;
  }
  return previous[b.length] / Math.max(1, a.length);
}
