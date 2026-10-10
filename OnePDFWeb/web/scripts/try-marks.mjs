// Drive the app in Chrome and make the marks a person makes, then ask the
// document what was actually stored.
//
//   node scripts/try-marks.mjs <file.pdf> [--headed] [--keep <dir>]
//
// Every check is one of the things reported broken on both front-ends, and
// each is checked against the saved PDF or the engine's own model of the page
// rather than against what is on screen:
//
// 1. an arrow dragged up and to the left keeps its head at the end the pointer
//    finished on, every arrow used to point south-east, because the drag was
//    handed to the engine as a sorted rectangle, whose corners run top-left to
//    bottom-right whichever way the pointer went;
// 2. a dead flat line is drawn at all: its bounding box is no points tall, so
//    the "big enough to mean anything" test threw it away in silence;
// 3. a highlight is written in the colour the control is set to: the colour
//    row set a colour that highlighting ignored;
// 4. what was drawn stays on screen while the page is being redrawn, instead
//    of blinking out for about a second;
// 5. a picture keeps its own proportions in a box dragged by hand.
//
// Nothing test-only is added to the app: the engine is reached by importing
// the module the app itself imports, which under Vite is the same instance.

import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { chromium } from "playwright-core";
import { createServer } from "vite";

import { paths } from "./tools.mjs";

const args = process.argv.slice(2);
const file = args.find((value) => !value.startsWith("--"));
if (!file) {
  console.error("usage: node scripts/try-marks.mjs <file.pdf> [--headed] [--keep <dir>]");
  process.exit(2);
}
const headed = args.includes("--headed");
const keepAt = args.indexOf("--keep");
const keep = keepAt >= 0 ? args[keepAt + 1] : undefined;

const failures = [];
const check = (condition, message) => {
  console.log(condition ? `  ok   ${message}` : `  FAIL ${message}`);
  if (!condition) failures.push(message);
};

const server = await createServer({ root: paths.webRoot, server: { port: 0, strictPort: false }, logLevel: "warn" });
await server.listen();
const origin = `http://localhost:${server.httpServer.address().port}`;
const browser = await chromium.launch(
  process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH, headless: !headed } : { channel: "chrome", headless: !headed },
);

try {
  const context = await browser.newContext({ viewport: { width: 1280, height: 1100 }, deviceScaleFactor: 1 });
  const page = await context.newPage();
  const problems = [];
  page.on("console", (message) => message.type() === "error" && problems.push(message.text()));
  page.on("pageerror", (error) => problems.push(error.message));

  await page.goto(origin);
  await page.setInputFiles('input[type="file"]', path.resolve(file));
  await page.waitForSelector(".page[aria-busy='false']", { timeout: 180_000 });
  console.log(`opened ${path.basename(file)}`);

  // The engine the app is using, and the id of the document it has open. The
  // module is imported rather than exposed, so the app carries nothing for
  // the sake of this script; the id is found by asking each one in turn,
  // because the app keeps it in React state.
  const documentId = await page.evaluate(async () => {
    const { getEngine } = await import("/src/app/services.ts");
    const engine = getEngine();
    for (let id = 1; id <= 16; id++) {
      try {
        if ((await engine.pdfCanvasPageCount(id)) > 0) return id;
      } catch {
        // Not an open document; try the next.
      }
    }
    return null;
  });
  if (documentId === null) throw new Error("no open document could be found in the engine");
  console.log(`the engine has the document as id ${documentId}`);

  /**
   * A point on the page, given as a fraction of the part of it that is on
   * screen.
   *
   * Not a fraction of the whole sheet: an A4 page at this width is taller than
   * the window, so the lower half of it is below the fold and a pointer sent
   * there reaches nothing at all. The sheet is measured afresh every time as
   * well, because arming a tool opens the row of colours above the page and
   * moves the page down.
   */
  const at = async (fx, fy) => {
    const sheet = await page.locator(".page").boundingBox();
    const window = page.viewportSize();
    const top = Math.max(sheet.y, 0) + 8;
    const bottom = Math.min(sheet.y + sheet.height, window.height) - 8;
    return { x: sheet.x + sheet.width * fx, y: top + (bottom - top) * fy };
  };

  /**
   * Arm a tool from the side panel. A tool's button is on its family's page
   * (`group`, for the reader); from any other page it is one of the chips on
   * the tools list, which "All tools" goes back to. An armed tool is left
   * armed rather than clicked again.
   */
  const arm = async (group, tool) => {
    const button = page.getByRole("button", { name: tool, exact: true });
    if ((await button.count()) === 0) await page.getByRole("button", { name: "All tools" }).click();
    if ((await button.getAttribute("aria-pressed")) !== "true") await button.click();
    await page.waitForTimeout(50);
  };

  const drag = async (from, to, { steps = 12 } = {}) => {
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(to.x, to.y, { steps });
    await page.mouse.up();
  };

  const settled = () => page.waitForSelector(".page[aria-busy='false']", { timeout: 60_000 });

  /** Every object the engine holds for page 1, in stacking order. */
  const elements = () =>
    page.evaluate(async (id) => {
      const { getEngine } = await import("/src/app/services.ts");
      const page1 = await getEngine().pdfCanvasPage(id, 0);
      return page1.elements.map((element) => ({
        kind: element.kind,
        annotationKind: element.annotationKind,
        bounds: element.bounds,
        style: element.annotationStyle,
        imageWidthPixels: element.imageWidthPixels,
        imageHeightPixels: element.imageHeightPixels,
      }));
    }, documentId);

  /** The document as bytes, so its annotation dictionaries can be read. */
  const saved = async () => {
    const bytes = await page.evaluate(async (id) => {
      const { getEngine } = await import("/src/app/services.ts");
      const encoded = await getEngine().encodeDocument(id);
      return [...encoded.bytes];
    }, documentId);
    return Buffer.from(bytes).toString("latin1");
  };

  /**
   * Every `/Subtype /Line` annotation in the file, with its `/L` and `/LE`.
   *
   * The dictionaries the engine appends are written plainly, so the endpoints
   * can be read straight out of the bytes. The window runs to `endobj` rather
   * than to the first `>>`: the dictionary holds nested ones: `/BS <</Type
   * /Border/W 2/S /S>>` sits before `/L`, and stopping at the first close
   * finds no endpoints at all.
   */
  const lines = (pdf) => {
    const found = [];
    for (const match of pdf.matchAll(/\/Subtype\s*\/Line\b([\s\S]{0,900}?)endobj/g)) {
      const body = match[1];
      // `/L` and not `/LE`: the two would otherwise share a prefix.
      const l = /\/L\s*\[([^\]]*)\]/.exec(body);
      const le = /\/LE\s*\[([^\]]*)\]/.exec(body);
      if (!l) continue;
      found.push({
        line: l[1].trim().split(/\s+/).map(Number),
        ends: le ? le[1].trim().split(/\s*\//).filter(Boolean) : [],
      });
    }
    return found;
  };

  // ---- 1. an arrow drawn up and to the left ------------------------------
  console.log("");
  console.log("an arrow dragged up and to the left");
  await arm("Draw", "Arrow");
  await drag(await at(0.75, 0.55), await at(0.35, 0.25));
  await settled();
  const arrows = lines(await saved());
  const arrow = arrows.at(-1);
  check(arrow !== undefined, `the engine stored a line annotation (found ${arrows.length})`);
  if (arrow) {
    // `/L` is [x1 y1 x2 y2] in PDF space, where y counts *up* from the foot of
    // the page, so dragging up the screen is a larger y here.
    const [x1, y1, x2, y2] = arrow.line;
    check(arrow.line.length === 4, `it has two endpoints (${arrow.line.length} numbers)`);
    check(x2 < x1, `its head is left of its tail (x ${x2?.toFixed(1)} < ${x1?.toFixed(1)})`);
    check(y2 > y1, `its head is above its tail (y ${y2?.toFixed(1)} > ${y1?.toFixed(1)})`);
    check(
      arrow.ends.length === 2 && arrow.ends[1].includes("Arrow") && !arrow.ends[0].includes("Arrow"),
      `the head is on the second end, where the pointer finished (/LE ${JSON.stringify(arrow.ends)})`,
    );
  }

  // ---- 2. a dead flat line ----------------------------------------------
  console.log("");
  console.log("a line dragged dead flat");
  await arm("Draw", "Line");
  const before = lines(await saved()).length;
  await drag(await at(0.3, 0.7), await at(0.7, 0.7));
  await settled();
  const after = lines(await saved());
  check(after.length === before + 1, `the flat line was drawn (${before} lines before, ${after.length} after)`);
  const flat = after.at(-1);
  if (flat) {
    check(
      Math.abs(flat.line[1] - flat.line[3]) < 1.5,
      `and it is flat: y ${flat.line[1]?.toFixed(1)} to ${flat.line[3]?.toFixed(1)}`,
    );
  }

  // ---- 3. a highlight in a chosen colour ---------------------------------
  console.log("");
  console.log("a highlight in a colour chosen from the row");
  await arm("Comment", "Highlight");
  // Any swatch that is not the highlighter's own yellow proves the row is
  // connected at all; the fourth is a long way from it.
  const swatch = page.locator(".styles .swatches .swatch").nth(3);
  const wanted = (await swatch.getAttribute("aria-label")) ?? "";
  await swatch.click();
  const highlightsBefore = (await elements()).filter((e) => e.annotationKind === "Highlight").length;
  // Across a line the engine itself reports, rather than a guessed spot on the
  // page: a mark follows the words, so a drag over blank paper marks nothing
  // and would fail this for the wrong reason.
  const words = await page.evaluate(async (id) => {
    const { getEngine } = await import("/src/app/services.ts");
    const blocks = await getEngine().pdfCanvasTextBlocks(id, 0);
    const line = blocks
      .flatMap((block) => block.lines)
      .filter((entry) => entry.bounds.width > 60)
      .sort((a, b) => b.bounds.width - a.bounds.width)[0];
    const page1 = await getEngine().pdfCanvasPage(id, 0);
    return line ? { bounds: line.bounds, width: page1.width, height: page1.height } : null;
  }, documentId);
  if (!words) throw new Error("the page reports no line of text wide enough to mark");
  const sheetBox = await page.locator(".page").boundingBox();
  const onSheet = (x, y) => ({
    x: sheetBox.x + (x / words.width) * sheetBox.width,
    y: sheetBox.y + (y / words.height) * sheetBox.height,
  });
  const middle = words.bounds.top + words.bounds.height / 2;
  await drag(
    onSheet(words.bounds.left + 2, middle),
    onSheet(words.bounds.left + words.bounds.width - 2, middle),
    { steps: 8 },
  );
  await settled();
  const highlights = (await elements()).filter((e) => e.annotationKind === "Highlight");
  check(highlights.length === highlightsBefore + 1, `the highlight was drawn (${highlights.length} on the page)`);
  const highlight = highlights.at(-1);
  const asHex = (color) =>
    `#${[color.red, color.green, color.blue]
      .map((value) => Math.round(value * 255).toString(16).padStart(2, "0"))
      .join("")}`;
  if (highlight?.style) {
    check(
      asHex(highlight.style.color) === wanted.toLowerCase(),
      `it is the colour that was chosen: wanted ${wanted}, got ${asHex(highlight.style.color)}`,
    );
  } else {
    check(false, "the highlight reported a style to check its colour against");
  }

  // ---- 4. what was drawn stays until the page catches up -----------------
  console.log("");
  console.log("a shape does not blink out while the page is redrawn");
  await arm("Draw", "Rectangle");
  // Watch every frame from before the release until the page has caught up.
  // Sampling once after the release races the redraw: the blink being looked
  // for is a frame where the page is still being redrawn and nothing of the
  // shape is drawn, and only a per-frame record can rule that out.
  await page.evaluate(() => {
    const frames = [];
    globalThis.__frames = frames;
    const sheet = document.querySelector(".page");
    const sample = () => {
      frames.push({
        busy: sheet?.getAttribute("aria-busy") === "true",
        shapes: document.querySelectorAll(".page .drawing-stroke, .page .drawing-box, .page .redaction").length,
      });
      if (frames.length < 600) requestAnimationFrame(sample);
    };
    requestAnimationFrame(sample);
  });
  const corner = await at(0.45, 0.8);
  await page.mouse.move(corner.x, corner.y);
  await page.mouse.down();
  const far = await at(0.65, 0.88);
  await page.mouse.move(far.x, far.y, { steps: 10 });
  const marked = await page.evaluate(() => globalThis.__frames.length);
  await page.mouse.up();
  await settled();
  await page.waitForTimeout(250);
  const frames = await page.evaluate((from) => globalThis.__frames.slice(from), marked);
  const held = frames.filter((frame) => frame.shapes > 0);
  const blankWhileBusy = frames.filter((frame) => frame.busy && frame.shapes === 0);
  // The invariant the fix is for: the shape does not vanish the instant the
  // pointer lifts. How long the redraw takes is the machine's business: what
  // matters is that the shape is still there while it happens.
  check(
    held.length > 0,
    `the rectangle stayed on screen after the release (${held.length} of ${frames.length} frames drew it)`,
  );
  check(
    blankWhileBusy.length === 0,
    `and was never missing while the page was being redrawn (${blankWhileBusy.length} blank frames)`,
  );
  await page.waitForFunction(
    () => document.querySelectorAll(".page .drawing-stroke, .page .drawing-box").length === 0,
    undefined,
    { timeout: 10_000 },
  );
  check(true, "and it is taken down once the page itself shows it");

  // ---- 5. a picture keeps its proportions --------------------------------
  console.log("");
  console.log("a picture dropped into a box dragged by hand");
  await arm("Insert", "Image");
  // A 200x100 picture, 2:1, into a box that is nothing like 2:1.
  const picture = await page.evaluate(async () => {
    const canvas = document.createElement("canvas");
    canvas.width = 200;
    canvas.height = 100;
    const context = canvas.getContext("2d");
    context.fillStyle = "#3366cc";
    context.fillRect(0, 0, 200, 100);
    const blob = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
    return [...new Uint8Array(await blob.arrayBuffer())];
  });
  const pictureFile = path.join(paths.webRoot, "node_modules", ".try-marks.png");
  await writeFile(pictureFile, Buffer.from(picture));
  const imagesBefore = (await elements()).filter((e) => e.kind === "image").length;
  const chooser = page.waitForEvent("filechooser");
  await drag(await at(0.1, 0.55), await at(0.3, 0.78));
  await (await chooser).setFiles(pictureFile);
  await settled();
  const images = (await elements()).filter((e) => e.kind === "image");
  check(images.length === imagesBefore + 1, `the picture was placed (${images.length} on the page)`);
  const placed = images.at(-1);
  if (placed) {
    const aspect = placed.bounds.width / placed.bounds.height;
    check(
      Math.abs(aspect - 2) < 0.05,
      `it kept its own 2:1 proportions: ${placed.bounds.width.toFixed(1)} x ` +
        `${placed.bounds.height.toFixed(1)} is ${aspect.toFixed(2)}:1`,
    );
  }
  // The frame that said where it was going has to come down once it is there,
  // or it sits over the picture it was standing in for. It is taken down on
  // the render after the page reports itself drawn, so this waits rather than
  // reading once: reading once fails on a machine that is a tick behind.
  const frameLeft = await page
    .waitForFunction(
      () => document.querySelectorAll(".page .drawing-box, .page .drawing-stroke").length === 0,
      undefined,
      { timeout: 5000 },
    )
    .then(() => 0)
    .catch(async () =>
      page.evaluate(() => document.querySelectorAll(".page .drawing-box, .page .drawing-stroke").length),
    );
  check(frameLeft === 0, `the frame came down once the picture was on the page (${frameLeft} left)`);

  if (keep) {
    await mkdir(keep, { recursive: true });
    await page.screenshot({ path: path.join(keep, "marks.png"), fullPage: true });
    console.log(`\nscreenshot in ${keep}`);
  }

  console.log("");
  if (problems.length > 0) {
    console.log(`the page reported ${problems.length} error(s):`);
    for (const problem of problems.slice(0, 10)) console.log(`  ${problem}`);
  }
  console.log(failures.length === 0 ? "all checks passed" : `${failures.length} check(s) failed`);
} finally {
  await browser.close();
  await server.close();
}

process.exit(failures.length === 0 ? 0 : 1);
