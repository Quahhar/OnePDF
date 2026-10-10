/**
 * A tool's own page: what it does, one button (or a drop anywhere) to start,
 * and how it works. Below them, on a build that shows them
 * (site.toolPageExtras): more about the tool, its features, its questions and
 * the tools to try next. On a build without, the page stays short: the
 * questions are on the FAQ page, and every other tool is in the side panel
 * and Ctrl+K.
 *
 * Rendered to HTML when the site is published, so everything here is in the
 * page before any script runs; the button is the only part that needs one.
 */

import { Icon } from "../app/icons";
import type { LibraryEntry } from "../app/library";
import { WithLibrary } from "../app/LibraryNav";
import { t } from "../i18n";
import { accepts, actionOf, guidesFor, localSite, pathOf, questionsPathOf, type ToolPage } from "./pages";
import { site } from "./site";

interface Props {
  page: ToolPage;
  onChoose: () => void;
  /** The library down the side, and its Open file. */
  entries: LibraryEntry[] | null;
  onOpen: () => void;
  busy: boolean;
}

export function Landing({ page, onChoose, entries, onOpen, busy }: Props) {
  const multiple = accepts[page.input].multiple;
  const questions = questionsPathOf(page);
  const local = localSite();
  const action = actionOf(page);
  return (
    <WithLibrary entries={entries} current={page.slug} onOpen={onOpen} busy={busy} page={page}>
      <main id="main" className="landing">
        <nav className="crumbs" aria-label={t("Breadcrumb")}>
          <ol>
            <li>
              <a href={pathOf(local.home)}>OnePDF</a>
            </li>
            <li>
              <a href={pathOf(page)} aria-current="page">
                {page.name}
              </a>
            </li>
          </ol>
        </nav>

        <section className="landing-hero">
          <span className="landing-icon" aria-hidden="true">
            <Icon name={page.icon} size={30} />
          </span>
          <h1>{page.h1}</h1>
          <p className="landing-lead">{page.lead}</p>
          <div className="dropzone">
            <button type="button" className="btn btn-primary btn-large" onClick={onChoose} disabled={busy}>
              <Icon name="upload" size={20} />
              {page.cta}
            </button>
            <p className="dropzone-note">{multiple ? t("or drop them anywhere") : t("or drop it anywhere")}</p>
          </div>
        </section>

        <section className="landing-section" aria-labelledby="how-heading">
          <h2 id="how-heading" className="section-title">
            {t("How to {action}", { action })}
          </h2>
          <ol className="steps">
            {page.steps.map((step, index) => (
              <li key={step.title} id={`step-${index + 1}`} className="step">
                <span className="step-number" aria-hidden="true">
                  {index + 1}
                </span>
                <h3>{step.title}</h3>
                {site.toolPageExtras && <p>{step.body}</p>}
              </li>
            ))}
          </ol>
          {questions && !site.toolPageExtras && (
            <p className="landing-more">
              <a href={questions}>{t("Questions about {name}", { name: page.name })}</a>
            </p>
          )}
        </section>

        {/* What the page data holds beyond the steps, on a build that shows it
            (site.toolPageExtras): the words a search engine ranks a page by. */}
        {site.toolPageExtras && page.about.length > 0 && (
          <section className="landing-section landing-about" aria-labelledby="about-heading">
            <h2 id="about-heading" className="section-title">
              {t("{name} in your browser", { name: page.name })}
            </h2>
            {page.about.map((paragraph) => (
              <p key={paragraph}>{paragraph}</p>
            ))}
          </section>
        )}
        {site.toolPageExtras && page.features.length > 0 && (
          <section className="landing-section" aria-labelledby="features-heading">
            <h2 id="features-heading" className="section-title">
              {t("Why use OnePDF to {action}", { action })}
            </h2>
            <ul className="landing-features">
              {page.features.map((feature) => (
                <li key={feature.title}>
                  <h3>{feature.title}</h3>
                  <p>{feature.body}</p>
                </li>
              ))}
            </ul>
          </section>
        )}
        {site.toolPageExtras && page.faq.length > 0 && (
          <section className="landing-section" aria-labelledby="questions-heading">
            <h2 id="questions-heading" className="section-title">
              {t("Questions about {name}", { name: page.name })}
            </h2>
            <div className="landing-questions">
              {page.faq.map((item) => (
                <details key={item.q}>
                  <summary>{item.q}</summary>
                  <p>{item.a}</p>
                </details>
              ))}
            </div>
            {questions && (
              <p className="landing-more">
                <a href={questions}>{t("More questions")}</a>
              </p>
            )}
          </section>
        )}
        {site.toolPageExtras && guidesFor(page).length > 0 && (
          <section className="landing-section" aria-labelledby="guides-heading">
            <h2 id="guides-heading" className="section-title">
              {t("Guides")}
            </h2>
            <ul className="landing-guides">
              {guidesFor(page).map((guide) => (
                <li key={guide.slug}>
                  <a href={pathOf(guide)}>{guide.h1}</a>
                  {guide.guide && <p>{guide.guide.summary}</p>}
                </li>
              ))}
            </ul>
          </section>
        )}
        {site.toolPageExtras && page.related.length > 0 && (
          <section className="landing-section" aria-labelledby="related-heading">
            <h2 id="related-heading" className="section-title">
              {t("Related tools")}
            </h2>
            <ul className="landing-related">
              {page.related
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
      </main>
    </WithLibrary>
  );
}
