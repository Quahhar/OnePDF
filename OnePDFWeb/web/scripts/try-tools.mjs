// Every tool on the site, run on real files in real Chrome, each result read
// back out of the file the app wrote rather than off the screen.
//
//   node scripts/try-tools.mjs [--origin http://127.0.0.1:5173] [--only merge-pdf,protect-pdf]
//                              [--files <dir>] [--headed] [--keep <dir>]
//
// Each tool starts where a visitor does: on its own page (`/merge-pdf`), with
// "Choose…" and a real file. The files are in `OnePDFWeb/test-files`: real
// documents, a Word, an Excel and a PowerPoint file, pictures, text and a
// fillable form (its README says where each came from). A scanned page is made
// here, by drawing a page of the proposal as a picture and making a PDF of it.
//
// Edit PDF is left out: `test:browser` and `test:marks` drive it in depth.
//
// `--origin` drives a server already running (`npm run dev`); without it one
// is started on a spare port. `--keep <dir>` writes every file the app made,
// and a screenshot of each tool, there.

import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import zlib from "node:zlib";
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
const only = option("--only")?.split(",").map((slug) => slug.trim());
const filesDir = path.resolve(option("--files") ?? path.join(paths.workspaceRoot, "test-files"));
if (keep) await mkdir(keep, { recursive: true });

const file = (name) => path.join(filesDir, name);
const scratch = path.join(paths.webRoot, "node_modules", ".try-tools");
await mkdir(scratch, { recursive: true });

// ---------------------------------------------------------------------------
// Results

const failures = [];
let tool = "";
const check = (ok, message) => {
  console.log(ok ? `  ok   ${message}` : `  FAIL ${message}`);
  if (!ok) failures.push(`${tool}: ${message}`);
  return ok;
};

// ---------------------------------------------------------------------------
// Reading what was made

/** The files in a zip package (.docx, .xlsx, .pptx), by name. */
function unzip(buffer) {
  const end = buffer.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  if (end < 0) throw new Error("not a zip package");
  const count = buffer.readUInt16LE(end + 10);
  let at = buffer.readUInt32LE(end + 16);
  const entries = new Map();
  for (let index = 0; index < count; index++) {
    const method = buffer.readUInt16LE(at + 10);
    const size = buffer.readUInt32LE(at + 20);
    const nameLength = buffer.readUInt16LE(at + 28);
    const extra = buffer.readUInt16LE(at + 30);
    const comment = buffer.readUInt16LE(at + 32);
    const local = buffer.readUInt32LE(at + 42);
    const name = buffer.toString("utf8", at + 46, at + 46 + nameLength);
    const start = local + 30 + buffer.readUInt16LE(local + 26) + buffer.readUInt16LE(local + 28);
    const raw = buffer.subarray(start, start + size);
    entries.set(name, method === 0 ? raw : zlib.inflateRawSync(raw));
    at += 46 + nameLength + extra + comment;
  }
  return entries;
}

/** The words in a package's XML parts whose names match. */
function packageText(buffer, part) {
  const entries = unzip(buffer);
  return [...entries]
    .filter(([name]) => part.test(name))
    .map(([, data]) => data.toString("utf8").replace(/<[^>]+>/g, " "))
    .join(" ")
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&apos;/g, "'")
    .replace(/&quot;/g, '"')
    .replace(/\s+/g, " ");
}

const squash = (text) => text.replace(/\s+/g, " ");
const isJpeg = (bytes) => bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff;
const isPng = (bytes) => bytes.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]));
const isPdf = (bytes) => bytes.subarray(0, 5).toString("latin1") === "%PDF-";

// ---------------------------------------------------------------------------
// The browser

const server = option("--origin")
  ? null
  : await createServer({ root: paths.webRoot, server: { port: 0, strictPort: false }, logLevel: "warn" });
if (server) await server.listen();
const origin = option("--origin") ?? `http://localhost:${server.httpServer.address().port}`;
console.log(`driving ${origin}, files from ${filesDir}`);

const browser = await chromium.launch(
  process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH, headless: !headed } : { channel: "chrome", headless: !headed },
);
const VIEWPORT = { width: 1366, height: 900 };
const context = await browser.newContext({ viewport: VIEWPORT, deviceScaleFactor: 1, acceptDownloads: true });

/** Every file the app handed over during the current tool: saved, downloaded or written to a folder. */
let made = [];
await context.exposeBinding("__onepdfKeep", (_, name, base64) => {
  made.push({ name, bytes: Buffer.from(base64, "base64") });
});
// Saving and folder writes go through the file system API: stand in for the
// pickers, and hand every byte written back here.
await context.addInitScript(() => {
  const base64 = async (blob) => {
    const bytes = new Uint8Array(await blob.arrayBuffer());
    let text = "";
    for (let at = 0; at < bytes.length; at += 0x8000) text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
    return btoa(text);
  };
  const sink = (name) => ({
    name,
    async createWritable() {
      const parts = [];
      return {
        async write(data) {
          parts.push(data);
        },
        async close() {
          await window.__onepdfKeep(name, await base64(new Blob(parts)));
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

let page;
const problems = [];

/** Open a tool's page, choose `files` there, and wait for the editor to show the result. */
async function start(slug, files) {
  made = [];
  page = await context.newPage();
  page.on("console", (message) => message.type() === "error" && !expectedLog(message.text()) && problems.push(`${tool}: ${message.text()}`));
  page.on("pageerror", (error) => problems.push(`${tool}: ${error.message}`));
  page.on("download", async (download) => {
    made.push({ name: download.suggestedFilename(), bytes: await readFile(await download.path()) });
  });
  await page.goto(`${origin}/${slug}`);
  await page.waitForSelector(".landing .dropzone button");
  const chooser = page.waitForEvent("filechooser");
  await page.locator(".dropzone button").click();
  await (await chooser).setFiles(files);
  await page.waitForSelector(".workspace", { timeout: 120_000 });
  await settled();
}

/** No job running, and the page drawn as the document now is. */
const settled = async () => {
  await page.waitForFunction(() => !document.querySelector(".status-busy"), null, { timeout: 180_000 });
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 120_000 });
};

/** A problem the app reported, if one is showing. */
const reported = async () => {
  const error = page.locator(".status-error .status-text");
  return (await error.count()) > 0 ? await error.first().textContent() : null;
};

/** Wait for `count` more files than `before`, or for the app to report a problem. */
async function handedOver(before, count = 1, timeout = 120_000) {
  const until = Date.now() + timeout;
  while (Date.now() < until) {
    if (made.length >= before + count) {
      await page.waitForTimeout(200);
      return made.slice(before);
    }
    const problem = await reported();
    if (problem) throw new Error(`the app said: ${problem}`);
    await page.waitForTimeout(200);
  }
  throw new Error(`waited ${timeout / 1000} s for ${count} file${count === 1 ? "" : "s"}, got ${made.length - before}`);
}

/** Save the open file (Ctrl+S) and return the bytes written. */
async function save() {
  const before = made.length;
  await page.locator(".canvas").click({ position: { x: 5, y: 5 } }).catch(() => {});
  await page.keyboard.press("Control+s");
  const [saved] = await handedOver(before);
  check(isPdf(saved.bytes), `saved as a PDF (${saved.name}, ${(saved.bytes.length / 1024).toFixed(0)} KB)`);
  await keepFiles([{ name: `saved - ${saved.name}`, bytes: saved.bytes }]);
  return saved.bytes;
}

/**
 * A whole-file tool opens the file to be read, not edited: no paragraph on the
 * page offers itself for editing until Edit text is chosen.
 */
async function onlyReading() {
  const gesture = await page.locator(".page").getAttribute("data-gesture");
  const editable = await page.locator(".page .block").count();
  check(gesture === "read" && editable === 0, `the page is only being read, not edited (${gesture}, ${editable} editable paragraphs)`);
}

/** A Convert, Merge… choice button by its label. */
const choice = (label) => page.locator(".option").filter({ has: page.locator(".option-label", { hasText: new RegExp(`^${label}$`) }) });

/** What a PDF holds, read by a fresh engine document: pages, their words and objects, form fields, signatures. */
const inspect = (bytes, password = null) =>
  page.evaluate(
    async ([data, secret]) => {
      const { getEngine } = await import("/src/app/services.ts");
      const engine = getEngine();
      const source = new Uint8Array(data);
      let id;
      try {
        id = await engine.openDocument(source, "pdf", secret);
      } catch (error) {
        return { error: String(error?.message ?? error) };
      }
      try {
        const count = await engine.pdfCanvasPageCount(id);
        const pages = [];
        for (let index = 0; index < count; index++) {
          const one = await engine.pdfCanvasPage(id, index);
          pages.push({
            width: one.width,
            height: one.height,
            rotate: one.rotate,
            needsOcr: one.needsOcr,
            text: one.text,
            elements: one.elements.map((element) => ({ kind: element.kind, annotationKind: element.annotationKind ?? null })),
          });
        }
        const fields = await engine.pdfFormFields(id).catch(() => []);
        const signatures = await engine.verifyPdfDocumentSignatures(source, secret).catch(() => []);
        const security = await engine.pdfSecurityInfo(source, secret).catch(() => null);
        return {
          count,
          pages,
          fields: fields.map((field) => ({ name: field.name, kind: field.kind, text: field.value.text ?? null })),
          signatures: signatures.map((signature) => ({ digest: signature.digestMatches, valid: signature.signatureValid })),
          encrypted: security?.encrypted ?? null,
        };
      } finally {
        await engine.closeDocument(id);
      }
    },
    [[...bytes], password],
  );

const allText = (info) => squash(info.pages.map((one) => one.text).join(" "));

/**
 * A line of words on the page, in screen pixels, read from the paragraphs the
 * page offers for editing: a mark follows words, so a drag over blank paper
 * would mark nothing and fail for the wrong reason.
 */
async function lineOnPage(wanted) {
  await arm("Edit text");
  await page.waitForSelector(".page .block", { timeout: 30_000 });
  const blocks = await page.locator(".page .block").evaluateAll((all) =>
    all.map((block) => {
      const box = block.getBoundingClientRect();
      return { text: block.dataset.text ?? "", x: box.x, y: box.y, width: box.width, height: box.height };
    }),
  );
  const fits = blocks.filter((block) => block.y > 0 && block.y + block.height < VIEWPORT.height);
  const found = fits.find((block) => (wanted ? block.text.includes(wanted) : block.width > 150 && block.height < 40));
  if (!found) throw new Error(`no line on screen ${wanted ? `with “${wanted}”` : "wide enough to mark"}`);
  return found;
}

/** Arm a tool from the side panel: on its family's page, or from the tools list. */
async function arm(name) {
  const button = page.getByRole("button", { name, exact: true });
  if ((await button.count()) === 0) await page.getByRole("button", { name: "All tools" }).click();
  if ((await button.getAttribute("aria-pressed")) !== "true") await button.click();
  await page.waitForTimeout(100);
}

async function drag(from, to, steps = 10) {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(to.x, to.y, { steps });
  await page.mouse.up();
}

/** A spot on the visible part of the sheet, as fractions of its width and of the window. */
async function onSheet(fx, fy) {
  const sheet = await page.locator(".page").boundingBox();
  const top = Math.max(sheet.y, 0);
  const bottom = Math.min(sheet.y + sheet.height, VIEWPORT.height);
  return { x: sheet.x + sheet.width * fx, y: top + (bottom - top) * fy };
}

async function shot(name) {
  if (keep) await page.screenshot({ path: path.join(keep, `${name}.png`) });
}

async function keepFiles(files) {
  if (!keep) return;
  for (const one of files) await writeFile(path.join(keep, `${tool} - ${one.name}`), one.bytes);
}

// ---------------------------------------------------------------------------
// The tools, in the order the site lists them

const proposal = file("research-proposal.pdf");
const cv = file("cv-okoh.pdf");
const designed = file("cv-designed.pdf");

/** A package's words, read in Node, to compare a conversion with. */
const docxText = async (name) => packageText(await readFile(file(name)), /^word\/document\.xml$/);

const tools = {
  "pdf-to-word": async () => {
    await start("pdf-to-word", proposal);
    await onlyReading();
    check((await choice("Word").getAttribute("aria-pressed")) === "true", "Convert opens with Word chosen");
    const before = made.length;
    await page.getByRole("button", { name: "Convert to Word" }).click();
    const [docx] = await handedOver(before);
    await keepFiles([docx]);
    check(docx.name.endsWith(".docx"), `a .docx came out (${docx.name})`);
    const words = packageText(docx.bytes, /^word\/document\.xml$/);
    check(words.includes("Background to the Study"), "it holds the proposal's headings");
    check(words.includes("Uses and Gratifications Theory"), "and its paragraphs");
  },

  "pdf-to-excel": async () => {
    await start("pdf-to-excel", cv);
    check((await choice("Excel").getAttribute("aria-pressed")) === "true", "Convert opens with Excel chosen");
    const before = made.length;
    await page.getByRole("button", { name: "Convert to Excel" }).click();
    const [xlsx] = await handedOver(before);
    await keepFiles([xlsx]);
    check(xlsx.name.endsWith(".xlsx"), `a .xlsx came out (${xlsx.name})`);
    const words = packageText(xlsx.bytes, /^xl\/(sharedStrings|worksheets\/sheet\d+)\.xml$/);
    check(/WORK EXPERIENCE/i.test(words) && /Waitress/.test(words), "its cells hold the CV's words");
  },

  "pdf-to-powerpoint": async () => {
    await start("pdf-to-powerpoint", designed);
    check((await choice("PowerPoint").getAttribute("aria-pressed")) === "true", "Convert opens with PowerPoint chosen");
    const before = made.length;
    await page.getByRole("button", { name: "Convert to PowerPoint" }).click();
    const [pptx] = await handedOver(before);
    await keepFiles([pptx]);
    check(pptx.name.endsWith(".pptx"), `a .pptx came out (${pptx.name})`);
    const entries = unzip(pptx.bytes);
    check([...entries.keys()].some((name) => /^ppt\/slides\/slide1\.xml$/.test(name)), "it has a slide");
    const words = packageText(pptx.bytes, /^ppt\/slides\/slide\d+\.xml$/);
    check(/EXPERIENCES/.test(words) && /Flutter/.test(words), "the slide holds the page's words");
  },

  "pdf-to-jpg": async () => {
    await start("pdf-to-jpg", proposal);
    check((await choice("JPG").getAttribute("aria-pressed")) === "true", "Convert opens with JPG chosen");
    const before = made.length;
    await page.getByRole("button", { name: "Save 12 pictures" }).click();
    const pictures = await handedOver(before, 12);
    check(pictures.length === 12 && pictures.every((one) => one.name.endsWith(".jpg") && isJpeg(one.bytes)), `12 JPEG pictures (${pictures[0]?.name} …)`);
  },

  "pdf-to-png": async () => {
    await start("pdf-to-png", cv);
    check((await choice("PNG").getAttribute("aria-pressed")) === "true", "Convert opens with PNG chosen");
    const before = made.length;
    await page.getByRole("button", { name: "Save the picture" }).click();
    const [png] = await handedOver(before);
    check(png.name.endsWith(".png") && isPng(png.bytes) && png.bytes.length > 20_000, `a PNG of the page (${png.name}, ${(png.bytes.length / 1024).toFixed(0)} KB)`);
  },

  "pdf-to-text": async () => {
    await start("pdf-to-text", proposal);
    check((await choice("Text").getAttribute("aria-pressed")) === "true", "Convert opens with Text chosen");
    let before = made.length;
    await page.getByRole("button", { name: "Convert to Text" }).click();
    const [txt] = await handedOver(before);
    const text = txt.bytes.toString("utf8");
    check(txt.name.endsWith(".txt") && text.includes("CHAPTER ONE") && text.includes("Statement of the Problem"), `the words, in order (${txt.name})`);
    await page.getByRole("button", { name: "Convert again" }).click();
    await choice("Markdown").click();
    before = made.length;
    await page.getByRole("button", { name: "Convert to Markdown" }).click();
    const [md] = await handedOver(before);
    await keepFiles([txt, md]);
    check(md.name.endsWith(".md") && md.bytes.toString("utf8").includes("Research Questions"), `and as Markdown (${md.name})`);
  },

  "word-to-pdf": async () => {
    await start("word-to-pdf", file("sample.docx"));
    const info = await inspect(await save());
    const words = (await docxText("sample.docx")).split(" ").filter((word) => /^[A-Za-z]{5,}$/.test(word)).slice(0, 5);
    check(info.count >= 1, `the Word file became ${info.count} page${info.count === 1 ? "" : "s"}`);
    check(words.length > 0 && words.every((word) => allText(info).includes(word)), `with its words on them (${words.join(", ")})`);
  },

  "excel-to-pdf": async () => {
    await start("excel-to-pdf", file("sample.xlsx"));
    const info = await inspect(await save());
    const cells = packageText(await readFile(file("sample.xlsx")), /^xl\/sharedStrings\.xml$/)
      .split(" ")
      .filter((word) => /^[A-Za-z]{3,}$/.test(word))
      .slice(0, 3);
    check(info.count >= 1, `the spreadsheet became ${info.count} page${info.count === 1 ? "" : "s"}`);
    check(cells.every((word) => allText(info).includes(word)), `with its cells on them (${cells.join(", ")})`);
  },

  "powerpoint-to-pdf": async () => {
    await start("powerpoint-to-pdf", file("sample.pptx"));
    const info = await inspect(await save());
    const slides = unzip(await readFile(file("sample.pptx")));
    const slideCount = [...slides.keys()].filter((name) => /^ppt\/slides\/slide\d+\.xml$/.test(name)).length;
    check(info.count === slideCount, `a page per slide (${info.count} of ${slideCount})`);
    const words = packageText(await readFile(file("sample.pptx")), /^ppt\/slides\/slide1\.xml$/)
      .split(" ")
      .filter((word) => /^[A-Za-z]{4,}$/.test(word))
      .slice(0, 3);
    check(words.every((word) => allText(info).includes(word)), `with the slides' words (${words.join(", ")})`);
  },

  "jpg-to-pdf": async () => {
    await start("jpg-to-pdf", file("photo.jpg"));
    const info = await inspect(await save());
    check(info.count === 1 && info.pages[0].width > info.pages[0].height, `a landscape page for a landscape photo (${info.pages[0]?.width.toFixed(0)} × ${info.pages[0]?.height.toFixed(0)} pt)`);
    check(info.pages[0].elements.some((element) => element.kind === "image"), "with the photo on it");
  },

  "png-to-pdf": async () => {
    await start("png-to-pdf", file("diagram.png"));
    const info = await inspect(await save());
    check(info.count === 1 && info.pages[0].elements.some((element) => element.kind === "image"), "a page with the picture on it");
  },

  "text-to-pdf": async () => {
    await start("text-to-pdf", file("notes.txt"));
    let info = await inspect(await save());
    check(allText(info).includes("The quarterly review is on Friday."), "a text file became a PDF of its words");
    await page.close();
    await start("text-to-pdf", file("plan.md"));
    info = await inspect(await save());
    check(allText(info).includes("Project plan") && allText(info).includes("Gather the files"), "and a Markdown file too");
  },

  "add-text-to-pdf": async () => {
    await start("add-text-to-pdf", cv);
    await drag(await onSheet(0.15, 0.93), await onSheet(0.6, 0.97));
    await page.waitForSelector(".control.waiting", { timeout: 10_000 });
    await page.keyboard.type("Added from the side panel");
    await page.getByRole("button", { name: "Place it" }).click();
    await settled();
    await shot("add-text");
    const info = await inspect(await save());
    check(allText(info).includes("Added from the side panel"), "the new words are in the saved file");
  },

  "annotate-pdf": async () => {
    await start("annotate-pdf", proposal);
    const line = await lineOnPage();
    await arm("Highlight");
    const middle = line.y + Math.min(line.height, 22) / 2;
    await drag({ x: line.x + 2, y: middle }, { x: line.x + line.width - 2, y: middle }, 8);
    await settled();
    await shot("annotate");
    const info = await inspect(await save());
    check(info.pages[0].elements.some((element) => element.annotationKind === "Highlight"), `the highlight is in the saved file (over “${line.text.slice(0, 40)}…”)`);
  },

  "add-image-to-pdf": async () => {
    await start("add-image-to-pdf", cv);
    const before = (await inspect(await readFile(cv))).pages[0].elements.filter((element) => element.kind === "image").length;
    const chooser = page.waitForEvent("filechooser");
    await drag(await onSheet(0.55, 0.15), await onSheet(0.85, 0.3));
    await (await chooser).setFiles(file("photo.jpg"));
    await settled();
    await shot("add-image");
    const info = await inspect(await save());
    const after = info.pages[0].elements.filter((element) => element.kind === "image").length;
    check(after === before + 1, `the picture is in the saved file (${before} → ${after} pictures)`);
  },

  "fill-pdf-form": async () => {
    await start("fill-pdf-form", file("fillable-form-w9.pdf"));
    await page.waitForSelector(".form-field", { timeout: 30_000 });
    const fields = page.locator(".form-field input.field");
    check((await fields.count()) > 3, `the form's fields are listed (${await fields.count()} to type in)`);
    await fields.first().fill("Okoh Faith Uchechukwu");
    await fields.first().blur();
    await settled();
    await page.waitForTimeout(300);
    await shot("fill-form");
    const info = await inspect(await save());
    check(
      info.fields.some((field) => field.text === "Okoh Faith Uchechukwu"),
      `the typed name is in the saved form (text fields: ${JSON.stringify(info.fields.filter((field) => field.kind === "text").slice(0, 3))})`,
    );
  },

  "sign-pdf": async () => {
    await start("sign-pdf", cv);
    const create = page.locator("form", { hasText: "New certificate" });
    await create.locator("input[name=name]").fill("Okoh Faith");
    await create.locator("input[name=passphrase]").fill("sign-test-1");
    const before = made.length;
    await create.getByRole("button", { name: "Create and download" }).click();
    const [identity] = await handedOver(before);
    check(identity.name.endsWith(".p12"), `the new identity is handed over (${identity.name})`);
    await page.getByRole("button", { name: "Sign", exact: true }).click();
    await page.waitForSelector(".signatures li", { timeout: 60_000 });
    await settled();
    await shot("sign");
    const info = await inspect(await save());
    check(info.signatures.length === 1 && info.signatures[0].digest && info.signatures[0].valid, `the saved file carries one valid signature (${JSON.stringify(info.signatures)})`);
  },

  "redact-pdf": async () => {
    await start("redact-pdf", cv);
    const line = await lineOnPage("Purple and Vanilla");
    await arm("Redact");
    await drag({ x: line.x - 3, y: line.y - 3 }, { x: line.x + line.width + 3, y: line.y + line.height + 3 }, 6);
    await page.waitForTimeout(200);
    await page.getByRole("button", { name: /^Apply 1 redaction/ }).click();
    await page.waitForFunction(() => /Removed/.test(document.querySelector(".status")?.textContent ?? ""), null, { timeout: 60_000 });
    await settled();
    await shot("redact");
    const info = await inspect(await save());
    check(!allText(info).includes("Purple and Vanilla"), "the redacted words are gone from the saved file");
    check(allText(info).includes("Grachy Fashion House"), "and the rest of the page is still there");
  },

  "watermark-pdf": async () => {
    await start("watermark-pdf", proposal);
    await page.getByLabel("Words").fill("CONFIDENTIAL");
    await page.getByRole("button", { name: "Put it on all 12 pages" }).click();
    await page.waitForSelector(".done-card", { timeout: 30_000 });
    await settled();
    await shot("watermark");
    const info = await inspect(await save());
    const marked = info.pages.filter((one) => one.text.includes("CONFIDENTIAL")).length;
    check(marked === 12, `every page carries the watermark (${marked} of 12)`);
  },

  "add-page-numbers-to-pdf": async () => {
    await start("add-page-numbers-to-pdf", proposal);
    await choice("Page 1").click();
    await page.getByRole("button", { name: "Number all 12 pages" }).click();
    await page.waitForSelector(".done-card", { timeout: 30_000 });
    await settled();
    await shot("page-numbers");
    const info = await inspect(await save());
    const numbered = info.pages.filter((one, index) => one.text.includes(`Page ${index + 1}`)).length;
    check(numbered === 12, `each page says its number (${numbered} of 12)`);
  },

  "merge-pdf": async () => {
    await start("merge-pdf", [cv, proposal]);
    await page.waitForSelector(".merge-list li:nth-child(2)", { timeout: 30_000 });
    check((await page.locator(".merge-list li").count()) === 2, "the second file chosen is already in Merge's list");
    const chooser = page.waitForEvent("filechooser");
    await page.getByRole("button", { name: "Add PDFs…" }).click();
    await (await chooser).setFiles(designed);
    await page.waitForSelector(".merge-list li:nth-child(3)", { timeout: 30_000 });
    await page.getByRole("button", { name: /^Merge 3 files \(14 pages\)/ }).click();
    await page.waitForSelector(".done-card", { timeout: 60_000 });
    await settled();
    await shot("merge");
    const info = await inspect(await save());
    check(info.count === 14, `the saved file has all 14 pages (${info.count})`);
    check(info.pages[0].text.includes("OKOH FAITH") && info.pages[1].text.includes("RESEARCH PROPOSAL") && info.pages[13].text.includes("QUAHHAR"), "in the order they were listed");
  },

  "split-pdf": async () => {
    await start("split-pdf", proposal);
    await page.getByRole("textbox", { name: "Pages" }).fill("1-3");
    let before = made.length;
    await page.getByRole("button", { name: "Save 3 pages as a file" }).click();
    const [part] = await handedOver(before);
    const info = await inspect(part.bytes);
    check(info.count === 3 && info.pages[0].text.includes("RESEARCH PROPOSAL"), `pages 1-3 as a file (${part.name}: ${info.count} pages)`);
    await page.getByRole("button", { name: "Split again" }).click();
    await choice("Every page").click();
    before = made.length;
    await page.getByRole("button", { name: "Split into 12 files" }).click();
    const parts = await handedOver(before, 12);
    check(parts.length === 12 && parts.every((one) => isPdf(one.bytes)), `and every page as its own file (${parts.length})`);
  },

  "compress-pdf": async () => {
    await start("compress-pdf", designed);
    await onlyReading();
    await page.getByRole("button", { name: "Compress", exact: true }).click();
    await page.waitForSelector(".done-card", { timeout: 120_000 });
    const said = squash(await page.locator(".done-card").innerText());
    check(!(await reported()), `compressing reports: ${said}`);
    await settled();
    const saved = await save();
    const info = await inspect(saved);
    const original = (await readFile(designed)).length;
    check(info.count === 1 && info.pages[0].text.includes("QUAHHAR"), "the compressed file still opens, with its words");
    check(saved.length <= original, `and is no bigger (${(original / 1024).toFixed(0)} KB → ${(saved.length / 1024).toFixed(0)} KB)`);
  },

  "rotate-pdf": async () => {
    await start("rotate-pdf", cv);
    await page.getByRole("button", { name: "Rotate right" }).click();
    await settled();
    const info = await inspect(await save());
    check(info.pages[0].rotate === 90, `the page is turned in the saved file (${info.pages[0].rotate}°)`);
  },

  "delete-pdf-pages": async () => {
    await start("delete-pdf-pages", proposal);
    await page.getByRole("button", { name: "Delete page" }).click();
    await settled();
    const info = await inspect(await save());
    check(info.count === 11 && !info.pages[0].text.includes("A RESEARCH PROPOSAL"), `the first page is gone (${info.count} left)`);
  },

  "organize-pdf": async () => {
    await start("organize-pdf", proposal);
    await page.getByRole("button", { name: "Move later" }).click();
    await settled();
    const info = await inspect(await save());
    check(info.pages[1].text.includes("A RESEARCH PROPOSAL") && info.pages[0].text.includes("TABLE OF CONTENTS"), "the title page moved after the contents");
  },

  "extract-pdf-pages": async () => {
    await start("extract-pdf-pages", proposal);
    await page.getByRole("textbox", { name: "Pages" }).fill("2, 12");
    const before = made.length;
    await page.getByRole("button", { name: "Save 2 pages as a file" }).click();
    const [part] = await handedOver(before);
    const info = await inspect(part.bytes);
    check(info.count === 2 && info.pages[0].text.includes("TABLE OF CONTENTS") && info.pages[1].text.includes("REFERENCES"), `pages 2 and 12 as a file (${info.count} pages)`);
  },

  "protect-pdf": async () => {
    await start("protect-pdf", cv);
    await onlyReading();
    const secrets = page.locator("input[type=password]");
    check((await secrets.count()) === 2, "one password, typed twice, is all it asks for");
    await secrets.nth(0).fill("open-sesame");
    await secrets.nth(1).fill("open-sesame");
    await page.getByRole("button", { name: "Set the password" }).click();
    await page.waitForFunction(() => /Password set/.test(document.querySelector(".status")?.textContent ?? ""), null, { timeout: 30_000 });
    await settled();
    const saved = await save();
    await writeFile(path.join(scratch, "protected.pdf"), saved);
    await keepFiles([{ name: "protected.pdf", bytes: saved }]);
    const without = await inspect(saved);
    check(Boolean(without.error), `without the password it does not open (${without.error?.slice(0, 80)})`);
    const opened = await inspect(saved, "open-sesame");
    check(!opened.error && opened.encrypted === true && opened.pages[0].text.includes("OKOH FAITH"), "with it, it opens, encrypted, words intact");
  },

  "unlock-pdf": async () => {
    const locked = path.join(scratch, "protected.pdf");
    await readFile(locked).catch(() => {
      throw new Error("protect-pdf has to run first: it makes the locked file");
    });
    made = [];
    page = await context.newPage();
    page.on("console", (message) => message.type() === "error" && !expectedLog(message.text()) && problems.push(`${tool}: ${message.text()}`));
    page.on("pageerror", (error) => problems.push(`${tool}: ${error.message}`));
    await page.goto(`${origin}/unlock-pdf`);
    const chooser = page.waitForEvent("filechooser");
    await page.locator(".dropzone button").click();
    await (await chooser).setFiles(locked);
    await page.waitForSelector("#password-form", { timeout: 30_000 });
    check(true, "a locked file asks for its password");
    await page.locator("#password-form input[name=password]").fill("open-sesame");
    await page.getByRole("button", { name: "Open", exact: true }).click();
    await page.waitForSelector(".workspace", { timeout: 60_000 });
    await settled();
    check((await page.locator("input[type=password]").count()) === 2, "the password that opened it is enough to take it off");
    await page.getByRole("button", { name: "Remove the password" }).click();
    await page.waitForFunction(() => /Password removed/.test(document.querySelector(".status")?.textContent ?? ""), null, { timeout: 30_000 });
    await settled();
    const info = await inspect(await save());
    check(!info.error && info.encrypted === false && info.pages[0].text.includes("OKOH FAITH"), "the saved file opens with no password");
  },

  "ocr-pdf": async () => {
    // A scanned page: the proposal's page 3 drawn as a picture, made into a PDF.
    const scanned = path.join(scratch, "scanned-page.pdf");
    const blank = await context.newPage();
    await blank.goto(`${origin}/`);
    const bytes = await blank.evaluate(async (data) => {
      const { getEngine } = await import("/src/app/services.ts");
      const engine = getEngine();
      const picture = await engine.renderPdfPageJpeg(new Uint8Array(data), 2, 2.5, 90);
      const pdf = await engine.imagesToPdfDocument([picture], { dpi: 180, margin: 0, pageWidth: null, pageHeight: null });
      return [...pdf.bytes];
    }, [...(await readFile(proposal))]);
    await blank.close();
    await writeFile(scanned, Buffer.from(bytes));
    await start("ocr-pdf", scanned);
    await page.getByRole("button", { name: /^Recognise text \(1 scanned page\)/ }).click();
    await page.waitForFunction(() => /Recognised|not/i.test(document.querySelector(".status")?.textContent ?? ""), null, { timeout: 300_000 });
    const said = await page.locator(".status").textContent();
    check(/Recognised \d+ words/.test(said ?? ""), `recognition reports: ${said}`);
    await settled();
    await shot("ocr");
    const info = await inspect(await save());
    const text = allText(info);
    check(
      text.includes("Background to the Study") && text.includes("Statement of the Problem"),
      `the scanned page's words are text in the saved file (“${text.slice(0, 160)}…”)`,
    );
  },
};

// ---------------------------------------------------------------------------

try {
  for (const [slug, run] of Object.entries(tools)) {
    if (only && !only.includes(slug)) continue;
    tool = slug;
    console.log(`\n${slug}`);
    try {
      await run();
      const problem = await reported();
      check(!problem, `no problem reported${problem ? `: ${problem}` : ""}`);
    } catch (error) {
      check(false, `${error.message.split("\n")[0]}`);
      await shot(`${slug}-failed`).catch(() => {});
    } finally {
      await page?.close().catch(() => {});
    }
  }
} finally {
  await browser.close();
  await server?.close();
}

tool = "console";
check(problems.length === 0, `no console errors${problems.length ? `:\n    ${problems.join("\n    ")}` : ""}`);
console.log(failures.length ? `\n${failures.length} failed:\n  ${failures.join("\n  ")}` : "\nevery tool passed");
process.exit(failures.length ? 1 : 0);
