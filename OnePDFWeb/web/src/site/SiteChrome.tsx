/**
 * The footer every page shares. The library and the tools list down the side
 * are `LibraryNav`. Real `<a href>` links throughout: search engines follow
 * links, not buttons.
 */

import { about, contact, enterprise, faq, pathOf, pricing, privacy, siteBase, terms, type ArticlePage } from "./pages";
import { site } from "./site";

interface FooterLink {
  name: string;
  href: string;
  /** Another site's page: opened in a new tab. */
  external?: boolean;
}

const pageLink = (page: ArticlePage): FooterLink => ({ name: page.name, href: pathOf(page) });

/**
 * The footer is short: every tool is one click away in the side panel and
 * Ctrl+K, so it lists only what those do not. Grouped by who is asking: someone
 * deciding whether to use it, someone asking who makes it, someone checking the
 * rules.
 */
const footerGroups: { heading: string; links: FooterLink[] }[] = [
  { heading: "Product", links: [pageLink(pricing), pageLink(enterprise), pageLink(faq)] },
  {
    heading: "Company",
    links: [pageLink(about), pageLink(contact), { name: "LinkedIn", href: site.company.linkedIn, external: true }],
  },
  { heading: "Legal", links: [pageLink(privacy), pageLink(terms)] },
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

export function SiteFooter() {
  const company = { name: site.company.name, href: site.company.url, external: true };
  return (
    <footer className="site-footer">
      <div className="footer-columns">
        <div className="footer-about">
          <a className="site-brand" href={`${siteBase}/`}>
            {site.name}
          </a>
          <p>
            A <FooterAnchor link={company} /> product
          </p>
        </div>
        {footerGroups.map((group) => (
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
      <p className="footer-legal">
        © {new Date().getFullYear()} {site.company.name}
      </p>
    </footer>
  );
}
