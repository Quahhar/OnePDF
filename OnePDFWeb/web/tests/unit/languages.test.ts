import { describe, expect, it } from "vitest";

import { chooseRecognizers, scriptsOf } from "../../src/ocr/languages";

describe("recognizers for a reader's languages", () => {
  it("finds the scripts languages are written in, taking combined scripts apart", () => {
    expect(scriptsOf(["ja", "en-US", "ru", "zh-Hant", "yo", "not a tag"])).toEqual(["Hani", "Hira", "Kana", "Latn", "Cyrl"]);
    expect(scriptsOf(["ko"])).toEqual(["Hang", "Hani"]);
    expect(scriptsOf(["sr-Latn"])).toEqual(["Latn"]);
  });

  const available = [
    { id: "primary", scripts: { Hani: 15000, Latn: 550, Hira: 86, Kana: 93 } },
    { id: "cyrillic", scripts: { Cyrl: 200, Latn: 60 } },
    { id: "eslav", scripts: { Cyrl: 120, Latn: 60 } },
    { id: "korean", scripts: { Hang: 2000, Latn: 60 } },
  ];

  it("adds, for each script the primary lacks, the recognizer knowing most of it", () => {
    expect(chooseRecognizers(available, "primary", ["Latn", "Cyrl", "Hang", "Hani"])).toEqual(["primary", "cyrillic", "korean"]);
  });

  it("needs nothing more when the primary reads every script", () => {
    expect(chooseRecognizers(available, "primary", ["Latn", "Hani", "Hira"])).toEqual(["primary"]);
  });

  it("skips a script nothing reads", () => {
    expect(chooseRecognizers(available, "primary", ["Arab"])).toEqual(["primary"]);
  });
});
