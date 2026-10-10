// The writer, end to end in real Chrome: a PDF made from nothing.
//
//   node scripts/try-writer.mjs [--headed] [--keep <dir>] [--browser webkit]
//
//  1. "Start writing" on /create-pdf opens the writer;
//  2. a heading, a paragraph with bold words, a bulleted and a numbered list,
//     a table and a page break are written with the panel and the keyboard;
//  3. "Create PDF" opens the PDF in the editor: two pages, every word there,
//     in order, and the PDF saves;
//  4. closing it goes back to the writing, which is still there, and is still
//     there after a reload (the draft);
//  5. "Download Word" hands over a .docx holding the words;
//  6. "Make blank PDF" with three pages opens three empty pages, on Add text;
//  7. the home screen's "Create a PDF" and Ctrl+K "Create a PDF" open it too.

import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import zlib from "node:zlib";
import { chromium, webkit } from "playwright-core";
import { createServer } from "vite";

import { paths } from "./tools.mjs";

const args = process.argv.slice(2);
const option = (name) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : undefined;
};
const headed = args.includes("--headed");
const keep = option("--keep");
if (keep) await mkdir(keep, { recursive: true });

const failures = [];
const check = (ok, message) => {
  console.log(ok ? `  ok   ${message}` : `  FAIL ${message}`);
  if (!ok) failures.push(message);
  return ok;
};

const server = await createServer({ root: paths.webRoot, server: { port: 0, strictPort: false }, logLevel: "warn" });
await server.listen();
const origin = `http://localhost:${server.httpServer.address().port}`;
const browser =
  option("--browser") === "webkit"
    ? await webkit.launch({ headless: !headed })
    : await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH, headless: !headed } : { channel: "chrome", headless: !headed });
const context = await browser.newContext({ viewport: { width: 1366, height: 900 }, acceptDownloads: true });
await context.addInitScript(() => {
  delete window.showSaveFilePicker;
  delete window.showDirectoryPicker;
});
const problems = [];
const page = await context.newPage();
page.on("pageerror", (error) => problems.push(error.message));
const downloads = [];
page.on("download", async (download) => downloads.push({ name: download.suggestedFilename(), bytes: await readFile(await download.path()) }));
const shot = (name) => (keep ? page.screenshot({ path: path.join(keep, `writer-${name}.png`) }) : null);

function docxText(buffer) {
  const end = buffer.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  const count = buffer.readUInt16LE(end + 10);
  let at = buffer.readUInt32LE(end + 16);
  let text = "";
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
    if (name === "word/document.xml") text = (method === 0 ? raw : zlib.inflateRawSync(raw)).toString("utf8");
    at += 46 + nameLength + extra + comment;
  }
  return text.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");
}

/** What a saved PDF holds, read by a fresh engine document. */
const inspect = (bytes) =>
  page.evaluate(async (data) => {
    const { getEngine } = await import("/src/app/services.ts");
    const engine = getEngine();
    const id = await engine.openDocument(new Uint8Array(data), "pdf", null);
    try {
      const count = await engine.pdfCanvasPageCount(id);
      const pages = [];
      for (let index = 0; index < count; index++) pages.push((await engine.pdfCanvasPage(id, index)).text);
      return { count, pages };
    } finally {
      await engine.closeDocument(id);
    }
  }, [...bytes]);

const editor = () => page.locator(".writer-text");
const panelButton = (name) => page.locator(".writer-panel").getByRole("button", { name, exact: true });

try {
  // 1.
  console.log("\nopening the writer");
  await page.goto(`${origin}/create-pdf`);
  await page.getByRole("button", { name: "Start writing" }).click();
  await page.waitForSelector(".writer-text[contenteditable='true']", { timeout: 60_000 });
  check(true, "Start writing opens the writer");
  await page.evaluate(() => indexedDB.deleteDatabase("onepdf-writer"));

  // 2.
  console.log("\nwriting");
  await page.getByLabel("Document name").fill("Quarterly report");
  await editor().click();
  await page.keyboard.type("Quarterly report");
  await page.keyboard.press("Enter");
  // The new line after a heading is a paragraph again.
  await page.locator(".writer-panel select[aria-label='Style']").selectOption("P");
  await page.keyboard.type("Sales grew by ");
  await page.keyboard.press("Control+b");
  await page.keyboard.type("twelve per cent");
  await page.keyboard.press("Control+b");
  await page.keyboard.type(" in every region.");
  await page.keyboard.press("Enter");
  await panelButton("Bulleted list").click();
  await page.keyboard.type("North rose fastest");
  await page.keyboard.press("Enter");
  await page.keyboard.type("South held steady");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await panelButton("Numbered list").click();
  await page.keyboard.type("Hire two people");
  await page.keyboard.press("Enter");
  await page.keyboard.type("Open the Lagos office");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await page.locator(".writer-table input[type=number]").nth(0).fill("2");
  await page.locator(".writer-table input[type=number]").nth(1).fill("2");
  await editor().click({ position: { x: 100, y: 400 } }).catch(() => {});
  await page.keyboard.press("Control+End");
  await panelButton("Table").click();
  await page.locator(".writer-text th").first().click();
  await page.keyboard.type("Region");
  await page.locator(".writer-text th").nth(1).click();
  await page.keyboard.type("Sales");
  await page.locator(".writer-text td").first().click();
  await page.keyboard.type("North");
  await page.locator(".writer-text td").nth(1).click();
  await page.keyboard.type("₦1,250,000");
  await page.keyboard.press("Control+End");
  await panelButton("Page break").click();
  await page.keyboard.type("Second page.");
  await shot("written");
  check((await page.locator(".writer-text ul li").count()) === 2 && (await page.locator(".writer-text ol li").count()) === 2, "two bulleted and two numbered items");
  check((await page.locator(".writer-text [data-page-break]").count()) === 1, "a page break");

  // 3.
  console.log("\ncreating the PDF");
  await page.getByRole("button", { name: "Create PDF" }).click();
  await page.waitForSelector(".workspace:not(.writer)", { timeout: 120_000 });
  await page.waitForFunction(() => !document.querySelector(".status-busy"), null, { timeout: 120_000 });
  check(true, "the PDF opens in the editor");
  check((await page.locator(".doc-name").first().textContent())?.includes("Quarterly report"), "named after the document");
  await shot("created");
  const before = downloads.length;
  await page.keyboard.press("Control+s");
  for (let i = 0; i < 100 && downloads.length === before; i++) await page.waitForTimeout(200);
  const saved = downloads[downloads.length - 1];
  if (check(saved && saved.name.endsWith(".pdf"), `Save hands over the PDF (${saved?.name})`)) {
    if (keep) await writeFile(path.join(keep, "writer.pdf"), saved.bytes);
    const info = await inspect(saved.bytes);
    check(info.count === 2, `two pages, for the page break (${info.count})`);
    const text = info.pages.join("\n").replace(/\s+/g, " ");
    for (const words of ["Quarterly report", "Sales grew by twelve per cent in every region.", "North rose fastest", "South held steady", "Hire two people", "Open the Lagos office", "Region", "Sales", "North", "₦1,250,000"]) {
      check(text.includes(words), `the PDF says “${words}”`);
    }
    check(info.pages[1]?.includes("Second page."), "the second page starts after the break");
    // The style chosen straight after Enter applies to the new paragraph, and
    // what is typed next goes there: the copy of the selection kept for the
    // panel once put the caret back before the Enter.
    check(info.pages[0]?.split("\n")[0]?.trim() === "Quarterly report", `the first paragraph stays a paragraph of its own (“${info.pages[0]?.split("\n")[0]}”)`);
    check(/•\s*North rose fastest/.test(text) && /1\.\s*Hire two people/.test(text), "the lists' bullets and numbers are in the text");
    check(text.indexOf("Quarterly report") < text.indexOf("Hire two people"), "in the order written");
  }

  // 4.
  console.log("\nback to the writing");
  await page.getByRole("button", { name: "Close file" }).click();
  await page.waitForSelector(".writer-host:not([hidden]) .writer-text", { timeout: 30_000 });
  check((await editor().textContent())?.includes("Open the Lagos office"), "closing the PDF goes back to what was written");
  await page.waitForTimeout(1200);
  await page.reload();
  await page.getByRole("button", { name: "Start writing" }).click();
  await page.waitForSelector(".writer-text[contenteditable='true']", { timeout: 60_000 });
  await page.waitForTimeout(500);
  check((await editor().textContent())?.includes("Open the Lagos office"), "and it is still there after a reload");

  // 5.
  console.log("\nas Word");
  const wordBefore = downloads.length;
  await page.locator(".writer-word").click();
  for (let i = 0; i < 100 && downloads.length === wordBefore; i++) await page.waitForTimeout(200);
  const word = downloads[downloads.length - 1];
  if (check(word && word.name === "Quarterly report.docx", `a .docx is handed over (${word?.name})`)) {
    check(docxText(word.bytes).includes("Open the Lagos office"), "holding the words");
  }

  // 6.
  console.log("\nblank pages");
  await page.locator(".writer-count").fill("3");
  await panelButton("Make blank PDF").click();
  await page.waitForSelector(".workspace:not(.writer)", { timeout: 120_000 });
  await page.waitForFunction(() => !document.querySelector(".status-busy"), null, { timeout: 120_000 });
  check((await page.locator(".pager-label").textContent())?.includes("of 3"), `three pages (${await page.locator(".pager-label").textContent()})`);
  check((await page.locator(".side").getByRole("button", { name: "Add text", exact: true }).getAttribute("aria-pressed")) === "true", "opened on Add text");
  await shot("blank");
  await page.getByRole("button", { name: "Close file" }).click();
  // Made here and never saved: closing it asks first, as for any unsaved file.
  await page.getByRole("button", { name: "Discard changes" }).click({ timeout: 10_000 });
  await page.waitForSelector(".writer-host:not([hidden]) .writer-text", { timeout: 30_000 });
  await page.getByRole("button", { name: "Close the writer" }).click();

  // 7.
  console.log("\nother ways in");
  await page.goto(`${origin}/`);
  await page.getByRole("button", { name: "Create a PDF" }).click();
  check(await page.waitForSelector(".writer-text", { timeout: 30_000 }).then(() => true, () => false), "the home screen's Create a PDF opens the writer");
  await page.getByRole("button", { name: "Close the writer" }).click();
  await page.keyboard.press("Control+k");
  await page.keyboard.type("create a pdf");
  await page.keyboard.press("Enter");
  check(await page.waitForSelector(".writer-text", { timeout: 30_000 }).then(() => true, () => false), "Ctrl+K Create a PDF opens it");
} catch (error) {
  check(false, error.message.split("\n")[0]);
  await shot("failed");
} finally {
  await browser.close();
  await server.close();
}

check(problems.length === 0, `no script errors${problems.length ? `: ${problems.join(" | ")}` : ""}`);
console.log(failures.length ? `\n${failures.length} failed` : "\nthe writer works");
process.exit(failures.length ? 1 : 0);
