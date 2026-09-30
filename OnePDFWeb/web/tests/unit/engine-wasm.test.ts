/**
 * The WebAssembly engine, called directly: the generated exports, the values
 * they return against the generated types, and how failures read.
 */

import { readFileSync } from "node:fs";
import { beforeAll, describe, expect, it } from "vitest";

import { engineFunctions, type EngineApi } from "../../src/engine/generated/api";
import * as wasm from "../../src/wasm/engine/engine.js";

type Direct = { [K in keyof EngineApi]: (...args: Parameters<EngineApi[K]>) => ReturnType<EngineApi[K]> | Promise<ReturnType<EngineApi[K]>> };
const engine = wasm as unknown as Direct;

function fixture(name: string): Uint8Array {
  return new Uint8Array(readFileSync(new URL(`../../../../tests/fixtures/${name}`, import.meta.url)));
}

function caught(call: () => unknown): Error & { function?: string } {
  try {
    call();
  } catch (error) {
    return error as Error & { function?: string };
  }
  throw new Error("the call did not fail");
}

beforeAll(() => {
  wasm.initSync({ module: readFileSync(new URL("../../src/wasm/engine/engine_bg.wasm", import.meta.url)) });
});

describe("the engine in WebAssembly", () => {
  it("exports every function the API declares", () => {
    const exported = wasm as unknown as Record<string, unknown>;
    const missing = engineFunctions.filter((name) => typeof exported[name] !== "function");
    expect(missing).toEqual([]);
  });

  it("opens a PDF and reads pages and paragraphs in the declared shapes", () => {
    const id = engine.openDocument(fixture("titan-sample.pdf"), "pdf", null) as number;
    try {
      expect(engine.pdfCanvasPageCount(id)).toBeGreaterThan(0);
      const page = engine.pdfCanvasPage(id, 0) as ReturnType<EngineApi["pdfCanvasPage"]>;
      expect(page.width).toBeGreaterThan(0);
      expect(page.mode).toBe("original");
      const blocks = engine.pdfCanvasTextBlocks(id, 0) as ReturnType<EngineApi["pdfCanvasTextBlocks"]>;
      expect(blocks.length).toBeGreaterThan(0);
      const block = blocks[0]!;
      expect(block.text.length).toBeGreaterThan(0);
      expect(block.elementIds.length).toBeGreaterThan(0);
      // `None` arrives as null, never as a missing key.
      for (const key of ["fontName", "color", "refusal"] as const) {
        expect(key in block).toBe(true);
        expect(block[key]).not.toBeUndefined();
      }
      expect(["left", "center", "right", "justify"]).toContain(block.alignment);
    } finally {
      engine.closeDocument(id);
    }
  });

  it("saves an edit to a page that records when it changed, using the browser's clock", () => {
    const id = engine.openDocument(fixture("titan-lastmodified.pdf"), "pdf", null) as number;
    try {
      const text = engine.fullText(id) as string;
      const at = text.indexOf("Dependent");
      expect(at).toBeGreaterThanOrEqual(0);
      engine.replaceRange(id, at, at + "Dependent".length, "Rewritten");
      const saved = engine.encodeDocument(id) as ReturnType<EngineApi["encodeDocument"]>;
      expect(saved.bytes).toBeInstanceOf(Uint8Array);
      const written = new TextDecoder("latin1").decode(saved.bytes);
      const dates = [...written.matchAll(/\/LastModified\s*\(D:(\d{14})Z\)/g)].map((match) => match[1]!);
      const year = String(new Date().getUTCFullYear());
      expect(dates.some((date) => date.startsWith(year))).toBe(true);
    } finally {
      engine.closeDocument(id);
    }
  });

  it("refuses in the engine's words, naming the function", () => {
    const error = caught(() => engine.openDocument(fixture("titan-encrypted-userpw.pdf"), "pdf", null));
    expect(error.name).toBe("EngineError");
    expect(error.message).toContain("needs a password");
    expect(error.function).toBe("openDocument");

    const id = engine.openDocument(fixture("titan-encrypted-userpw.pdf"), "pdf", "opensesame") as number;
    expect((engine.fullText(id) as string).includes("password")).toBe(true);
    engine.closeDocument(id);
  });

  it("names an argument it cannot read", () => {
    const error = caught(() =>
      engine.openDocument(fixture("titan-sample.pdf"), "spreadsheet" as unknown as "pdf", null),
    );
    expect(error.name).toBe("EngineArgumentError");
    expect(error.message).toContain("`format`");
  });

  it("draws a page to pixels", async () => {
    const page = await engine.renderPdfPage(fixture("titan-sample.pdf"), 0, 0.5);
    expect(page.pixels).toBeInstanceOf(Uint8Array);
    expect(page.pixels.length).toBe(page.width * page.height * 4);
  });
});
