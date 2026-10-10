import { createHash } from "node:crypto";

import { describe, expect, it } from "vitest";

import { appPrivacyHtml } from "../../src/site/appPrivacy";
import { headFor } from "../../src/site/head";
import { guides } from "../../src/site/guides";
import {
  appPrivacy,
  articles,
  faq,
  guidesFor,
  guidesPage,
  hrefOf,
  isWritten,
  linksIn,
  pageForPath,
  pathOf,
  privacy,
  publishedPages,
  questionsPathOf,
  toolBySlug,
  tools,
} from "../../src/site/pages";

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

  // Other spellings show the page itself, its canonical link naming the slug,
  // so each may lead to one page only.
  it("claim no address that is already another page's", () => {
    const addresses = [...tools, ...articles].flatMap((page) => [page.slug, ...page.aliases]);
    expect(new Set(addresses).size).toBe(addresses.length);
  });

  it("open at each of their other addresses too", () => {
    for (const page of [...tools, ...articles]) {
      for (const alias of page.aliases) expect(pageForPath(`/${alias}`)).toBe(page);
    }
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

describe("the privacy policies", () => {
  it("keep the phone app's policy at /privacy, and the web's where the app's names it", () => {
    expect(pageForPath(pathOf(appPrivacy))).toBe(appPrivacy);
    expect(pathOf(appPrivacy)).toMatch(/\/privacy$/);
    expect(pathOf(privacy)).toMatch(/\/privacy-policy$/);
    expect(appPrivacyHtml).toContain("tensoractivity.com/onepdf/privacy-policy");
    expect(isWritten(appPrivacy)).toBe(true);
  });

  it("keep the phone app's policy word for word: change this only with the words, and their date", () => {
    const words = appPrivacyHtml.replace(/<[^>]+>/g, " ").split(/\s+/).filter(Boolean).join(" ");
    expect(createHash("sha256").update(words).digest("hex")).toBe("9717ccebcd1bf97e77b858b79b75b8fd74deb3088d32386dfd33dd6cbf86e69d");
  });
});

describe("what search results show", () => {
  const indexed = publishedPages.filter(isWritten);

  // Google cuts a title at about 600 pixels (some 60 characters) and a
  // description at about 160 characters; one too short is often replaced by
  // words Google picks from the page.
  it("gives every page a title and description that fit, and its own", () => {
    for (const page of indexed) {
      expect(page.title.length, page.title).toBeLessThanOrEqual(62);
      expect(page.description.length, page.description).toBeLessThanOrEqual(160);
      if (page !== appPrivacy) expect(page.description.length, page.description).toBeGreaterThanOrEqual(70);
    }
    const titles = indexed.map((page) => page.title);
    const descriptions = indexed.filter((page) => page !== appPrivacy).map((page) => page.description);
    expect(new Set(titles).size).toBe(titles.length);
    expect(new Set(descriptions).size).toBe(descriptions.length);
  });

  it("links only to pages that exist", () => {
    const texts = articles.flatMap((page) =>
      page.sections.flatMap((section) => [
        ...(section.href ? [`[x](${section.href})`] : []),
        ...section.paragraphs.flatMap((block) => (typeof block === "string" ? [block] : block.list)),
      ]),
    );
    const links = texts.flatMap(linksIn);
    expect(links.length).toBeGreaterThan(20);
    for (const [, target] of links) expect(() => hrefOf(target)).not.toThrow();
    expect(() => hrefOf("no-such-page")).toThrow();
  });

  it("lists every guide on the guides page, and from every tool it uses", () => {
    expect(guidesPage.sections.map((section) => section.href)).toEqual(guides.map((guide) => guide.slug));
    for (const guide of guides) {
      expect(guide.guide?.tools.length).toBeGreaterThan(0);
      for (const slug of guide.guide!.tools) {
        const tool = toolBySlug.get(slug);
        expect(tool, `${guide.slug} names the tool ${slug}`).toBeDefined();
        expect(guidesFor(tool!)).toContain(guide);
      }
    }
  });

  it("marks up a guide as an article by OnePDF's maker, dated", () => {
    const article = graphOf(headFor(guides[0]!)).find((node) => node["@type"] === "Article");
    expect(article?.datePublished).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    const organization = graphOf(headFor(guides[0]!)).find((node) => node["@type"] === "Organization");
    expect(article?.author).toEqual({ "@id": organization?.["@id"] });
  });

  it("names the maker on every page that refers to it", () => {
    for (const page of indexed) {
      const graph = graphOf(headFor(page));
      const referred = JSON.stringify(graph).includes('"publisher":{"@id"');
      if (referred) expect(graph.some((node) => node["@type"] === "Organization"), page.slug).toBe(true);
    }
  });
});
