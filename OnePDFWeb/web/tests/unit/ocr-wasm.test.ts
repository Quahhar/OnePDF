/**
 * The OCR module's JavaScript surface, driven with made-up network outputs:
 * shapes in, shapes out, and a page result the engine's types describe.
 */

import { readFileSync } from "node:fs";
import { beforeAll, describe, expect, it } from "vitest";

import type { TitanPdfOcrPageResult } from "../../src/engine/generated/api";
import type { DetectionSettings, RecognitionSettings } from "../../src/ocr/models";
import * as ocr from "../../src/wasm/ocr/ocr.js";

beforeAll(() => {
  ocr.initSync({ module: readFileSync(new URL("../../src/wasm/ocr/ocr_bg.wasm", import.meta.url)) });
});

const detection: DetectionSettings = {
  limitSideLen: 64,
  limitType: "min",
  maxSideLimit: 4000,
  thresh: 0.3,
  boxThresh: 0.6,
  unclipRatio: 1.5,
  maxCandidates: 1000,
  mean: [0.485, 0.456, 0.406],
  std: [0.229, 0.224, 0.225],
  scale: 1 / 255,
};

const recognition: RecognitionSettings = { imageHeight: 48, baseWidth: 320, maxWidth: 3200, batchSize: 6 };

/** A white 320×96 page with one dark bar, rows 40–55 and columns 32–287. */
function page(): Uint8Array {
  const width = 320;
  const rgba = new Uint8Array(width * 96 * 4).fill(255);
  for (let y = 40; y < 56; y++) {
    for (let x = 32; x < 288; x++) {
      const at = (y * width + x) * 4;
      rgba[at] = rgba[at + 1] = rgba[at + 2] = 10;
    }
  }
  return rgba;
}

/** A detection map for `page()`: rows 42–53, columns 36–283. */
function coreMap(): Float32Array {
  const map = new Float32Array(320 * 96);
  for (let y = 42; y < 54; y++) for (let x = 36; x < 284; x++) map[y * 320 + x] = 0.95;
  return map;
}

describe("the OCR module", () => {
  it("counts a recognizer's characters by script", () => {
    const recognizer = new ocr.Recognizer("test", ["a", "b", "д", "中", "1", " "], undefined);
    expect(recognizer.scripts()).toEqual({ Latn: 2, Cyrl: 1, Hani: 1 });
    recognizer.free();
  });

  it("goes from pixels to a page the engine takes", () => {
    const ocrPage = new ocr.OcrPage(2, page(), 320, 96);
    try {
      const input = ocrPage.detectionInput(detection) as { data: Float32Array; width: number; height: number };
      expect([input.width, input.height]).toEqual([320, 96]);
      expect(input.data).toBeInstanceOf(Float32Array);
      expect(input.data.length).toBe(3 * 320 * 96);

      // A detection map marking the bar's core; grown back out, its box
      // holds the bar with paper all round, as a network's does.
      const map = coreMap();
      expect(ocrPage.readDetection(map, 320, 96, detection)).toBe(1);

      const batches = ocrPage.recognitionBatches(undefined, recognition, 6, 6 * 3 * 48 * 3200) as Array<{
        data: Float32Array;
        width: number;
        height: number;
        lines: Array<{ line: number; scaledWidth: number }>;
      }>;
      expect(batches).toHaveLength(1);
      const batch = batches[0]!;
      expect(batch.lines[0]!.line).toBe(0);
      expect(batch.data.length).toBe(3 * 48 * batch.width);

      // A network output reading "hi yo": blank, h, i, blank, space, y, o over ten steps.
      const dictionary = ["h", "i", "y", "o", " "];
      const classes = dictionary.length + 1;
      const steps = 10;
      const sequence = [1, 1, 2, 0, 5, 5, 3, 4, 0, 0];
      const output = new Float32Array(steps * classes);
      sequence.forEach((cls, step) => (output[step * classes + cls] = 0.9));
      const recognizer = new ocr.Recognizer("test-rec", dictionary, "en");
      ocrPage.readRecognition(recognizer, output, steps, classes, batch.width, batch.lines);
      recognizer.free();
      expect(ocrPage.lineTexts()).toEqual(["hi yo"]);
      expect(ocrPage.lineScores()[0]).toBeCloseTo(0.9);

      const result = ocrPage.result("test-engine") as TitanPdfOcrPageResult;
      expect(result.pageIndex).toBe(2);
      expect([result.imageWidth, result.imageHeight]).toEqual([320, 96]);
      expect(result.engine).toBe("test-engine");
      expect(result.script).toBe("Latn");
      const line = result.blocks[0]!.lines[0]!;
      expect(line.text).toBe("hi yo");
      expect(line.words.map((word) => word.text)).toEqual(["hi", "yo"]);
      // Boxes are measured on the straightened crop, so an edge can land up
      // to a pixel off the page's grid.
      const near = (fraction: number, size: number, pixel: number) => expect(Math.abs(fraction * size - pixel)).toBeLessThanOrEqual(1);
      const [first, second] = line.words;
      near(first!.bounds.left, 320, 32);
      near(second!.bounds.right, 320, 288);
      for (const word of line.words) {
        expect(word.language).toBe("en");
        near(word.bounds.top, 96, 40);
        near(word.bounds.bottom, 96, 56);
      }
    } finally {
      ocrPage.free();
    }
  });

  it("refuses output that does not fit the dictionary", () => {
    const ocrPage = new ocr.OcrPage(0, page(), 320, 96);
    ocrPage.readDetection(coreMap(), 320, 96, detection);
    const [batch] = ocrPage.recognitionBatches(undefined, recognition, 6, 1e9) as Array<{ width: number; lines: unknown }>;
    const recognizer = new ocr.Recognizer("small", ["a"], undefined);
    expect(() => ocrPage.readRecognition(recognizer, new Float32Array(4 * 3), 4, 3, batch!.width, batch!.lines)).toThrow(
      /dictionary/,
    );
    recognizer.free();
    ocrPage.free();
  });
});
