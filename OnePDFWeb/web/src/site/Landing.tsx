/**
 * A tool's own page: what it does, one button (or a drop anywhere) to start,
 * and how it works. Kept short: the questions about it are on the FAQ page,
 * and every other tool is in the side panel and Ctrl+K.
 *
 * Rendered to HTML when the site is published, so everything here is in the
 * page before any script runs; the button is the only part that needs one.
 */

import { Icon } from "../app/icons";
import type { LibraryEntry } from "../app/library";
import { WithLibrary } from "../app/LibraryNav";
import { accepts, pathOf, questionsPathOf, type ToolPage } from "./pages";

/** "Merge PDF files" → "merge PDF files"; an acronym keeps its capitals. */
function howTo(page: ToolPage): string {
  const text = page.h1.replace(/:.*$/, "");
  return /^[A-Z][a-z]/.test(text) ? text[0]!.toLowerCase() + text.slice(1) : text;
}

interface Props {
  page: ToolPage;
  onChoose: () => void;
  /** The library down the side, and its Open file. */
  entries: LibraryEntry[] | null;
  onOpen: () => void;
  busy: boolean;
}

export function Landing({ page, onChoose, entries, onOpen, busy }: Props) {
  const input = accepts[page.input];
  const questions = questionsPathOf(page);
  return (
    <WithLibrary entries={entries} current={page.slug} onOpen={onOpen} busy={busy}>
      <main id="main" className="landing">
        <nav className="crumbs" aria-label="Breadcrumb">
          <ol>
            <li>
              <a href="/">OnePDF</a>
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
            <p className="dropzone-note">
              or drop {input.multiple ? `your ${input.noun}` : `a ${input.noun}`} anywhere on this page
            </p>
          </div>
          <p className="landing-private">
            <Icon name="shield" size={16} />
            Private by design: your file is opened on your device and never uploaded.
          </p>
        </section>

        <section className="landing-section" aria-labelledby="how-heading">
          <h2 id="how-heading" className="section-title">
            How to {howTo(page)}
          </h2>
          <ol className="steps">
            {page.steps.map((step, index) => (
              <li key={step.title} id={`step-${index + 1}`} className="step">
                <span className="step-number" aria-hidden="true">
                  {index + 1}
                </span>
                <h3>{step.title}</h3>
                <p>{step.body}</p>
              </li>
            ))}
          </ol>
          {questions && (
            <p className="landing-more">
              <a href={questions}>Questions about {page.name}</a>
            </p>
          )}
        </section>
      </main>
    </WithLibrary>
  );
}
