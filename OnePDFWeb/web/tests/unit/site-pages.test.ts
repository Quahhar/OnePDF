import { describe, expect, it } from "vitest";

import { headFor } from "../../src/site/head";
import { articles, faq, isWritten, pageForPath, pathOf, privacy, questionsPathOf, tools } from "../../src/site/pages";

/** The structured data in a page's head. */
function graphOf(head: string): Record<string, unknown>[] {
  const json = /<script type="application\/ld\+json">(.*?)<\/script>/s.exec(head)?.[1];
  return json ? (JSON.parse(json) as { "@graph": Record<string, unknown>[] })["@graph"] : [];
}

describe("the footer's pages", () => {
  it("open at their address", () => {
    for (const page of articles) {
      expect(pageForPath(pathOf(page))).toBe(page);
      expect(pageForPath(`${pathOf(page)}/`)).toBe(page);
    }
  });

  // Other spellings are the server's redirects, so each may lead to one page only.
  it("claim no address that is already another page's", () => {
    const addresses = [...tools, ...articles].flatMap((page) => [page.slug, ...page.aliases]);
    expect(new Set(addresses).size).toBe(addresses.length);
  });

  it("keep a page with nothing on it out of search results", () => {
    for (const page of articles.filter((article) => !isWritten(article))) {
      expect(headFor(page)).toContain('content="noindex, follow"');
      expect(headFor(page)).not.toContain("rel=\"canonical\"");
    }
    expect(isWritten(faq)).toBe(true);
    expect(isWritten(privacy)).toBe(true);
    expect(headFor(faq)).toContain("index, follow");
  });
});

describe("the FAQ page", () => {
  const asked = (faq.questions ?? []).flatMap((group) => group.items);

  it("asks every tool's own questions, each once", () => {
    const questions = asked.map((item) => item.q);
    expect(new Set(questions).size).toBe(questions.length);
    for (const page of tools) {
      for (const item of page.faq) {
        const shared = tools.some((other) => other !== page && other.faq.some((theirs) => theirs.a === item.a));
        if (!shared) expect(asked).toContainEqual(item);
      }
    }
  });

  it("is where a tool page's question link lands", () => {
    for (const page of tools) {
      const path = questionsPathOf(page);
      if (path === null) continue;
      const [address, anchor] = path.split("#");
      expect(pageForPath(address!)).toBe(faq);
      expect(faq.questions?.some((group) => group.id === anchor)).toBe(true);
    }
  });

  it("carries the questions it shows, and a tool page no longer does", () => {
    const marked = graphOf(headFor(faq)).find((node) => node["@type"] === "FAQPage") as
      | { mainEntity: { name: string }[] }
      | undefined;
    expect(marked?.mainEntity.map((entity) => entity.name)).toEqual(asked.map((item) => item.q));
    for (const page of tools) expect(graphOf(headFor(page)).some((node) => node["@type"] === "FAQPage")).toBe(false);
  });
});
