// Every PDF tool on whatever PDFs it is given, checked only for what holds of
// any file: the tool does its work, what it makes opens, and nothing reports
// a problem along the way. try-tools.mjs checks what each tool makes from the
// files it knows; this is for the files people actually bring.
//
//   node scripts/try-any.mjs <a.pdf> <b.pdf> … [--only redact-pdf,merge-pdf] [--keep <dir>] [--browser webkit]
//
// Merge joins the first two files given; the rest of the tools run on each.
// `--browser webkit` drives Playwright's WebKit instead of Chrome: the engine
// every browser on an iPhone uses, Chrome for iOS included.

import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { chromium, webkit } from "playwright-core";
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
const only = option("--only")?.split(",").map((slug) => slug.trim());
const keep = option("--keep");
const files = args.filter((arg, index) => arg.endsWith(".pdf") && args[index - 1] !== "--keep").map((file) => path.resolve(file));
if (files.length === 0) throw new Error("usage: node scripts/try-any.mjs <a.pdf> [b.pdf …]");
if (keep) await mkdir(keep, { recursive: true });
const scratch = path.join(paths.webRoot, "node_modules", ".try-any");
await mkdir(scratch, { recursive: true });

const failures = [];
let label = "";
const check = (ok, message) => {
  console.log(ok ? `  ok   ${message}` : `  FAIL ${message}`);
  if (!ok) failures.push(`${label}: ${message}`);
  return ok;
};

const server = await createServer({ root: paths.webRoot, server: { port: 0, strictPort: false }, logLevel: "warn" });
await server.listen();
const origin = `http://localhost:${server.httpServer.address().port}`;
const browser =
  option("--browser") === "webkit"
    ? await webkit.launch({ headless: true })
    : await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome", headless: true });
const VIEWPORT = { width: 1280, height: 900 };
const context = await browser.newContext({ viewport: VIEWPORT, acceptDownloads: true });
// What the app writes comes out as downloads, where it can be read back.
await context.addInitScript(() => {
  delete window.showSaveFilePicker;
  delete window.showDirectoryPicker;
});

let page;
let made = [];
const problems = [];

/** Open a tool's page and choose `chosen` there; the editor opens on the tool. */
async function start(slug, chosen) {
  made = [];
  page = await context.newPage();
  page.on("console", (message) => message.type() === "error" && !expectedLog(message.text()) && problems.push(`${label}: ${message.text()}`));
  page.on("pageerror", (error) => problems.push(`${label}: ${error.message}`));
  page.on("download", async (download) => {
    made.push({ name: download.suggestedFilename(), bytes: await readFile(await download.path()) });
  });
  await page.goto(`${origin}/${slug}`);
  await page.waitForSelector(".landing .dropzone button");
  const chooser = page.waitForEvent("filechooser");
  await page.locator(".dropzone button").click();
  await (await chooser).setFiles(chosen);
  await page.waitForSelector(".workspace", { timeout: 120_000 });
  await settled();
  await clean("opening it");
}

const settled = async () => {
  await page.waitForFunction(() => !document.querySelector(".status-busy"), null, { timeout: 300_000 });
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 120_000 });
};

/** What the app is saying is wrong, if anything: a message, or a field's complaint. */
const reported = async () => {
  for (const selector of [".status-error .status-text", ".field-error"]) {
    const shown = page.locator(selector);
    for (let at = 0; at < (await shown.count()); at++) {
      if (await shown.nth(at).isVisible()) return (await shown.nth(at).textContent())?.trim() || selector;
    }
  }
  return null;
};
const clean = async (step) => {
  const problem = await reported();
  check(!problem, `no problem ${step}${problem ? `: “${problem}”` : ""}`);
};

async function handedOver(before, count = 1, timeout = 180_000) {
  const until = Date.now() + timeout;
  while (Date.now() < until) {
    if (made.length >= before + count) {
      await page.waitForTimeout(300);
      return made.slice(before);
    }
    const problem = await reported();
    if (problem) throw new Error(`the app said: ${problem}`);
    await page.waitForTimeout(200);
  }
  throw new Error(`waited ${timeout / 1000} s for ${count} file(s), got ${made.length - before}`);
}

async function save() {
  const before = made.length;
  await page.keyboard.press("Control+s");
  const [saved] = await handedOver(before);
  check(saved.bytes.subarray(0, 5).toString() === "%PDF-", `saved (${saved.name}, ${(saved.bytes.length / 1024).toFixed(0)} KB)`);
  if (keep) await writeFile(path.join(keep, `${label.replace(/[^\w.-]+/g, " ")} - ${saved.name}`), saved.bytes);
  return saved.bytes;
}

/** What a PDF holds, read by a fresh engine document. */
const inspect = (bytes, password = null) =>
  page.evaluate(
    async ([data, secret]) => {
      const { getEngine } = await import("/src/app/services.ts");
      const engine = getEngine();
      let id;
      try {
        id = await engine.openDocument(new Uint8Array(data), "pdf", secret);
      } catch (error) {
        return { error: String(error?.message ?? error) };
      }
      try {
        const count = await engine.pdfCanvasPageCount(id);
        const pages = [];
        for (let index = 0; index < count; index++) {
          const one = await engine.pdfCanvasPage(id, index);
          pages.push({ rotate: one.rotate, text: one.text, kinds: one.elements.map((element) => element.annotationKind ?? element.kind) });
        }
        const fields = await engine.pdfFormFields(id).catch(() => []);
        const signatures = await engine.verifyPdfDocumentSignatures(new Uint8Array(data), secret).catch(() => []);
        return { count, pages, fields, signatures };
      } finally {
        await engine.closeDocument(id);
      }
    },
    [[...bytes], password],
  );
const opens = (info, what) => check(!info.error && info.count > 0, `${what} opens (${info.error ?? `${info.count} pages`})`);
const squash = (text) => text.replace(/\s+/g, " ");
const allText = (info) => squash(info.pages.map((one) => one.text).join(" "));

async function arm(name) {
  const button = page.locator(".side").getByRole("button", { name, exact: true });
  if ((await button.count()) === 0) await page.getByRole("button", { name: "All tools" }).first().click();
  if ((await button.getAttribute("aria-pressed")) !== "true") await button.click();
  await page.waitForTimeout(150);
}

async function drag(from, to, steps = 10) {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(to.x, to.y, { steps });
  await page.mouse.up();
}

/** A paragraph of words on the visible page, wide enough to mark. */
async function lineOnPage() {
  await arm("Edit text");
  await page.waitForSelector(".page .block", { timeout: 30_000 });
  const blocks = await page.locator(".page .block").evaluateAll((all) =>
    all.map((block) => {
      const box = block.getBoundingClientRect();
      return { text: block.dataset.text ?? "", x: box.x, y: box.y, width: box.width, height: box.height };
    }),
  );
  const found = blocks
    .filter((block) => block.y > 0 && block.y + block.height < VIEWPORT.height && /[A-Za-z]{3}/.test(block.text))
    .sort((a, b) => b.width - a.width)
    .find((block) => block.width > 60 && block.height < 40);
  if (!found) throw new Error("no line of words on screen");
  return found;
}

async function onSheet(fx, fy) {
  const sheet = await page.locator(".page").boundingBox();
  const top = Math.max(sheet.y, 0);
  const bottom = Math.min(sheet.y + sheet.height, VIEWPORT.height);
  return { x: sheet.x + sheet.width * fx, y: top + (bottom - top) * fy };
}

/** A small picture to place: a PNG drawn in the page. */
async function picture() {
  const at = path.join(scratch, "picture.png");
  const data = await page.evaluate(async () => {
    const canvas = new OffscreenCanvas(200, 100);
    const context = canvas.getContext("2d");
    context.fillStyle = "#2458d6";
    context.fillRect(0, 0, 200, 100);
    const blob = await canvas.convertToBlob({ type: "image/png" });
    return [...new Uint8Array(await blob.arrayBuffer())];
  });
  await writeFile(at, Buffer.from(data));
  return at;
}

const choice = (name) => page.locator(".option").filter({ has: page.locator(".option-label", { hasText: new RegExp(`^${name}$`) }) });

// ---------------------------------------------------------------------------

/** The tools, each run on one file. `info` is what the file held as given. */
const tools = {
  "edit-pdf": async (file, info) => {
    await start("edit-pdf", file);
    const line = await lineOnPage();
    await page.mouse.click(line.x + 4, line.y + line.height / 2);
    await page.waitForSelector(".editor-text", { timeout: 20_000 });
    await page.keyboard.press("End");
    await page.keyboard.type(" EDITED");
    await page.getByRole("button", { name: "Done", exact: true }).click();
    await settled();
    await clean("editing a paragraph");
    const saved = await inspect(await save());
    opens(saved, "the edited file");
    check(allText(saved).includes("EDITED"), "with the edit in it");
  },

  "pdf-to-word": async (file) => convert(file, "pdf-to-word", "Word", ".docx"),
  "pdf-to-excel": async (file) => convert(file, "pdf-to-excel", "Excel", ".xlsx"),
  "pdf-to-powerpoint": async (file) => convert(file, "pdf-to-powerpoint", "PowerPoint", ".pptx"),
  "pdf-to-text": async (file) => convert(file, "pdf-to-text", "Text", ".txt"),

  "pdf-to-jpg": async (file, info) => {
    await start("pdf-to-jpg", file);
    const before = made.length;
    await page.getByRole("button", { name: /^Save (the picture|\d+ pictures)/ }).click();
    const out = await handedOver(before, info.count);
    check(out.length === info.count && out.every((one) => one.bytes[0] === 0xff && one.bytes[1] === 0xd8), `a JPEG of every page (${out.length})`);
  },

  "pdf-to-png": async (file, info) => {
    await start("pdf-to-png", file);
    const before = made.length;
    await page.getByRole("button", { name: /^Save (the picture|\d+ pictures)/ }).click();
    const out = await handedOver(before, info.count);
    check(out.length === info.count && out.every((one) => one.bytes.subarray(1, 4).toString() === "PNG"), `a PNG of every page (${out.length})`);
  },

  "add-text-to-pdf": async (file) => {
    await start("add-text-to-pdf", file);
    await drag(await onSheet(0.15, 0.9), await onSheet(0.6, 0.95));
    await page.waitForSelector(".control.waiting", { timeout: 10_000 });
    await page.keyboard.type("Added by the sweep");
    await page.getByRole("button", { name: "Place it" }).click();
    await settled();
    await clean("placing the words");
    const saved = await inspect(await save());
    opens(saved, "the saved file");
    check(allText(saved).includes("Added by the sweep"), "with the new words in it");
  },

  "annotate-pdf": async (file) => {
    await start("annotate-pdf", file);
    const line = await lineOnPage();
    await arm("Highlight");
    const middle = line.y + Math.min(line.height, 22) / 2;
    await drag({ x: line.x + 2, y: middle }, { x: line.x + line.width - 2, y: middle }, 8);
    await settled();
    await clean("highlighting");
    const saved = await inspect(await save());
    opens(saved, "the saved file");
    check(saved.pages.some((one) => one.kinds.includes("Highlight")), "with the highlight in it");
  },

  "add-image-to-pdf": async (file) => {
    await start("add-image-to-pdf", file);
    const png = await picture();
    const chooser = page.waitForEvent("filechooser");
    await drag(await onSheet(0.55, 0.15), await onSheet(0.85, 0.3));
    await (await chooser).setFiles(png);
    await settled();
    await clean("placing the picture");
    opens(await inspect(await save()), "the saved file");
  },

  "fill-pdf-form": async (file, info) => {
    await start("fill-pdf-form", file);
    const fields = page.locator(".form-field input.field");
    await page.waitForTimeout(1500);
    if ((await fields.count()) === 0) {
      check(info.fields.length === 0 || info.fields.every((field) => field.kind !== "text"), "no text fields to fill, and none it should have listed");
      await clean("with no form");
      return;
    }
    await fields.first().fill("Filled by the sweep");
    await fields.first().blur();
    await settled();
    await page.waitForTimeout(300);
    await clean("filling a field");
    const saved = await inspect(await save());
    opens(saved, "the saved form");
    check(saved.fields.some((field) => field.value?.text === "Filled by the sweep"), "with the typed words in its field");
  },

  "sign-pdf": async (file) => {
    await start("sign-pdf", file);
    const create = page.locator("form", { hasText: "New certificate" });
    await create.locator("input[name=name]").fill("Sweep Signer");
    await create.locator("input[name=passphrase]").fill("sign-test-1");
    const before = made.length;
    await create.getByRole("button", { name: "Create and download" }).click();
    await handedOver(before);
    await page.getByRole("button", { name: "Sign", exact: true }).click();
    await page.waitForSelector(".signatures li", { timeout: 60_000 });
    await settled();
    await clean("signing");
    const saved = await inspect(await save());
    opens(saved, "the signed file");
    check(saved.signatures.some((one) => one.digestMatches && one.signatureValid), `with a valid signature (${saved.signatures.length})`);
  },

  "redact-pdf": async (file) => {
    await start("redact-pdf", file);
    const line = await lineOnPage();
    const gone = squash(line.text).trim().split(" ").find((word) => /^[A-Za-z]{4,}$/.test(word));
    await arm("Redact");
    await drag({ x: line.x - 3, y: line.y - 3 }, { x: line.x + line.width + 3, y: line.y + line.height + 3 }, 6);
    await page.waitForTimeout(300);
    await page.getByRole("button", { name: /^Apply 1 redaction/ }).first().click();
    await page.waitForFunction(() => /Removed|could|refus|not/i.test(document.querySelector(".status")?.textContent ?? ""), null, { timeout: 120_000 });
    await settled();
    await clean("redacting");
    const status = await page.locator(".status").textContent();
    check(/Removed/.test(status ?? ""), `the app reports: ${status}`);
    const saved = await inspect(await save());
    opens(saved, "the redacted file");
    check(!saved.pages[0].text.includes(line.text.trim().slice(0, 30)), `the redacted line is gone (“${line.text.trim().slice(0, 30)}”, e.g. “${gone}”)`);
  },

  "watermark-pdf": async (file, info) => {
    await start("watermark-pdf", file);
    await page.getByLabel("Words").fill("SWEEPMARK");
    await page.getByRole("button", { name: /^Put it on/ }).click();
    await page.waitForSelector(".done-card", { timeout: 120_000 });
    await settled();
    await clean("watermarking");
    const saved = await inspect(await save());
    opens(saved, "the watermarked file");
    check(saved.pages.filter((one) => one.text.includes("SWEEPMARK")).length === info.count, "every page carries it");
  },

  "add-page-numbers-to-pdf": async (file, info) => {
    await start("add-page-numbers-to-pdf", file);
    await choice("Page 1").click();
    await page.getByRole("button", { name: /^Number / }).click();
    await page.waitForSelector(".done-card", { timeout: 120_000 });
    await settled();
    await clean("numbering");
    const saved = await inspect(await save());
    opens(saved, "the numbered file");
    check(saved.pages.filter((one, index) => one.text.includes(`Page ${index + 1}`)).length === info.count, "each page says its number");
  },

  "split-pdf": async (file) => {
    await start("split-pdf", file);
    await page.getByRole("textbox", { name: "Pages" }).fill("1");
    const before = made.length;
    await page.getByRole("button", { name: /^Save 1 page as a file/ }).click();
    const [part] = await handedOver(before);
    const info = await inspect(part.bytes);
    opens(info, "page 1 as a file");
    check(info.count === 1, `of one page (${info.count})`);
  },

  "extract-pdf-pages": async (file, info) => {
    await start("extract-pdf-pages", file);
    const wanted = info.count > 1 ? "1, 2" : "1";
    await page.getByRole("textbox", { name: "Pages" }).fill(wanted);
    const before = made.length;
    await page.getByRole("button", { name: /^Save \d+ pages? as a file/ }).click();
    const [part] = await handedOver(before);
    opens(await inspect(part.bytes), `pages ${wanted} as a file`);
  },

  "compress-pdf": async (file) => {
    await start("compress-pdf", file);
    await page.getByRole("button", { name: "Compress", exact: true }).click();
    await page.waitForSelector(".done-card", { timeout: 300_000 });
    await settled();
    await clean("compressing");
    opens(await inspect(await save()), "the compressed file");
  },

  "rotate-pdf": async (file) => {
    await start("rotate-pdf", file);
    await page.getByRole("button", { name: "Rotate right" }).click();
    await settled();
    await clean("rotating");
    const saved = await inspect(await save());
    opens(saved, "the rotated file");
    check(saved.pages[0].rotate % 360 !== 0, `its first page is turned (${saved.pages[0].rotate}°)`);
  },

  "delete-pdf-pages": async (file, info) => {
    if (info.count < 2) return check(true, "one page: nothing to delete");
    await start("delete-pdf-pages", file);
    await page.getByRole("button", { name: "Delete page" }).click();
    await settled();
    await clean("deleting a page");
    const saved = await inspect(await save());
    opens(saved, "the shorter file");
    check(saved.count === info.count - 1, `a page fewer (${info.count} → ${saved.count})`);
  },

  "organize-pdf": async (file, info) => {
    if (info.count < 2) return check(true, "one page: nothing to reorder");
    await start("organize-pdf", file);
    await page.getByRole("button", { name: "Move later" }).click();
    await settled();
    await clean("moving a page");
    const saved = await inspect(await save());
    opens(saved, "the reordered file");
    check(saved.count === info.count, "with every page still in it");
  },

  "protect-pdf": async (file) => {
    await start("protect-pdf", file);
    const secrets = page.locator("input[type=password]");
    await secrets.nth(0).fill("open-sesame");
    await secrets.nth(1).fill("open-sesame");
    await page.getByRole("button", { name: "Set the password" }).click();
    await page.waitForFunction(() => /Password set|could|not/i.test(document.querySelector(".status")?.textContent ?? ""), null, { timeout: 60_000 });
    await settled();
    await clean("protecting");
    const saved = await save();
    check(Boolean((await inspect(saved)).error), "without the password it does not open");
    opens(await inspect(saved, "open-sesame"), "with it, it");
    await writeFile(path.join(scratch, "protected.pdf"), saved);
  },

  "unlock-pdf": async () => {
    made = [];
    page = await context.newPage();
    page.on("pageerror", (error) => problems.push(`${label}: ${error.message}`));
    page.on("download", async (download) => made.push({ name: download.suggestedFilename(), bytes: await readFile(await download.path()) }));
    await page.goto(`${origin}/unlock-pdf`);
    const chooser = page.waitForEvent("filechooser");
    await page.locator(".dropzone button").click();
    await (await chooser).setFiles(path.join(scratch, "protected.pdf"));
    await page.waitForSelector("#password-form", { timeout: 30_000 });
    await page.locator("#password-form input[name=password]").fill("open-sesame");
    await page.getByRole("button", { name: "Open", exact: true }).click();
    await page.waitForSelector(".workspace", { timeout: 60_000 });
    await settled();
    await page.getByRole("button", { name: "Remove the password" }).click();
    await page.waitForFunction(() => /Password removed|could|not/i.test(document.querySelector(".status")?.textContent ?? ""), null, { timeout: 60_000 });
    await settled();
    await clean("unlocking");
    opens(await inspect(await save()), "the unlocked file, with no password,");
  },

  "ocr-after-an-edit": async (file) => {
    // A page drawn as a picture, made into a PDF: a scan. It is drawn on
    // before recognising it, which once stopped recognition with an error.
    const scanned = path.join(scratch, "scanned.pdf");
    const blank = await context.newPage();
    await blank.goto(`${origin}/`);
    const bytes = await blank.evaluate(async (data) => {
      const { getEngine } = await import("/src/app/services.ts");
      const engine = getEngine();
      const shot = await engine.renderPdfPageJpeg(new Uint8Array(data), 0, 2.5, 90);
      const pdf = await engine.imagesToPdfDocument([shot], { dpi: 180, margin: 0, pageWidth: null, pageHeight: null });
      return [...pdf.bytes];
    }, [...(await readFile(file))]);
    await blank.close();
    await writeFile(scanned, Buffer.from(bytes));
    await start("ocr-pdf", scanned);
    await page.getByRole("button", { name: "All tools" }).first().click().catch(() => {});
    // A scan's tools wait for Recognise text (Workspace's `scanLocked`): pressed
    // and cancelled, they can be used, which is how a scan gets drawn on first.
    await page.getByRole("button", { name: /^Recognise text/ }).first().click();
    await page.getByRole("button", { name: "Cancel" }).click();
    await page.waitForFunction(() => !/Loading OCR|Starting OCR|Recognising/.test(document.querySelector(".status")?.textContent ?? ""));
    await arm("Freehand");
    await drag(await onSheet(0.1, 0.9), await onSheet(0.5, 0.95), 12);
    await settled();
    await page.getByRole("button", { name: "All tools" }).first().click();
    await clean("after the edit, before recognising");
    await page.getByRole("button", { name: /^Recognise text/ }).first().click();
    await page.waitForFunction(() => /Recognised|No page|could|not/i.test(document.querySelector(".status")?.textContent ?? ""), null, { timeout: 600_000 });
    const said = await page.locator(".status").textContent();
    check(/Recognised \d+ words/.test(said ?? ""), `recognition reports: ${said}`);
    await settled();
    await clean("recognising");
    const saved = await inspect(await save());
    opens(saved, "the recognised file");
    // As many letters as the page had, near enough; a short page has few.
    const had = (await inspect(await readFile(file))).pages[0].text.replace(/\s/g, "").length;
    const read = allText(saved).replace(/\s/g, "").length;
    check(read >= Math.min(100, had * 0.5), `with the recognised words in it (${read} of ${had} letters)`);
    // A freehand line is drawn into the page, as a path, not added as a note.
    check(saved.pages[0].kinds.includes("vectorPath"), "and the drawing made before it kept");
  },
};

/** Convert to another format and check a file of it came out. */
async function convert(file, slug, format, extension) {
  await start(slug, file);
  const before = made.length;
  await page.getByRole("button", { name: `Convert to ${format}` }).click();
  const [out] = await handedOver(before);
  // Any size: a one-line PDF makes a fifteen-byte text file, and that is right.
  check(out.name.endsWith(extension) && out.bytes.length > 0, `a ${extension} came out (${out.name}, ${out.bytes.length} bytes)`);
  await clean("converting");
}

async function merge(first, second, a, b) {
  await start("merge-pdf", [first, second]);
  await page.waitForSelector(".merge-list li:nth-child(2)", { timeout: 60_000 });
  await page.getByRole("button", { name: /^Merge 2 files/ }).click();
  await page.waitForSelector(".done-card", { timeout: 120_000 });
  await settled();
  await clean("merging");
  const saved = await inspect(await save());
  opens(saved, "the merged file");
  check(saved.count === a.count + b.count, `with every page of both (${a.count} + ${b.count} = ${saved.count})`);
}

try {
  const scout = await context.newPage();
  await scout.goto(`${origin}/`);
  page = scout;
  const facts = [];
  for (const file of files) facts.push(await inspect(await readFile(file)));
  await scout.close();
  for (const [index, file] of files.entries()) {
    console.log(`\n${path.basename(file)}: ${facts[index].error ?? `${facts[index].count} pages, ${facts[index].fields.length} form fields`}`);
  }
  const run = async (name, step) => {
    label = name;
    console.log(`\n${name}`);
    try {
      await step();
      // A tool with nothing to do on this file returns before opening a page.
      if (page && !page.isClosed()) await clean("at the end");
    } catch (error) {
      check(false, error.message.split("\n")[0]);
      if (keep) await page?.screenshot({ path: path.join(keep, `${name.replace(/[^\w.-]+/g, " ")} - failed.png`) }).catch(() => {});
    } finally {
      await page?.close().catch(() => {});
    }
  };
  for (const [index, file] of files.entries()) {
    for (const [slug, step] of Object.entries(tools)) {
      if (only && !only.includes(slug)) continue;
      if (slug === "ocr-after-an-edit" && index > 0) continue;
      await run(`${path.basename(file)} · ${slug}`, () => step(file, facts[index]));
    }
  }
  if (files.length > 1 && (!only || only.includes("merge-pdf"))) {
    await run(`merge ${path.basename(files[0])} + ${path.basename(files[1])}`, () => merge(files[0], files[1], facts[0], facts[1]));
  }
} finally {
  await browser.close();
  await server.close();
}

label = "console";
check(problems.length === 0, `no errors in the console${problems.length ? `:\n    ${problems.join("\n    ")}` : ""}`);
console.log(failures.length ? `\n${failures.length} failed:\n  ${failures.join("\n  ")}` : "\nevery tool passed on every file");
process.exit(failures.length ? 1 : 0);
