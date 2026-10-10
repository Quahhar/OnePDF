/**
 * Publishing: every page of the site drawn to HTML ahead of time, so search
 * engines, link previews and visitors on slow connections get the whole page
 * before any script has run. Used only by `scripts/build-site.mjs`.
 */

import { StrictMode } from "react";
import { renderToString } from "react-dom/server";

import { App } from "./app/App";
import { loadLocale, localeInfo, locales, setLocale } from "./i18n";
import { headFor, shareImagePath, sitemapXml } from "./site/head";
import {
  allPublishedPages,
  isWritten,
  loadSiteText,
  localeOfPage,
  notFound,
  pathOf,
  publishedPages,
  tools,
  versionsOf,
  type SitePage,
} from "./site/pages";
import { site } from "./site/site";

export interface RenderedPage {
  /** What the build records the page's changes by: its slug, `""` for the home page, `es/merge-pdf` in another language. */
  slug: string;
  /** Its language, as `<html lang>` gives it. */
  lang: string;
  /** Whether it is in English, the language the service worker keeps every page of. */
  english: boolean;
  /** Whether it is written in the other languages too, so a visitor may be sent to theirs. */
  translated: boolean;
  /** The path the page is published at: `/`, `/merge-pdf`, `/404`. */
  path: string;
  /** Other addresses that should lead here. */
  aliases: readonly string[];
  head: string;
  body: string;
  indexable: boolean;
  /** The picture its shared link shows, which must be published with it; `null` for none. */
  shareImage: string | null;
}

function render(page: SitePage): RenderedPage {
  const language = localeOfPage(page);
  // Every word on the page in its language: the site's and the app's.
  setLocale(language);
  return {
    slug: language === "en" ? page.slug : `${language}/${page.slug}`,
    lang: localeInfo[language].tag,
    english: language === "en",
    translated: versionsOf(page).length > 1,
    path: page.kind === "notFound" ? "/404" : pathOf(page),
    aliases: page.kind === "tool" || page.kind === "article" ? page.aliases : [],
    head: headFor(page),
    body: renderToString(
      <StrictMode>
        <App page={page} />
      </StrictMode>,
    ),
    indexable: isWritten(page),
    shareImage: isWritten(page) && site.shareImages ? shareImagePath(page) : null,
  };
}

/** Fetch every language's words, which drawing every page needs. */
export async function loadEverything(): Promise<void> {
  await Promise.all(locales.flatMap((language) => [loadLocale(language), loadSiteText(language)]));
}

/** Every page in every language, and the missing page. {@link loadEverything} first. */
export function renderSite(): RenderedPage[] {
  const pages = [...allPublishedPages(), notFound].map(render);
  setLocale("en");
  return pages;
}

/** The sitemap, each page dated by `changed` (YYYY-MM-DD), given the slug {@link RenderedPage} records it by. */
export function renderSitemap(changed: (slug: string) => string): string {
  return sitemapXml(allPublishedPages(), (page) => changed(localeOfPage(page) === "en" ? page.slug : `${localeOfPage(page)}/${page.slug}`));
}

export const siteFacts = {
  origin: site.origin,
  name: site.name,
  summary: site.summary,
  themeColor: site.themeColor,
  backgroundColor: site.backgroundColor,
  language: site.language,
  toolCount: tools.length,
  indexNowKey: site.indexNowKey,
};

export { publishedPages, pathOf };
