/**
 * What search engines are given: the sitemap, and structured data that names
 * OnePDF's own home, also when the site is published in another site's folder.
 */

import { afterEach, describe, expect, it, vi } from "vitest";

afterEach(() => {
  vi.unstubAllEnvs();
  vi.resetModules();
});

async function siteIn(base: string, origin: string) {
  vi.resetModules();
  vi.stubEnv("BASE_URL", base);
  vi.stubEnv("ONEPDF_ORIGIN", origin);
  const pages = await import("../../src/site/pages");
  const head = await import("../../src/site/head");
  return { ...pages, ...head };
}

const graphOf = (head: string) => {
  const json = /<script type="application\/ld\+json">(.*?)<\/script>/s.exec(head)?.[1];
  return json ? (JSON.parse(json)["@graph"] as Record<string, unknown>[]) : [];
};

describe("the sitemap", () => {
  it("lists every written page, at its canonical address, and nothing else", async () => {
    const { sitemapXml, publishedPages, isWritten, pathOf, home } = await siteIn("/onepdf/", "https://tensoractivity.com");
    const xml = sitemapXml(publishedPages, (page) => (page === home ? "2026-10-03" : "2026-09-30"));
    const locations = [...xml.matchAll(/<loc>(.*?)<\/loc>/g)].map((match) => match[1]);
    const written = publishedPages.filter(isWritten);
    expect(locations).toHaveLength(written.length);
    expect(locations).toContain("https://tensoractivity.com/onepdf/");
    expect(locations).toContain("https://tensoractivity.com/onepdf/create-pdf");
    expect(locations.every((url) => url?.startsWith("https://tensoractivity.com/onepdf/"))).toBe(true);
    for (const page of publishedPages.filter((page) => !isWritten(page))) {
      expect(locations).not.toContain(`https://tensoractivity.com${pathOf(page)}`);
    }
    expect(xml.startsWith('<?xml version="1.0" encoding="UTF-8"?>')).toBe(true);
    // Each page carries its own day, not the build's.
    expect(xml).toContain("<loc>https://tensoractivity.com/onepdf/</loc>\n    <lastmod>2026-10-03</lastmod>");
    expect(xml).toContain("<loc>https://tensoractivity.com/onepdf/create-pdf</loc>\n    <lastmod>2026-09-30</lastmod>");
    expect(pathOf(home)).toBe("/onepdf/");
  });
});

describe("structured data, published in a folder of another site", () => {
  it("names OnePDF's home as its home, not the site holding it", async () => {
    const { headFor, home, toolBySlug } = await siteIn("/onepdf/", "https://tensoractivity.com");
    const graph = graphOf(headFor(home));
    const website = graph.find((node) => node["@type"] === "WebSite");
    const app = graph.find((node) => node["@type"] === "WebApplication");
    expect(website?.url).toBe("https://tensoractivity.com/onepdf/");
    expect(app?.url).toBe("https://tensoractivity.com/onepdf/");
    const organization = graph.find((node) => node["@type"] === "Organization");
    expect(organization?.name).toBe("TensorActivity");
    expect(app?.publisher).toEqual({ "@id": organization?.["@id"] });

    const tool = graphOf(headFor(toolBySlug.get("merge-pdf")!));
    const trail = tool.find((node) => node["@type"] === "BreadcrumbList") as { itemListElement: { item: string }[] } | undefined;
    expect(trail?.itemListElement.map((crumb) => crumb.item)).toEqual([
      "https://tensoractivity.com/onepdf/",
      "https://tensoractivity.com/onepdf/merge-pdf",
    ]);
  });
});
