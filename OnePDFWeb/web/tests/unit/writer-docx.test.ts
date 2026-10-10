/**
 * The writer's Word file, set as PDF by the engine itself: what "Create PDF"
 * does, minus the editor. Each feature the writer offers is checked in the PDF
 * the engine makes of it, not in the XML: a file Word would open and the engine
 * would set wrong is still a broken "Create PDF".
 */

import { readFileSync } from "node:fs";
import { deflateSync } from "node:zlib";
import { beforeAll, describe, expect, it } from "vitest";

import { blankDocument, buildDocx, pageTwips, type WriterDocument } from "../../src/app/writer/docx";
import { crc32 } from "../../src/app/writer/zip";
import * as wasm from "../../src/wasm/engine/engine.js";

type Engine = Record<string, (...args: unknown[]) => unknown>;
const engine = wasm as unknown as Engine;

const FONTS = new URL("../../public/fonts/", import.meta.url);

beforeAll(() => {
  wasm.initSync({ module: readFileSync(new URL("../../src/wasm/engine/engine_bg.wasm", import.meta.url)) });
  // As the engine's worker does in the browser: the faces the site serves.
  (globalThis as { onepdfFetchFontSync?: (url: string) => Uint8Array | undefined }).onepdfFetchFontSync = (url) => {
    try {
      return new Uint8Array(readFileSync(new URL(url)));
    } catch {
      return undefined;
    }
  };
  const manifest = JSON.parse(readFileSync(new URL("manifest.json", FONTS), "utf8")) as { faces: { file: string; languages: string[] }[] };
  engine.installFallbackFonts!(manifest.faces.map((face) => ({ url: new URL(face.file, FONTS).href, languages: face.languages })));
});

/** A PNG of one colour, `width` × `height`. */
function png(width: number, height: number): Uint8Array {
  const chunk = (type: string, data: Uint8Array) => {
    const out = new Uint8Array(12 + data.length);
    const view = new DataView(out.buffer);
    view.setUint32(0, data.length);
    out.set(new TextEncoder().encode(type), 4);
    out.set(data, 8);
    view.setUint32(8 + data.length, crc32(out.subarray(4, 8 + data.length)));
    return out;
  };
  const header = new Uint8Array(13);
  const hv = new DataView(header.buffer);
  hv.setUint32(0, width);
  hv.setUint32(4, height);
  header.set([8, 2, 0, 0, 0], 8);
  const rows = new Uint8Array(height * (1 + width * 3));
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) rows.set([200, 40, 40], y * (1 + width * 3) + 1 + x * 3);
  const parts = [new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", header), chunk("IDAT", deflateSync(rows)), chunk("IEND", new Uint8Array())];
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let at = 0;
  for (const part of parts) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}

async function toPdf(document: WriterDocument) {
  const made = (await engine.officeToPdfDocument!(buildDocx(document))) as { bytes: Uint8Array; notes: string[] };
  const id = (await engine.openDocument!(made.bytes, "pdf", null)) as number;
  try {
    const count = (await engine.pdfCanvasPageCount!(id)) as number;
    const pages = [];
    for (let index = 0; index < count; index++) {
      const page = (await engine.pdfCanvasPage!(id, index)) as {
        width: number;
        height: number;
        text: string;
        elements: { kind: string; annotationKind?: string | null }[];
      };
      pages.push({ width: page.width, height: page.height, text: page.text, kinds: page.elements.map((e) => e.annotationKind ?? e.kind) });
    }
    return { notes: made.notes, pages, bytes: made.bytes };
  } finally {
    await engine.closeDocument!(id);
  }
}

const base = (blocks: WriterDocument["blocks"], extra: Partial<WriterDocument> = {}): WriterDocument => ({
  title: "Test",
  font: "Arial",
  sizePt: 11,
  page: { size: "a4", landscape: false, marginMm: 20 },
  blocks,
  images: new Map(),
  ...extra,
});

describe("a written document, set as PDF by the engine", () => {
  it("keeps the words of every kind of paragraph, in order", async () => {
    const pdf = await toPdf(
      base([
        { kind: "paragraph", style: "title", inlines: [{ text: "Quarterly report" }] },
        { kind: "paragraph", style: "h1", inlines: [{ text: "Summary" }] },
        { kind: "paragraph", style: "normal", inlines: [{ text: "Sales grew by " }, { text: "twelve", bold: true }, { text: " per cent, ", italic: true }, { text: "₦1,250,000", underline: true }] },
        { kind: "paragraph", style: "quote", align: "center", inlines: [{ text: "Ọlá said it first." }] },
        { kind: "paragraph", style: "normal", list: { type: "bullet", level: 0, list: 1 }, inlines: [{ text: "First point" }] },
        { kind: "paragraph", style: "normal", list: { type: "bullet", level: 1, list: 1 }, inlines: [{ text: "Nested point" }] },
        { kind: "paragraph", style: "normal", list: { type: "number", level: 0, list: 2 }, inlines: [{ text: "Step one" }] },
        { kind: "paragraph", style: "normal", list: { type: "number", level: 0, list: 2 }, inlines: [{ text: "Step two" }] },
      ]),
    );
    expect(pdf.pages).toHaveLength(1);
    const text = pdf.pages[0]!.text.replace(/\s+/g, " ");
    for (const words of ["Quarterly report", "Summary", "Sales grew by twelve per cent, ₦1,250,000", "Ọlá said it first.", "First point", "Nested point", "Step one", "Step two"]) {
      expect(text).toContain(words);
    }
    expect(text.indexOf("Summary")).toBeLessThan(text.indexOf("Step two"));
    // The list's own markers: a bullet, and numbers that count.
    expect(text).toMatch(/•\s*First point/);
    expect(text).toMatch(/1\.\s*Step one/);
    expect(text).toMatch(/2\.\s*Step two/);
  });

  it("sets the paper, the way round and the margins asked for", async () => {
    for (const [size, landscape, width, height] of [
      ["a4", false, 595.3, 841.9],
      ["letter", false, 612, 792],
      ["a4", true, 841.9, 595.3],
    ] as const) {
      const pdf = await toPdf(base([{ kind: "paragraph", style: "normal", inlines: [{ text: "Paper" }] }], { page: { size, landscape, marginMm: 25 } }));
      expect(pdf.pages[0]!.width).toBeCloseTo(width, 0);
      expect(pdf.pages[0]!.height).toBeCloseTo(height, 0);
    }
    expect(pageTwips({ size: "a4", landscape: false, marginMm: 25.4 }).margin).toBe(1440);
  });

  it("starts a new page at a page break, and makes blank pages", async () => {
    const pdf = await toPdf(
      base([
        { kind: "paragraph", style: "normal", inlines: [{ text: "Page one" }] },
        { kind: "pageBreak" },
        { kind: "paragraph", style: "normal", inlines: [{ text: "Page two" }] },
      ]),
    );
    expect(pdf.pages).toHaveLength(2);
    expect(pdf.pages[1]!.text).toContain("Page two");
    const blank = await toPdf(blankDocument({ size: "letter", landscape: false, marginMm: 20 }, 3));
    expect(blank.pages).toHaveLength(3);
    expect(blank.pages.every((page) => page.text.trim() === "")).toBe(true);
    expect(blank.pages[0]!.width).toBeCloseTo(612, 0);
  });

  it("keeps a table's cells, and a picture", async () => {
    const pdf = await toPdf(
      base(
        [
          {
            kind: "table",
            rows: [
              [{ header: true, paragraphs: [{ kind: "paragraph", style: "normal", inlines: [{ text: "Item" }] }] }, { header: true, paragraphs: [{ kind: "paragraph", style: "normal", inlines: [{ text: "Price" }] }] }],
              [{ paragraphs: [{ kind: "paragraph", style: "normal", inlines: [{ text: "Paper" }] }] }, { paragraphs: [{ kind: "paragraph", style: "normal", inlines: [{ text: "₦500" }] }] }],
            ],
          },
          { kind: "paragraph", style: "normal", inlines: [{ image: "logo", widthPx: 120 }] },
        ],
        { images: new Map([["logo", { bytes: png(40, 20), type: "png" as const, width: 40, height: 20 }]]) },
      ),
    );
    const text = pdf.pages[0]!.text.replace(/\s+/g, " ");
    for (const cell of ["Item", "Price", "Paper", "₦500"]) expect(text).toContain(cell);
    expect(pdf.pages[0]!.kinds).toContain("image");
  });

  it("makes a link a link", async () => {
    const pdf = await toPdf(
      base([{ kind: "paragraph", style: "normal", inlines: [{ text: "Visit " }, { text: "OnePDF", link: "https://tensoractivity.com/onepdf/" }, { text: " today." }] }]),
    );
    expect(pdf.pages[0]!.text.replace(/\s+/g, " ")).toContain("Visit OnePDF today.");
    const raw = new TextDecoder("latin1").decode(pdf.bytes);
    expect(raw).toContain("tensoractivity.com/onepdf/");
  });

  it("does not let text make broken XML", async () => {
    const pdf = await toPdf(base([{ kind: "paragraph", style: "normal", inlines: [{ text: 'A <b>"tag"</b> & an\u0001 ampersand' }] }]));
    expect(pdf.pages[0]!.text).toContain('A <b>"tag"</b> & an ampersand');
  });
});
