/** A page of words: the footer's pages, and the page for an address that is not one. */

import { useEffect } from "react";

import { Icon } from "../app/icons";
import type { LibraryEntry } from "../app/library";
import { WithLibrary } from "../app/LibraryNav";
import { t } from "../i18n";
import { hrefOf, isWritten, localSite, pathOf, type ArticlePage, type ToolPage } from "./pages";
import { Blocks } from "./RichText";

/** "2026-10-08" → "October 8, 2026". */
const longDate = (day: string) =>
  new Date(`${day}T12:00:00Z`).toLocaleDateString("en-US", { year: "numeric", month: "long", day: "numeric", timeZone: "UTC" });

/** The library down the side of every page, and its Open file. */
interface Library {
  entries: LibraryEntry[] | null;
  onOpen: () => void;
  busy: boolean;
}

export function Article({ page, ...library }: { page: ArticlePage } & Library) {
  const local = localSite();
  // A link to one group of questions (`/faq#merge-pdf`) arrives before the page
  // is drawn when it is drawn here rather than published, so go to it once it is.
  useEffect(() => {
    const id = decodeURIComponent(window.location.hash.slice(1));
    if (id) document.getElementById(id)?.scrollIntoView();
  }, []);

  return (
    <WithLibrary {...library} page={page}>
      <main id="main" className="landing article">
        <nav className="crumbs" aria-label={t("Breadcrumb")}>
          <ol>
            <li>
              <a href={pathOf(local.home)}>OnePDF</a>
            </li>
            {page.guide && (
              <li>
                <a href={hrefOf("guides")}>{t("Guides")}</a>
              </li>
            )}
            <li>
              <a href={pathOf(page)} aria-current="page">
                {page.name}
              </a>
            </li>
          </ol>
        </nav>
        <h1>{page.h1}</h1>
        {page.meta && <p className="article-meta">{page.meta}</p>}
        {page.guide && (
          <p className="article-meta">
            {page.guide.updated ? t("Updated {date}", { date: longDate(page.guide.updated) }) : longDate(page.guide.published)} · <a href={hrefOf("guides")}>{t("All guides")}</a>
          </p>
        )}
        {!isWritten(page) && (
          <p className="article-pending">
            {t("This page is still being written.")} <a href={pathOf(local.home)}>{t("Back to OnePDF")}</a>
          </p>
        )}
        {page.sections.map((section) => (
          <section key={section.heading} className="article-section">
            <h2>{section.href ? <a href={hrefOf(section.href)}>{section.heading}</a> : section.heading}</h2>
            <Blocks blocks={section.paragraphs} />
          </section>
        ))}
        {page.guide && page.guide.tools.length > 0 && (
          <section className="article-section">
            <h2>{t("Tools in this guide")}</h2>
            <ul className="landing-related">
              {page.guide.tools
                .map((slug) => local.toolBySlug.get(slug))
                .filter((tool): tool is ToolPage => tool !== undefined)
                .map((tool) => (
                  <li key={tool.slug}>
                    <a href={pathOf(tool)}>
                      <Icon name={tool.icon} size={16} />
                      {tool.name}
                    </a>
                  </li>
                ))}
            </ul>
          </section>
        )}
        {page.html && <div className="article-legal" dangerouslySetInnerHTML={{ __html: page.html }} />}
        {page.questions?.map((group) => (
          <section key={group.id} id={group.id} className="article-section article-questions">
            <h2>{group.path ? <a href={group.path}>{group.heading}</a> : group.heading}</h2>
            <div className="faq">
              {group.items.map((item) => (
                <details key={item.q} className="faq-item">
                  <summary>
                    <h3>{item.q}</h3>
                    <Icon name="down" size={18} />
                  </summary>
                  <p>{item.a}</p>
                </details>
              ))}
            </div>
          </section>
        ))}
      </main>
    </WithLibrary>
  );
}

export function NotFound(library: Library) {
  const local = localSite();
  return (
    <WithLibrary {...library}>
      <main id="main" className="landing">
        <section className="landing-hero">
          <h1>{t("This page does not exist")}</h1>
          <p className="landing-lead">
            {t("The address may be mistyped, or the page may have moved.")}{" "}
            <a href={pathOf(local.home)}>{t("Start from the home page")}</a>
            {t(", or pick a tool from the list down the side.")}
          </p>
        </section>
      </main>
    </WithLibrary>
  );
}
