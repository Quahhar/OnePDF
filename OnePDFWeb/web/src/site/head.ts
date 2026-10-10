/**
 * What goes in a page's `<head>`: its title and description, the address
 * search engines should treat as the page's own, the preview other sites show
 * when it is shared, and structured data describing it.
 *
 * Built at publish time into each page's HTML; nothing here runs in the
 * browser.
 */

import { localeInfo, msg, t } from "../i18n";
import { guidesPage, isWritten, localeOfPage, pathOf, siteBase, siteIn, versionsOf, type Question, type SitePage, type ToolPage } from "./pages";
import { absolute, site } from "./site";

const escapeAttribute = (text: string) =>
  text.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

const escapeText = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** JSON for a `<script>` element: nothing in it can close the element. */
const scriptJson = (value: unknown) =>
  JSON.stringify(value).replace(/</g, "\\u003c").replace(/>/g, "\\u003e").replace(/&/g, "\\u0026");

/** Where each page's share picture is published, by slug: in the site's folder, like its pages. */
export const shareImagePath = (page: SitePage): string => {
  const language = localeOfPage(page);
  const folder = language === "en" ? `${siteBase}/og` : `${siteBase}/og/${language}`;
  return `${folder}/${page.kind === "home" || page.kind === "notFound" ? "home" : page.slug}.jpg`;
};

export const SHARE_IMAGE = { width: 1200, height: 630 } as const;

/** What every share picture promises along its foot (scripts/share-images.mjs), shown through `t()`. "Free" only while the site is. */
export const sharePromises = [msg("Free"), msg("Nothing uploaded"), msg("Works in your browser")] as const;

/** The picture a shared link shows until the pages' own are published (site.shareImages). */
const ICON_IMAGE = { path: `${siteBase}/icon-512.png`, type: "image/png", width: 512, height: 512 } as const;

const offer = () =>
  site.free
    ? {
        offers: {
          "@type": "Offer",
          price: "0",
          priceCurrency: "USD",
          availability: "https://schema.org/OnlineOnly",
        },
      }
    : {};

/** Who makes OnePDF: named once, and pointed to by every application node. */
const ORGANIZATION_ID = `${site.company.url}/#organization`;

const organization = () => ({
  "@type": "Organization",
  "@id": ORGANIZATION_ID,
  name: site.company.name,
  url: site.company.url,
  logo: absolute(`${siteBase}/icon-512.png`),
  sameAs: [site.company.linkedIn],
});

/**
 * OnePDF's own home: `/onepdf/` when it is published in TensorActivity's
 * folder. Not `absolute("/")`, which is the root of whatever site holds it:
 * the structured data said OnePDF's home was tensoractivity.com, and its
 * breadcrumbs led there, until 2026-10-03.
 */
const homeUrl = (page: SitePage) => absolute(pathOf(siteIn(localeOfPage(page)).home));

/** The page's language, as structured data names it. */
const languageOf = (page: SitePage) => localeInfo[localeOfPage(page)].tag;

const application = (name: string, url: string, description: string, features: readonly string[], inLanguage: string) => ({
  "@type": "WebApplication",
  name,
  url,
  description,
  publisher: { "@id": ORGANIZATION_ID },
  applicationCategory: "BusinessApplication",
  applicationSubCategory: "PDF editor",
  operatingSystem: "Any",
  browserRequirements: "Requires a modern web browser with JavaScript and WebAssembly",
  inLanguage,
  isAccessibleForFree: site.free,
  featureList: features,
  ...offer(),
});

const questions = (faq: readonly Question[]) => ({
  "@type": "FAQPage",
  mainEntity: faq.map((item) => ({
    "@type": "Question",
    name: item.q,
    acceptedAnswer: { "@type": "Answer", text: item.a },
  })),
});

const breadcrumbs = (trail: readonly { name: string; path: string }[]) => ({
  "@type": "BreadcrumbList",
  itemListElement: trail.map((crumb, index) => ({
    "@type": "ListItem",
    position: index + 1,
    name: crumb.name,
    item: absolute(crumb.path),
  })),
});

function toolData(page: ToolPage): object[] {
  const url = absolute(pathOf(page));
  return [
    application(`${page.name} – ${site.name}`, url, page.description, page.features.map((feature) => feature.title), languageOf(page)),
    // Named here as well as on the home page: a reference to it by its @id
    // is resolved within the page that makes it.
    organization(),
    breadcrumbs([
      { name: site.name, path: pathOf(siteIn(localeOfPage(page)).home) },
      { name: page.name, path: pathOf(page) },
    ]),
    {
      "@type": "HowTo",
      name: page.h1,
      description: page.lead,
      step: page.steps.map((step, index) => ({
        "@type": "HowToStep",
        position: index + 1,
        name: step.title,
        text: step.body,
        url: `${url}#step-${index + 1}`,
      })),
    },
  ];
}

export function structuredData(page: SitePage): object[] {
  switch (page.kind) {
    case "home":
      return [
        {
          "@type": "WebSite",
          name: site.name,
          url: homeUrl(page),
          description: page.description,
          inLanguage: languageOf(page),
          publisher: { "@id": ORGANIZATION_ID },
        },
        application(
          site.name,
          homeUrl(page),
          localeOfPage(page) === "en" ? site.summary : page.description,
          siteIn(localeOfPage(page)).tools.map((tool) => tool.name),
          languageOf(page),
        ),
        organization(),
      ];
    case "tool":
      return toolData(page);
    case "article":
      if (page.guide) {
        const url = absolute(pathOf(page));
        return [
          {
            "@type": "Article",
            headline: page.h1,
            description: page.description,
            url,
            mainEntityOfPage: url,
            datePublished: page.guide.published,
            dateModified: page.guide.updated ?? page.guide.published,
            inLanguage: languageOf(page),
            ...(site.shareImages ? { image: absolute(shareImagePath(page)) } : {}),
            author: { "@id": ORGANIZATION_ID },
            publisher: { "@id": ORGANIZATION_ID },
          },
          organization(),
          breadcrumbs([
            { name: site.name, path: pathOf(siteIn("en").home) },
            { name: guidesPage.name, path: pathOf(guidesPage) },
            { name: page.name, path: pathOf(page) },
          ]),
        ];
      }
      return [
        {
          "@type": "WebPage",
          name: page.h1,
          url: absolute(pathOf(page)),
          description: page.description,
          inLanguage: languageOf(page),
        },
        breadcrumbs([
          { name: site.name, path: pathOf(siteIn(localeOfPage(page)).home) },
          { name: page.name, path: pathOf(page) },
        ]),
        ...(page.questions ? [questions(page.questions.flatMap((group) => group.items))] : []),
      ];
    case "notFound":
      return [];
  }
}

/** The `<head>` elements for a page, as HTML. */
export function headFor(page: SitePage): string {
  const indexable = isWritten(page);
  const url = absolute(pathOf(page));
  const picture = site.shareImages ? { path: shareImagePath(page), type: "image/jpeg", ...SHARE_IMAGE } : ICON_IMAGE;
  const image = absolute(picture.path);
  const language = localeOfPage(page);
  const imageAlt =
    page.kind === "tool" ? t("{name} with OnePDF", { name: page.name }) : `${site.name}: ${siteIn(language).home.description}`;
  // The same page in the other languages it is written in, which search
  // engines then show to readers of each.
  const versions = versionsOf(page);
  const english = versions.find((version) => version.locale === "en");
  const alternates =
    versions.length > 1
      ? [
          ...versions.map(
            (version) => `<link rel="alternate" hreflang="${localeInfo[version.locale].tag}" href="${absolute(pathOf(version.page))}" />`,
          ),
          ...(english ? [`<link rel="alternate" hreflang="x-default" href="${absolute(pathOf(english.page))}" />`] : []),
        ]
      : [];
  const tags = [
    `<title>${escapeText(page.title)}</title>`,
    `<meta name="description" content="${escapeAttribute(page.description)}" />`,
    indexable
      ? `<meta name="robots" content="index, follow, max-image-preview:large, max-snippet:-1" />`
      : `<meta name="robots" content="noindex, follow" />`,
  ];
  if (indexable) {
    tags.push(
      `<link rel="canonical" href="${url}" />`,
      `<meta property="og:type" content="${page.kind === "article" && page.guide ? "article" : "website"}" />`,
      `<meta property="og:site_name" content="${site.name}" />`,
      ...alternates,
      `<meta property="og:locale" content="${localeInfo[language].ogLocale}" />`,
      ...versions
        .filter((version) => version.locale !== language)
        .map((version) => `<meta property="og:locale:alternate" content="${localeInfo[version.locale].ogLocale}" />`),
      `<meta property="og:url" content="${url}" />`,
      `<meta property="og:title" content="${escapeAttribute(page.title)}" />`,
      `<meta property="og:description" content="${escapeAttribute(page.description)}" />`,
      `<meta property="og:image" content="${image}" />`,
      `<meta property="og:image:type" content="${picture.type}" />`,
      `<meta property="og:image:width" content="${picture.width}" />`,
      `<meta property="og:image:height" content="${picture.height}" />`,
      `<meta property="og:image:alt" content="${escapeAttribute(imageAlt)}" />`,
      `<meta name="twitter:card" content="${site.shareImages ? "summary_large_image" : "summary"}" />`,
      `<meta name="twitter:title" content="${escapeAttribute(page.title)}" />`,
      `<meta name="twitter:description" content="${escapeAttribute(page.description)}" />`,
      `<meta name="twitter:image" content="${image}" />`,
      `<meta name="twitter:image:alt" content="${escapeAttribute(imageAlt)}" />`,
    );
    const data = structuredData(page);
    if (data.length > 0) {
      tags.push(
        `<script type="application/ld+json">${scriptJson({ "@context": "https://schema.org", "@graph": data })}</script>`,
      );
    }
  }
  return tags.join("\n    ");
}

/**
 * The sitemap (sitemaps.org protocol 0.9): every page search engines should
 * know, at the address it calls its own, with the day its words last changed.
 * Pages not written yet stay out, as they stay out of search results. Written
 * to `sitemap.xml` beside the pages by scripts/build-site.mjs, and named by
 * the host's robots.txt.
 *
 * `changed` gives each page's day. Not the day of the build: a sitemap whose
 * every date moves on every publish teaches search engines to ignore its
 * dates, and then a page that did change waits to be noticed.
 */
export function sitemapXml(published: readonly SitePage[], changed: (page: SitePage) => string): string {
  const entries = published
    .filter(isWritten)
    .map((page) => {
      const priority = page.kind === "home" ? "1.0" : page.kind === "tool" ? "0.8" : page.kind === "article" && page.guide ? "0.6" : "0.5";
      return `  <url>\n    <loc>${escapeText(absolute(pathOf(page)))}</loc>\n    <lastmod>${changed(page)}</lastmod>\n    <priority>${priority}</priority>\n  </url>`;
    });
  return `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${entries.join("\n")}\n</urlset>\n`;
}
