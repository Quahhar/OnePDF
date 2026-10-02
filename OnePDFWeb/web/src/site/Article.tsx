/** A page of words: the footer's pages, and the page for an address that is not one. */

import { useEffect } from "react";

import { Icon } from "../app/icons";
import type { LibraryEntry } from "../app/library";
import { WithLibrary } from "../app/LibraryNav";
import { isWritten, pathOf, siteBase, type ArticlePage } from "./pages";

/** The library down the side of every page, and its Open file. */
interface Library {
  entries: LibraryEntry[] | null;
  onOpen: () => void;
  busy: boolean;
}

export function Article({ page, ...library }: { page: ArticlePage } & Library) {
  // A link to one group of questions (`/faq#merge-pdf`) arrives before the page
  // is drawn when it is drawn here rather than published, so go to it once it is.
  useEffect(() => {
    const id = decodeURIComponent(window.location.hash.slice(1));
    if (id) document.getElementById(id)?.scrollIntoView();
  }, []);

  return (
    <WithLibrary {...library}>
      <main id="main" className="landing article">
        <nav className="crumbs" aria-label="Breadcrumb">
          <ol>
            <li>
              <a href={`${siteBase}/`}>OnePDF</a>
            </li>
            <li>
              <a href={pathOf(page)} aria-current="page">
                {page.name}
              </a>
            </li>
          </ol>
        </nav>
        <h1>{page.h1}</h1>
        {!isWritten(page) && (
          <p className="article-pending">
            This page is still being written. <a href={`${siteBase}/`}>Back to OnePDF</a>
          </p>
        )}
        {page.sections.map((section) => (
          <section key={section.heading} className="article-section">
            <h2>{section.heading}</h2>
            {section.paragraphs.map((paragraph) => (
              <p key={paragraph}>{paragraph}</p>
            ))}
          </section>
        ))}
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
  return (
    <WithLibrary {...library}>
      <main id="main" className="landing">
        <section className="landing-hero">
          <h1>This page does not exist</h1>
          <p className="landing-lead">
            The address may be mistyped, or the page may have moved. <a href={`${siteBase}/`}>Start from the home page</a>, or pick
            a tool from the list down the side.
          </p>
        </section>
      </main>
    </WithLibrary>
  );
}
