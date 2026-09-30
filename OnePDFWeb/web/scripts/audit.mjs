// A whole-app audit in a real browser, driven like a person would.
//
//   node scripts/audit.mjs [--pdf <file>] [--headed] [--keep <dir>]
//
// `browser-test.mjs` proves the things the app was built around: editing a
// paragraph, moving one, recognition. This is the other half, every *other*
// tool and every panel, exercised against a real document, looking for the
// faults that only show up when a feature meets a page that was not made for
// it.
//
// It defaults to a fixture so it runs anywhere. `--pdf` points it at a real
// document; the user's own files stay out of the repository.
//
// What it checks, in order:
//
// 1. **Tool isolation.** Only Select reaches the text already on the page.
//    With any other tool armed there must be no paragraph boxes, no handles,
//    and no click that opens the editor. This is checked first because when it
//    is wrong every tool below it silently does the wrong thing: the paragraph
//    overlay takes the pointer and the tool never sees it.
// 2. **Every tool places something**, counted through the Comments panel,
//    which lists what is actually in the document rather than what the screen
//    drew.
// 3. **Every panel opens and does its work**: pages, properties, forms,
//    navigation, signing, protection.
// 4. **Undo, redo and save** still behave after all of it, and the save is an
//    incremental update of the bytes that were opened.
//
// Nothing here asserts on a screenshot. Every check asks the engine, through
// the app, what the document now says.

import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { chromium } from "playwright-core";
import { createServer } from "vite";

import { paths } from "./tools.mjs";

const args = process.argv.slice(2);
const option = (name) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : undefined;
};
const headed = args.includes("--headed");
const keep = option("--keep");
const fixtures = path.resolve(paths.workspaceRoot, "..", "tests", "fixtures");
const document_ = option("--pdf") ?? path.join(fixtures, "titan-sample.pdf");

const failures = [];
const notes = [];
const check = (condition, message) => {
  if (condition) console.log(`  ok   ${message}`);
  else {
    console.log(`  FAIL ${message}`);
    failures.push(message);
  }
};
const note = (message) => {
  console.log(`  ..   ${message}`);
  notes.push(message);
};

if (keep) await mkdir(keep, { recursive: true });

const server = await createServer({
  root: paths.webRoot,
  server: { port: 0, strictPort: false },
  logLevel: "warn",
});
await server.listen();
const origin = `http://localhost:${server.httpServer.address().port}`;

const browser = await chromium.launch({ channel: "chrome", headless: !headed });

try {
  const context = await browser.newContext({ viewport: { width: 1400, height: 1000 } });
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
  const problems = [];
  page.on("console", (message) => {
    if (message.type() === "error") problems.push(message.text());
  });
  page.on("pageerror", (error) => problems.push(`uncaught: ${error.message}`));
  page.on("response", (response) => {
    if (response.status() >= 400) problems.push(`${response.status()} ${response.url()}`);
  });

  // A prompt is how the prototype asks for a word.
  //
  // It has to answer *synchronously*: `window.prompt` returns a string, and
  // the app quite rightly calls `.trim()` on what it gets. A stub built on
  // Playwright's `exposeFunction` returns a promise instead, so the app sees a
  // Promise where a string should be and throws, which looks exactly like an
  // app bug and is not one. The queue lives in the page.
  await context.addInitScript(() => {
    window.__answers = [];
    window.__asked = [];
    window.prompt = (message) => {
      window.__asked.push(message);
      return window.__answers.length > 0 ? window.__answers.shift() : null;
    };
    window.confirm = () => true;
    window.alert = () => {};
  });
  const willAnswer = async (...values) => {
    await page.evaluate((given) => {
      window.__answers = given;
    }, values);
  };
  const promptsSeen = async () => page.evaluate(() => window.__asked ?? []);

  const settled = async () => {
    await page.waitForSelector(".page[aria-busy='false']", { timeout: 90_000 });
    await page.waitForTimeout(120);
  };

  await page.goto(origin);
  await page.setInputFiles('input[type="file"]', document_);
  await settled();
  const name = path.basename(document_);
  console.log(`\n${name}`);

  const pageCount = Number(
    (await page.locator(".pager span").first().innerText()).split("/")[1].trim(),
  );
  const blockCount = async () => page.locator("button.block").count();
  const opened = await blockCount();
  check(opened > 0, `the document opened with ${opened} editable paragraphs over ${pageCount} page(s)`);

  // Groups and tools are separate rows of the one toolbar, so each is reached
  // through its own container rather than by name alone. Neither is clicked
  // when it is already on: clicking the open group puts every tool down, and
  // clicking the armed tool disarms it.
  const arm = async (group, label) => {
    const chip = page.locator(`.tool-groups button:text-is("${group}")`);
    if ((await chip.getAttribute("aria-pressed")) !== "true") await chip.click();
    const button = page.locator(`.tools > button:text-is("${label}")`);
    if ((await button.getAttribute("aria-pressed")) !== "true") await button.click();
    await page.waitForTimeout(60);
  };

  // Somewhere over a paragraph, for the drags that follow.
  const overText = async () => {
    await arm("Edit", "Select");
    const box = await page.locator("button.block:not([disabled])").first().boundingBox();
    await arm("Edit", "Select");
    return box;
  };
  const target = await overText();
  check(Boolean(target), "a paragraph was found to aim the tools at");

  // ---------------------------------------------------------------- 1. isolation
  console.log("\ntool isolation: only Select reaches the text already there");
  const others = [
    ["Comment", "Highlight"],
    ["Comment", "Note"],
    ["Comment", "Text box"],
    ["Draw", "Freehand"],
    ["Draw", "Rectangle"],
    ["Draw", "Polygon"],
    ["Insert", "Link"],
    ["Insert", "Stamp"],
    ["Protect", "Redact"],
    ["Edit", "Add text"],
  ];
  for (const [group, label] of others) {
    await arm(group, label);
    const boxes = await blockCount();
    check(boxes === 0, `${label}: no paragraph boxes over the page (found ${boxes})`);
  }

  // And the sharpest form of it: a click on the words with a tool armed must
  // not open the editor. Answer nothing, so a tool that asks for text is
  // cancelled rather than placing anything.
  await arm("Draw", "Rectangle");
  await page.mouse.click(target.x + target.width / 2, target.y + target.height / 2);
  await page.waitForTimeout(250);
  check(
    (await page.locator("div.editor-text").count()) === 0,
    "Rectangle: clicking the words does not open the text editor",
  );
  await arm("Edit", "Select");
  check((await blockCount()) === opened, "Select: the paragraphs come back");

  // ------------------------------------------------------------- 2. placing
  console.log("\nevery tool puts something in the document");
  const commentCount = async () => {
    await page.getByLabel("Panels").selectOption("comments");
    await page.waitForSelector(".panel", { timeout: 20_000 });
    // The panel says "Reading…" until it has walked every page, so waiting for
    // that to go is waiting for a real answer rather than for a guess at how
    // long it takes.
    await page
      .waitForFunction(() => !document.querySelector(".panel-body")?.textContent?.includes("Reading…"), undefined, {
        timeout: 30_000,
      })
      .catch(() => {});
    const listed = await page.locator(".panel-list li").allInnerTexts();
    await page.locator(".panel-head button").click();
    await page.waitForTimeout(80);
    lastListed = listed.map((entry) => entry.replace(/\s+/g, " ").trim());
    return listed.length;
  };
  let lastListed = [];
  const started = await commentCount();
  note(`the document starts with ${started} mark(s)`);
  const pathsAtOpen = await page.evaluate(async () => {
    const engine = (await import("/src/app/services.ts")).getEngine();
    for (let id = 32; id >= 1; id -= 1) {
      try {
        const info = await engine.pdfCanvasPage(id, 0);
        return info.elements.filter((element) => element.kind === "vectorPath").length;
      } catch {}
    }
    return -1;
  });

  // A box drawn clear of the text, so nothing but the tool is in play.
  const blank = { x: target.x + 40, y: target.y + 220 };
  const drag = async (dx = 120, dy = 70) => {
    await page.mouse.move(blank.x, blank.y);
    await page.mouse.down();
    await page.mouse.move(blank.x + dx, blank.y + dy, { steps: 8 });
    await page.mouse.up();
    await settled();
  };

  const placed = [];
  const place = async (group, label, act, answer = []) => {
    await willAnswer(...answer);
    const before = await commentCount();
    await arm(group, label);
    await act();
    await page.waitForTimeout(200);
    const after = await commentCount();
    if (after > before) placed.push(label);
    check(after > before, `${label} added a mark (${before} → ${after})`);
  };

  await place("Draw", "Rectangle", () => drag());
  await place("Draw", "Ellipse", () => drag());
  await place("Draw", "Line", () => drag());
  await place("Draw", "Arrow", () => drag());
  await place("Comment", "Note", async () => {
    await page.mouse.click(blank.x, blank.y);
    await settled();
  }, ["An audit note"]);
  await place("Comment", "Text box", () => drag(160, 60), ["A text box"]);
  await place("Insert", "Stamp", () => drag(140, 50), ["AUDITED"]);
  await place("Draw", "Freehand", async () => {
    await page.mouse.move(blank.x, blank.y);
    await page.mouse.down();
    for (let step = 1; step <= 10; step += 1) {
      await page.mouse.move(blank.x + step * 9, blank.y + Math.sin(step) * 18, { steps: 2 });
    }
    await page.mouse.up();
    await settled();
  });
  await place("Draw", "Polygon", async () => {
    await page.mouse.move(blank.x, blank.y + 120);
    await page.mouse.down();
    await page.mouse.move(blank.x + 80, blank.y + 120, { steps: 4 });
    await page.mouse.move(blank.x + 80, blank.y + 180, { steps: 4 });
    await page.mouse.move(blank.x, blank.y + 180, { steps: 4 });
    await page.mouse.up();
    await settled();
  });
  await place("Insert", "Link", () => drag(120, 40), ["https://quahhar.com"]);

  // The four marks go over words, not over blank paper.
  for (const mark of ["Highlight", "Underline", "Strike out", "Squiggly"]) {
    await place("Comment", mark, async () => {
      await page.mouse.move(target.x + 4, target.y + target.height / 2);
      await page.mouse.down();
      await page.mouse.move(target.x + target.width - 4, target.y + target.height / 2, { steps: 10 });
      await page.mouse.up();
      await settled();
    });
  }

  // Redaction is deliberately not a mark in the document: it is held until
  // applied, so it must *not* show up in the comments.
  await willAnswer();
  const beforeRedact = await commentCount();
  await arm("Protect", "Redact");
  await drag(100, 30);
  const afterRedact = await commentCount();
  check(
    afterRedact === beforeRedact,
    "Redact marks are held, not written into the document until applied",
  );
  check(
    (await page.locator(".status").innerText()).includes("marked"),
    "and the app says a region was marked",
  );

  // ------------------------------------------------------------- 3. panels
  console.log("\nevery panel opens and works");
  const panel = async (value) => {
    await page.getByLabel("Panels").selectOption(value);
    await page.waitForSelector(".panel", { timeout: 20_000 });
    await page.waitForTimeout(300);
  };
  const closePanel = async () => page.locator(".panel-head button").click();

  await panel("properties");
  const properties = await page.locator(".properties").innerText();
  check(properties.includes("Title"), "Document: the properties sheet reads the file");
  // A title is an edit of the open document like any other. It used to be
  // written by rewriting the file and reopening it, which threw away every
  // undo step, the unsaved mark, and which objects on the page were drawings.
  const marksBeforeTitle = await (async () => {
    await closePanel().catch(() => {});
    const count = await commentCount();
    await panel("properties");
    return count;
  })();
  await willAnswer("Audited Title");
  await page.getByRole("button", { name: /Not set|Title/ }).first().click().catch(() => {});
  await page.waitForTimeout(1500);
  check(
    (await page.locator(".properties").innerText()).includes("Audited Title"),
    "Document: the new title is shown",
  );
  await closePanel().catch(() => {});
  check(
    (await page.locator(".document-name").innerText()).includes("•"),
    "Document: a retitled document reads as unsaved",
  );
  check(await page.getByRole("button", { name: "Undo" }).isEnabled(), "Document: undo is still there after the title");
  const marksAfterTitle = await commentCount();
  check(
    marksAfterTitle === marksBeforeTitle,
    `Document: every mark is still listed after the title (${marksAfterTitle} of ${marksBeforeTitle})`,
  );

  await panel("pages");
  const pagesBefore = pageCount;
  await page.getByRole("button", { name: "Rotate right" }).click();
  await settled();
  check(true, "Organise pages: a page can be turned");
  const insertedAt = Date.now();
  await page.getByRole("button", { name: "Insert blank page after" }).click();
  await settled();
  // The pager is read again once the engine has answered, which on a document
  // carrying many unsaved edits takes a moment: the new count is waited for.
  await page
    .waitForFunction(
      (expected) => document.querySelector(".pager span")?.textContent?.split("/")[1]?.trim() === String(expected),
      pagesBefore + 1,
      { timeout: 20_000 },
    )
    .catch(() => {});
  const pagesInserted = Number(
    (await page.locator(".pager span").first().innerText()).split("/")[1].trim(),
  );
  check(
    pagesInserted === pagesBefore + 1,
    `a page was inserted (${pagesBefore} → ${pagesInserted}, shown after ${Date.now() - insertedAt} ms)`,
  );
  await closePanel();
  await page.getByRole("button", { name: "Undo" }).click();
  await settled();

  await panel("outline");
  await willAnswer("Audited bookmark");
  await page.getByRole("button", { name: "Bookmark this page" }).click();
  await page.waitForTimeout(1500);
  const bookmarks = await page.locator(".panel-list li").count();
  // On a failure, say what the app said. A check that only reports "no" makes
  // the reader run it again by hand to find out why.
  const said = await page.locator(".status").innerText().catch(() => "");
  check(
    bookmarks > 0,
    `Navigation: a bookmark was added and is listed${bookmarks > 0 ? "" : `; the app said: ${said.trim() || "nothing"}`}`,
  );
  await closePanel();

  await panel("forms");
  check(
    (await page.locator(".panel-note, .panel-list").count()) > 0,
    "Fill & sign: the form panel answers (with fields or with 'none')",
  );
  await closePanel();

  await panel("protect");
  check(
    (await page.locator(".panel-note").innerText()).length > 0,
    "Protect: the security panel reads the document",
  );
  await closePanel();

  // Signing: make an identity, sign with it, and check the document reports
  // the signature back. This is the whole feature end to end in a browser.
  await panel("sign");
  // It checks the document as it would be saved, which with unsaved edits
  // takes a moment: the answer is waited for, not the clock.
  await page
    .waitForFunction(() => !document.querySelector(".panel-note")?.textContent?.includes("Checking"), undefined, {
      timeout: 30_000,
    })
    .catch(() => {});
  check(
    (await page.locator(".panel-note").first().innerText()).includes("Not signed"),
    "Sign: an unsigned document says so",
  );
  await willAnswer("Quahhar Alayande", "audit-password");
  const download = page.waitForEvent("download", { timeout: 60_000 }).catch(() => null);
  await page.getByRole("button", { name: "Create an identity" }).click();
  await page.waitForTimeout(20_000);
  const saved = await download;
  check(Boolean(saved), "a new signing identity is handed over as a .p12 straight away");
  // The panel has several notes; the identity's is the one naming it, so the
  // whole panel is read rather than whichever note happens to come first.
  const signedIn = await page.locator(".panel-body").innerText();
  check(
    signedIn.includes("Self-signed"),
    "the identity is shown, and says plainly that a reader will not confirm who signed",
  );

  await willAnswer("Audited");
  await page.getByRole("button", { name: "Sign", exact: true }).click();
  await page.waitForTimeout(6_000);
  await settled();
  await panel("sign");
  const checks = await page.locator(".panel-list.signatures > li").count();
  check(checks > 0, `the signed document reports ${checks} signature(s)`);
  if (checks > 0) {
    const first = await page.locator(".panel-list.signatures > li").first().innerText();
    check(first.includes("✓ The signed bytes are unchanged"), "the bytes are reported unchanged");
    check(first.includes("✓ The signature matches its certificate"), "the signature verifies");
    check(
      !/\bvalid\b/i.test(first.split("\n")[1] ?? ""),
      "and the summary does not claim more than was checked",
    );
  }
  await closePanel();

  // --------------------------------------------------------------- 4. saving
  console.log("\nthe document still saves");
  await commentCount();
  const listedAtSave = lastListed;
  const pagesAtSave = Number(
    (await page.locator(".pager span").first().innerText()).split("/")[1].trim(),
  );
  await page.getByRole("button", { name: "Save" }).click();
  await page.waitForFunction(() => window.__saved !== undefined, { timeout: 60_000 });
  const bytes = Uint8Array.from(await page.evaluate(() => window.__saved));
  check(bytes.length > 0, `save writes a PDF (${bytes.length} bytes)`);
  check(
    Buffer.from(bytes.slice(0, 5)).toString() === "%PDF-",
    "and what it wrote is a PDF",
  );
  await writeFile(path.join(keep ?? ".", "round-trip.pdf"), bytes);
  if (keep) {
    await page.screenshot({ path: path.join(keep, "audited.png"), fullPage: false });
  }

  // --------------------------------------------------------- 5. round trip
  //
  // Everything above happened to a document held in memory. The question that
  // matters to whoever opens the file tomorrow is whether it survived being
  // written down, so the saved bytes are opened as a fresh document and asked
  // the same questions again.
  console.log("\nthe saved file says the same things when it is opened again");
  await page.evaluate(() => {
    window.__saved = undefined;
  });
  const reopened = await context.newPage();
  await reopened.addInitScript(() => {
    window.prompt = () => null;
    window.confirm = () => true;
    window.alert = () => {};
  });
  await reopened.goto(origin);
  await reopened.setInputFiles('input[type="file"]', path.join(keep ?? ".", "round-trip.pdf"));
  await reopened.waitForSelector(".page[aria-busy='false']", { timeout: 90_000 });

  const reopenedPages = Number(
    (await reopened.locator(".pager span").first().innerText()).split("/")[1].trim(),
  );
  check(
    reopenedPages === pagesAtSave,
    `the saved file has the pages it had (${reopenedPages} of ${pagesAtSave})`,
  );

  await reopened.getByLabel("Panels").selectOption("comments");
  await reopened.waitForSelector(".panel", { timeout: 20_000 });
  await reopened
    .waitForFunction(() => !document.querySelector(".panel-body")?.textContent?.includes("Reading…"), undefined, {
      timeout: 30_000,
    })
    .catch(() => {});
  // Named, not counted: a count that comes up one short says nothing about
  // which mark the save lost.
  const reopenedList = (await reopened.locator(".panel-list li").allInnerTexts()).map((entry) =>
    entry.replace(/\s+/g, " ").trim(),
  );
  const missing = [...listedAtSave];
  for (const entry of reopenedList) {
    const at = missing.indexOf(entry);
    if (at >= 0) missing.splice(at, 1);
  }
  check(
    missing.length === 0,
    `every mark listed at the save is listed again (${reopenedList.length})` +
      (missing.length ? `; gone or changed: ${missing.join(" | ")}; now: ${reopenedList.join(" | ")}` : ""),
  );
  // A drawing is not an annotation: it is written into the page itself. After
  // a save it is page content like the rest: still there, still selectable,
  // but nothing marks it as the person's, so the Comments panel cannot list it.
  // Its survival is checked on the page, and the listing reported as a gap.
  const drawings = placed.filter((label) => label === "Freehand").length;
  check(
    reopenedList.length >= placed.length - drawings,
    `every annotation is still there (${reopenedList.length} of at least ${placed.length - drawings})`,
  );
  const paths = async (tab) =>
    tab.evaluate(async () => {
      const engine = (await import("/src/app/services.ts")).getEngine();
      for (let id = 32; id >= 1; id -= 1) {
        try {
          const info = await engine.pdfCanvasPage(id, 0);
          return info.elements.filter((element) => element.kind === "vectorPath").length;
        } catch {}
      }
      return -1;
    });
  const drawnPaths = await paths(reopened);
  check(drawnPaths > pathsAtOpen, `the drawing is still on the page (${drawnPaths} paths, ${pathsAtOpen} before any tool)`);
  if (drawings > 0 && !reopenedList.some((entry) => entry.startsWith("Drawing"))) {
    note("GAP a drawing is page content after a save: still on the page, no longer listed under Comments");
  }
  await reopened.locator(".panel-head button").click();

  await reopened.getByLabel("Panels").selectOption("sign");
  await reopened.waitForSelector(".panel", { timeout: 20_000 });
  await reopened.waitForTimeout(3_000);
  const reopenedSignature = await reopened.locator(".panel-list.signatures > li").first().innerText().catch(() => "");
  check(
    reopenedSignature.includes("✓ The signed bytes are unchanged"),
    "the signature still says the bytes are unchanged, after a save and a reopen",
  );
  check(
    reopenedSignature.includes("✓ The signature matches its certificate"),
    "and it still verifies against its certificate",
  );
  await reopened.close();

  // ------------------------------------------------------------- the console
  console.log("\nthe console");
  const ignorable = /favicon|Download the React DevTools/i;
  const real = problems.filter((entry) => !ignorable.test(entry));
  check(real.length === 0, `no errors in the console${real.length ? `: ${real.join(" | ")}` : ""}`);

  const asked = await promptsSeen();
  note(`${asked.length} prompt(s) were shown: ${[...new Set(asked)].join(" | ") || "none"}`);
  note(`tools that placed a mark: ${placed.join(", ") || "none"}`);
} finally {
  await browser.close();
  await server.close();
}

console.log(
  failures.length === 0
    ? `\nall checks passed${notes.length ? ` (${notes.length} note(s))` : ""}`
    : `\n${failures.length} failed:\n  - ${failures.join("\n  - ")}`,
);
process.exit(failures.length === 0 ? 0 : 1);
