/**
 * What goes in a page's `<head>`: its title and description, the address
 * search engines should treat as the page's own, the preview other sites show
 * when it is shared, and structured data describing it.
 *
 * Built at publish time into each page's HTML; nothing here runs in the
 * browser.
 */

import { home, isWritten, pathOf, tools, type Question, type SitePage, type ToolPage } from "./pages";
import { absolute, site } from "./site";

const escapeAttribute = (text: string) =>
  text.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

const escapeText = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** JSON for a `<script>` element: nothing in it can close the element. */
const scriptJson = (value: unknown) =>
  JSON.stringify(value).replace(/</g, "\\u003c").replace(/>/g, "\\u003e").replace(/&/g, "\\u0026");

/** Where each page's share picture is published, by slug. */
export const shareImagePath = (page: SitePage): string => `/og/${page.kind === "home" ? "home" : page.kind === "notFound" ? "home" : page.slug}.png`;

export const SHARE_IMAGE = { width: 1200, height: 630 } as const;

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

const application = (name: string, url: string, description: string, features: readonly string[]) => ({
  "@type": "WebApplication",
  name,
  url,
  description,
  applicationCategory: "BusinessApplication",
  applicationSubCategory: "PDF editor",
  operatingSystem: "Any",
  browserRequirements: "Requires a modern web browser with JavaScript and WebAssembly",
  inLanguage: site.language,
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
    application(`${page.name} – ${site.name}`, url, page.description, page.features.map((feature) => feature.title)),
    breadcrumbs([
      { name: site.name, path: "/" },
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
          url: absolute("/"),
          description: page.description,
          inLanguage: site.language,
        },
        application(site.name, absolute("/"), site.summary, tools.map((tool) => tool.name)),
      ];
    case "tool":
      return toolData(page);
    case "article":
      return [
        {
          "@type": "WebPage",
          name: page.h1,
          url: absolute(pathOf(page)),
          description: page.description,
          inLanguage: site.language,
        },
        breadcrumbs([
          { name: site.name, path: "/" },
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
  const image = absolute(shareImagePath(page));
  const imageAlt = page.kind === "tool" ? `${page.name} with ${site.name}` : `${site.name}: ${home.description}`;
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
      `<meta property="og:type" content="website" />`,
      `<meta property="og:site_name" content="${site.name}" />`,
      `<meta property="og:locale" content="${site.locale}" />`,
      `<meta property="og:url" content="${url}" />`,
      `<meta property="og:title" content="${escapeAttribute(page.title)}" />`,
      `<meta property="og:description" content="${escapeAttribute(page.description)}" />`,
      `<meta property="og:image" content="${image}" />`,
      `<meta property="og:image:type" content="image/png" />`,
      `<meta property="og:image:width" content="${SHARE_IMAGE.width}" />`,
      `<meta property="og:image:height" content="${SHARE_IMAGE.height}" />`,
      `<meta property="og:image:alt" content="${escapeAttribute(imageAlt)}" />`,
      `<meta name="twitter:card" content="summary_large_image" />`,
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
