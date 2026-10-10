/**
 * Every language says everything, in its own words, with the same blanks to
 * fill: a missing word shows English under another language's name, and a
 * lost `{name}` shows a sentence with a hole in it.
 */

import { describe, expect, it } from "vitest";

// @ts-expect-error: a plain script, without types of its own.
import { keysInSource, placeholders } from "../../scripts/i18n.mjs";
import { locales, type Catalog } from "../../src/i18n";
import { catalog as de } from "../../src/i18n/ui/de";
import { catalog as es } from "../../src/i18n/ui/es";
import { catalog as fr } from "../../src/i18n/ui/fr";
import { catalog as pt } from "../../src/i18n/ui/pt";
import { text as deSite } from "../../src/site/locales/de";
import { text as esSite } from "../../src/site/locales/es";
import { text as frSite } from "../../src/site/locales/fr";
import { text as ptSite } from "../../src/site/locales/pt";
import { categories, tools, type SiteText } from "../../src/site/pages";

const catalogs: Record<string, Catalog> = { es, pt, fr, de };
const sites: Record<string, SiteText> = { es: esSite, pt: ptSite, fr: frSite, de: deSite };

const keys = [...(keysInSource() as Map<string, string>).keys()];

describe("each language's catalog", () => {
  it("covers every language but English", () => {
    expect(Object.keys(catalogs).sort()).toEqual(locales.filter((each) => each !== "en").sort());
  });

  for (const [language, catalog] of Object.entries(catalogs)) {
    it(`${language} has every word the app shows, and no others`, () => {
      expect(keys.filter((key) => !(key in catalog))).toEqual([]);
      expect(Object.keys(catalog).filter((key) => !keys.includes(key))).toEqual([]);
    });

    it(`${language} keeps every blank to fill`, () => {
      for (const key of keys) {
        const words = catalog[key];
        if (words === undefined) continue;
        expect(words.trim(), key).not.toBe("");
        expect(placeholders(words), `${language}: ${key}`).toEqual(placeholders(key));
      }
    });
  }
});

describe("each language's pages", () => {
  for (const [language, text] of Object.entries(sites)) {
    it(`${language} says something about every tool and every kind of tool`, () => {
      expect(Object.keys(text.tools).sort()).toEqual(tools.map((page) => page.slug).sort());
      expect(Object.keys(text.categories).sort()).toEqual([...categories].sort());
      for (const page of tools) {
        const words = text.tools[page.slug]!;
        expect(words.steps, `${language} ${page.slug}`).toHaveLength(3);
        expect(words.features.length, `${language} ${page.slug}`).toBe(page.features.length);
        expect(words.faq.length, `${language} ${page.slug}`).toBe(page.faq.length);
        expect(words.about.length, `${language} ${page.slug}`).toBe(page.about.length);
        for (const value of [words.name, words.title, words.description, words.h1, words.lead, words.cta, words.action]) {
          expect(value.trim(), `${language} ${page.slug}`).not.toBe("");
        }
      }
    });

    it(`${language} titles and descriptions fit what search results show`, () => {
      const strip = (value: string) => value.replace(/\[\[|\]\]/g, "");
      const all = [text.home, text.faq, ...Object.values(text.tools)];
      for (const page of all) {
        expect(strip(page.title).length, page.title).toBeLessThanOrEqual(70);
        expect(strip(page.description).length, page.description).toBeLessThanOrEqual(165);
      }
    });

    it(`${language} answers "is my file uploaded" the same way for every tool, as English does`, () => {
      // The FAQ page leaves an answer every tool gives to the general
      // questions; it can only do that if the answer is word for word the same.
      for (const page of tools) {
        page.faq.forEach((item, index) => {
          const shared = tools.filter((other) => other.faq.some((theirs) => theirs.a === item.a)).length > 1;
          if (!shared) return;
          const mine = text.tools[page.slug]!.faq[index]!.a;
          const others = tools
            .filter((other) => other !== page)
            .flatMap((other) => other.faq.map((theirs, at) => ({ theirs, at, other })))
            .filter(({ theirs }) => theirs.a === item.a)
            .map(({ at, other }) => text.tools[other.slug]!.faq[at]!.a);
          expect(others.every((answer) => answer === mine), `${language} ${page.slug} #${index}`).toBe(true);
        });
      }
    });
  }
});
