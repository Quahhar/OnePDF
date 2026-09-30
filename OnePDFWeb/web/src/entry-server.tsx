/**
 * Publishing: every page of the site drawn to HTML ahead of time, so search
 * engines, link previews and visitors on slow connections get the whole page
 * before any script has run. Used only by `scripts/build-site.mjs`.
 */

import { StrictMode } from "react";
import { renderToString } from "react-dom/server";

import { App } from "./app/App";
import { headFor } from "./site/head";
import { isWritten, notFound, pathOf, publishedPages, tools, type SitePage } from "./site/pages";
import { site } from "./site/site";

export interface RenderedPage {
  /** The path the page is published at: `/`, `/merge-pdf`, `/404`. */
  path: string;
  /** Other addresses that should lead here. */
  aliases: readonly string[];
  head: string;
  body: string;
  indexable: boolean;
}

function render(page: SitePage): RenderedPage {
  return {
    path: page.kind === "notFound" ? "/404" : pathOf(page),
    aliases: page.kind === "tool" || page.kind === "article" ? page.aliases : [],
    head: headFor(page),
    body: renderToString(
      <StrictMode>
        <App page={page} />
      </StrictMode>,
    ),
    indexable: isWritten(page),
  };
}

export function renderSite(): RenderedPage[] {
  return [...publishedPages, notFound].map(render);
}

export const siteFacts = {
  origin: site.origin,
  name: site.name,
  summary: site.summary,
  themeColor: site.themeColor,
  backgroundColor: site.backgroundColor,
  language: site.language,
  toolCount: tools.length,
};

export { publishedPages, pathOf };
