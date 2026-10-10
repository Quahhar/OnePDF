import { useEffect, useRef, useState, type ReactNode } from "react";

import { msg, t } from "../i18n";
import { categories, localSite, pathOf, toolsIn, type SitePage } from "../site/pages";
import { SiteFooter } from "../site/SiteChrome";
import { AccountMenu } from "./AccountMenu";
import { Icon, type IconName } from "./icons";
import { matchesFilter, type LibraryEntry, type LibraryFilter } from "./library";
import { ThemeToggle } from "./theme";

/** The library's lists. Their words are shown through `t()`. */
export const filters: { filter: LibraryFilter; label: string; icon: IconName; empty: string }[] = [
  { filter: "recent", label: msg("Recent"), icon: "clock", empty: msg("Nothing opened yet. Drop a PDF anywhere.") },
  { filter: "starred", label: msg("Starred"), icon: "star", empty: msg("No starred files.") },
  { filter: "scanned", label: msg("Scans"), icon: "scan", empty: msg("No scans yet.") },
  { filter: "signed", label: msg("Signed"), icon: "pen", empty: msg("No signed files yet.") },
];

/** Edit PDF and the list of every tool sit straight under Starred. */
const afterStarred = filters.findIndex((entry) => entry.filter === "starred") + 1;
/** The tools with places of their own above the list, not repeated in it: editing a PDF, and writing one from nothing beside it. */
const placed = new Set(["edit-pdf", "create-pdf"]);

/** The address other pages use for "every tool": the Tools list down the side. */
const TOOLS_ANCHOR = "tools";

/** A phone-width window, where the tools list opens over the page (styles.css). */
const NARROW = "(max-width: 820px)";

/** The query that opens the home screen on one of the library's lists: `/?show=starred`. */
const SHOW = "show";

/** Where a library list is from a page that is not the home screen: the home page in the language in use. */
const filterPath = (filter: LibraryFilter) => {
  const home = pathOf(localSite().home);
  return filter === "recent" ? home : `${home}?${SHOW}=${filter}`;
};

/** The list a home address asks for, if it names one. */
export function filterInAddress(): LibraryFilter | null {
  const asked = new URLSearchParams(window.location.search).get(SHOW);
  return filters.find((entry) => entry.filter === asked)?.filter ?? null;
}

interface Props {
  entries: LibraryEntry[] | null;
  /** On the home screen: the list shown, and how to show another. Elsewhere each list is a link home. */
  filter?: LibraryFilter;
  onFilter?: (filter: LibraryFilter) => void;
  /** The tool page this is, marked where it is listed. */
  current?: string;
  /** The page of the site this is, for the footer's language menu. */
  page?: SitePage;
  onOpen: () => void;
  busy: boolean;
}

/**
 * The library down the side of every page: the lists of files opened here,
 * Edit PDF, and every tool. The same on the home screen, a tool's page and the
 * footer's pages, so moving between them never loses it.
 */
export function LibraryNav({ entries, filter, onFilter, current, onOpen, busy }: Props) {
  const local = localSite();
  const editPdf = local.toolBySlug.get("edit-pdf");
  const createPdf = local.toolBySlug.get("create-pdf");
  // "All tools" from elsewhere lands on `/#tools`: open the list it points at.
  const toolsList = useRef<HTMLDetailsElement>(null);
  // Followed so the phone's tab bar can show Tools as the tab in use.
  const [toolsOpen, setToolsOpen] = useState(false);
  useEffect(() => {
    const reveal = () => {
      if (window.location.hash !== `#${TOOLS_ANCHOR}` || !toolsList.current) return;
      toolsList.current.open = true;
      toolsList.current.scrollIntoView({ block: "nearest" });
    };
    reveal();
    window.addEventListener("hashchange", reveal);
    return () => window.removeEventListener("hashchange", reveal);
  }, []);

  // On a phone the list is a screen over the page, put away by Escape or by
  // the tab bar. Down the side of a wide window it stays open.
  useEffect(() => {
    const away = (event: KeyboardEvent) => {
      const list = toolsList.current;
      if (event.key === "Escape" && list?.open && window.matchMedia(NARROW).matches) list.open = false;
    };
    document.addEventListener("keydown", away);
    return () => document.removeEventListener("keydown", away);
  }, []);
  const showTools = (open: boolean) => {
    if (toolsList.current) toolsList.current.open = open;
  };
  const chosen = () => {
    if (window.matchMedia(NARROW).matches) showTools(false);
  };

  const filterItem = (entry: (typeof filters)[number]) => {
    const count = (entries ?? []).filter((file) => matchesFilter(file, entry.filter)).length;
    const inside = (
      <>
        <Icon name={entry.icon} size={16} />
        <span>{t(entry.label)}</span>
        {count > 0 && <span className="nav-count">{count}</span>}
      </>
    );
    return onFilter ? (
      <button
        key={entry.filter}
        type="button"
        className="nav-item"
        aria-current={filter === entry.filter ? "page" : undefined}
        onClick={() => onFilter(entry.filter)}
      >
        {inside}
      </button>
    ) : (
      <a key={entry.filter} className="nav-item" href={filterPath(entry.filter)}>
        {inside}
      </a>
    );
  };

  return (
    <nav className="home-nav" aria-label={t("Library")}>
      <a className="skip-link" href="#main">
        {t("Skip to content")}
      </a>
      <div className="nav-top">
        <a className="brand" href={pathOf(local.home)}>
          OnePDF
        </a>
      </div>
      <div className="nav-scroll">
        {filters.slice(0, afterStarred).map(filterItem)}
        {[editPdf, createPdf].map(
          (placedPage) =>
            placedPage && (
              <a key={placedPage.slug} className="nav-item" href={pathOf(placedPage)} aria-current={current === placedPage.slug ? "page" : undefined}>
                <Icon name={placedPage.icon} size={16} />
                <span>{placedPage.name}</span>
              </a>
            ),
        )}
        <details ref={toolsList} id={TOOLS_ANCHOR} className="nav-tools" onToggle={(event) => setToolsOpen(event.currentTarget.open)}>
          <summary className="nav-item" aria-current={current && !placed.has(current) && local.toolBySlug.has(current) ? "true" : undefined}>
            <Icon name="grid" size={16} />
            <span>{t("Tools")}</span>
            <span className="nav-chevron">
              <Icon name="down" size={14} />
            </span>
          </summary>
          <div className="nav-tool-groups" onClick={chosen}>
            <div className="tools-sheet-head">
              <h2>{t("All tools")}</h2>
              <button type="button" className="icon-button" aria-label={t("Close")} onClick={() => showTools(false)}>
                <Icon name="close" />
              </button>
            </div>
            {/* A phone has no side panel: its two pages above the list come first here. */}
            <div className="nav-tool-group nav-tool-placed">
              {[editPdf, createPdf].map(
                (placedPage) =>
                  placedPage && (
                    <a key={placedPage.slug} className="nav-item nav-tool" href={pathOf(placedPage)} aria-current={current === placedPage.slug ? "page" : undefined}>
                      <Icon name={placedPage.icon} size={15} />
                      <span>{placedPage.name}</span>
                    </a>
                  ),
              )}
            </div>
            {categories.map((category) => (
              <div key={category} className="nav-tool-group">
                <h6 className="nav-tool-heading">{local.categoryName(category)}</h6>
                {toolsIn(category)
                  // Edit PDF and Create PDF have their own places above the list.
                  .filter((page) => !placed.has(page.slug))
                  .map((page) => (
                    <a
                      key={page.slug}
                      className="nav-item nav-tool"
                      href={pathOf(page)}
                      aria-current={current === page.slug ? "page" : undefined}
                    >
                      <Icon name={page.icon} size={15} />
                      <span>{page.name}</span>
                    </a>
                  ))}
              </div>
            ))}
          </div>
        </details>
        {filters.slice(afterStarred).map(filterItem)}
      </div>
      <button type="button" className="btn btn-primary btn-block" onClick={onOpen} disabled={busy}>
        <Icon name="upload" size={16} />
        {t("Open file")}
      </button>
      {/* A phone's way round, along the foot of the screen where a thumb is:
          the files, opening one, and every tool. */}
      <div className="tabbar">
        {onFilter ? (
          <button
            type="button"
            className="tab"
            aria-current={!toolsOpen ? "page" : undefined}
            onClick={() => {
              showTools(false);
              onFilter("recent");
            }}
          >
            <Icon name="file" size={22} />
            {t("Files")}
          </button>
        ) : (
          <a className="tab" href={pathOf(local.home)}>
            <Icon name="file" size={22} />
            {t("Files")}
          </a>
        )}
        <button type="button" className="tab tab-open" onClick={onOpen} disabled={busy} aria-label={t("Open file")}>
          <Icon name="plus" size={26} />
        </button>
        <button
          type="button"
          className="tab"
          aria-current={toolsOpen || (current !== undefined && local.toolBySlug.has(current)) ? "page" : undefined}
          aria-expanded={toolsOpen}
          onClick={() => showTools(!toolsOpen)}
        >
          <Icon name="grid" size={22} />
          {t("Tools")}
        </button>
      </div>
    </nav>
  );
}

/**
 * A page with the library down its side and the footer below. `children` is
 * the page's `<main>`. The account and the switch to dark are at the top
 * right, where a site's are looked for, not in the library.
 */
export function WithLibrary({ children, page, ...nav }: Props & { children: ReactNode }) {
  return (
    <>
      <div className="home">
        <LibraryNav {...nav} />
        <div className="page-actions">
          <AccountMenu />
          <ThemeToggle />
        </div>
        {children}
      </div>
      <SiteFooter {...(page ? { page } : {})} />
    </>
  );
}
