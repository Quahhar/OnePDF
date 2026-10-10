/**
 * The footer every page shares. The library and the tools list down the side
 * are `LibraryNav`. Real `<a href>` links throughout: search engines follow
 * links, not buttons.
 */

import { useEffect, useState } from "react";

import { localeInfo, t, type Locale } from "../i18n";
import {
  about,
  appPrivacy,
  contact,
  enterprise,
  guidesPage,
  localSite,
  pathOf,
  pricing,
  privacy,
  siteBase,
  terms,
  versionsOf,
  type ArticlePage,
  type SitePage,
} from "./pages";
import { site } from "./site";

interface FooterLink {
  name: string;
  href: string;
  /** Another site's page: opened in a new tab. */
  external?: boolean;
}

/** A footer page's link, named in the language in use (the page itself may be in English only). */
const pageLink = (page: ArticlePage): FooterLink => ({ name: t(page.name), href: pathOf(page) });

/**
 * The footer is short: every tool is one click away in the side panel and
 * Ctrl+K, so it lists only what those do not. Grouped by who is asking: someone
 * deciding whether to use it, someone asking who makes it, someone checking the
 * rules.
 */
const footerGroups = (): { heading: string; links: FooterLink[] }[] => [
  { heading: t("Product"), links: [pageLink(pricing), pageLink(enterprise), pageLink(guidesPage), pageLink(localSite().faq)] },
  {
    heading: t("Company"),
    links: [pageLink(about), pageLink(contact), { name: "LinkedIn", href: site.company.linkedIn, external: true }],
  },
  { heading: t("Legal"), links: [pageLink(privacy), pageLink(appPrivacy), pageLink(terms)] },
];

function FooterAnchor({ link }: { link: FooterLink }) {
  return link.external ? (
    <a href={link.href} target="_blank" rel="noopener">
      {link.name}
    </a>
  ) : (
    <a href={link.href}>{link.name}</a>
  );
}

/**
 * This year, for the copyright line. A published page holds the year it was
 * built in, and the first render here must match it; the year it is now
 * follows straight after, so a page built last December says this year.
 */
function ThisYear() {
  const [year, setYear] = useState(__BUILD_YEAR__);
  useEffect(() => setYear(new Date().getFullYear()), []);
  return <>{year}</>;
}

/**
 * Remember a language picked from the menu, for a year: the server sends a
 * first visit to the visitor's country's language (README, "Hosting") only
 * while no language has been picked, so a choice is never overruled.
 */
function rememberLanguage(language: Locale) {
  document.cookie = `onepdf_lang=${language}; Path=${siteBase || "/"}; Max-Age=31536000; SameSite=Lax${location.protocol === "https:" ? "; Secure" : ""}`;
}

/**
 * The page in each language it is written in; a page written in English
 * only offers each language's home page instead.
 */
function LanguageMenu({ page }: { page: SitePage }) {
  const versions = versionsOf(page);
  const here = page.locale ?? "en";
  const homes = versionsOf(localSite().home);
  const links = homes.map(({ locale: each, page: localHome }) => ({
    locale: each,
    href: pathOf(versions.find((version) => version.locale === each)?.page ?? localHome),
  }));
  if (links.length < 2) return null;
  return (
    <nav className="footer-languages" aria-label={t("Language")}>
      <ul>
        {links.map((link) => (
          <li key={link.locale}>
            <a
              href={link.href}
              hrefLang={localeInfo[link.locale].tag}
              lang={localeInfo[link.locale].tag}
              aria-current={link.locale === here ? "true" : undefined}
              onClick={() => rememberLanguage(link.locale)}
            >
              {localeInfo[link.locale].name}
            </a>
          </li>
        ))}
      </ul>
    </nav>
  );
}

export function SiteFooter({ page }: { page?: SitePage }) {
  const company = { name: site.company.name, href: site.company.url, external: true };
  const [before, after] = t("A {company} product", { company: "\u0000" }).split("\u0000");
  return (
    <footer className="site-footer">
      <div className="footer-columns">
        <div className="footer-about">
          <a className="site-brand" href={pathOf(localSite().home)}>
            {site.name}
          </a>
          <p>
            {before}
            <FooterAnchor link={company} />
            {after}
          </p>
        </div>
        {footerGroups().map((group) => (
          <nav key={group.heading} className="footer-group" aria-label={group.heading}>
            <h2 className="footer-heading">{group.heading}</h2>
            <ul>
              {group.links.map((link) => (
                <li key={link.href}>
                  <FooterAnchor link={link} />
                </li>
              ))}
            </ul>
          </nav>
        ))}
      </div>
      <div className="footer-bottom">
        <p className="footer-legal">
          © <ThisYear /> {site.company.name}
        </p>
        <LanguageMenu page={page ?? localSite().home} />
      </div>
    </footer>
  );
}
