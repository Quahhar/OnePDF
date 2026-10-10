/**
 * The home screen below the files: what OnePDF is, every tool by what it is
 * for, and why to use it. A visitor who came to open a file never needs to
 * scroll to it; one who arrived from a search finds what the site does, and
 * a search engine finds the words and links it ranks the home page by.
 */

import { Icon } from "../app/icons";
import { t } from "../i18n";
import { categories, localSite, pathOf, toolsIn } from "./pages";

/** "Edit & sign" → "edit-sign": an id for a heading. */
const idOf = (text: string) => text.toLowerCase().replace(/[^a-z]+/g, "-");

export function HomeIntro() {
  const { home, faq, categoryName } = localSite();
  return (
    <section className="home-intro" aria-labelledby="home-intro-title">
      <h1 id="home-intro-title">{home.h1}</h1>
      <p className="home-intro-lead">{home.lead}</p>

      <div id="all-tools" className="home-tools">
        {categories.map((category) => (
          <section key={category} className="home-tool-group" aria-labelledby={`tools-${idOf(category)}`}>
            <h2 id={`tools-${idOf(category)}`}>{categoryName(category)}</h2>
            <ul>
              {toolsIn(category).map((tool) => (
                <li key={tool.slug}>
                  <a href={pathOf(tool)}>
                    <span className="home-tool-icon" aria-hidden="true">
                      <Icon name={tool.icon} size={18} />
                    </span>
                    <span className="home-tool-text">
                      <span className="home-tool-name">{tool.name}</span>
                      <span className="home-tool-lead">{tool.lead}</span>
                    </span>
                  </a>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>

      <h2 className="home-intro-heading">{t("Why OnePDF")}</h2>
      <ul className="landing-features home-reasons">
        {home.reasons.map((reason) => (
          <li key={reason.title}>
            <h3>{reason.title}</h3>
            <p>{reason.body}</p>
          </li>
        ))}
      </ul>
      <p className="landing-more">
        <a href={pathOf(faq)}>{t("Questions about OnePDF")}</a>
      </p>
    </section>
  );
}
