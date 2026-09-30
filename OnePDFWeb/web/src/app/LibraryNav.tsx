import { useEffect, useRef, type ReactNode } from "react";

import { SiteFooter } from "../site/SiteChrome";
import { categories, pathOf, toolBySlug, toolsIn } from "../site/pages";
import { Icon, type IconName } from "./icons";
import { matchesFilter, type LibraryEntry, type LibraryFilter } from "./library";

export const filters: { filter: LibraryFilter; label: string; icon: IconName; empty: string }[] = [
  { filter: "recent", label: "Recent", icon: "clock", empty: "Nothing opened yet. Open a PDF, or drop one anywhere on this window." },
  { filter: "starred", label: "Starred", icon: "star", empty: "Star a file to keep it here. Starred files are never cleared to make room." },
  { filter: "scanned", label: "Scans", icon: "scan", empty: "No scanned files yet. A scan's words can be recognised and then edited." },
  { filter: "signed", label: "Signed", icon: "pen", empty: "No signed files yet." },
];

/** Edit PDF and the list of every tool sit straight under Starred. */
const afterStarred = filters.findIndex((entry) => entry.filter === "starred") + 1;
const editPdf = toolBySlug.get("edit-pdf");

/** The address other pages use for "every tool": the Tools list down the side. */
const TOOLS_ANCHOR = "tools";

/** The query that opens the home screen on one of the library's lists: `/?show=starred`. */
const SHOW = "show";

/** Where a library list is from a page that is not the home screen. */
const filterPath = (filter: LibraryFilter) => (filter === "recent" ? "/" : `/?${SHOW}=${filter}`);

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
  onOpen: () => void;
  busy: boolean;
}

/**
 * The library down the side of every page: the lists of files opened here,
 * Edit PDF, and every tool. The same on the home screen, a tool's page and the
 * footer's pages, so moving between them never loses it.
 */
export function LibraryNav({ entries, filter, onFilter, current, onOpen, busy }: Props) {
  // "All tools" from elsewhere lands on `/#tools`: open the list it points at.
  const toolsList = useRef<HTMLDetailsElement>(null);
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

  const filterItem = (entry: (typeof filters)[number]) => {
    const count = (entries ?? []).filter((file) => matchesFilter(file, entry.filter)).length;
    const inside = (
      <>
        <Icon name={entry.icon} size={16} />
        <span>{entry.label}</span>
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
    <nav className="home-nav" aria-label="Library">
      <a className="skip-link" href="#main">
        Skip to content
      </a>
      <a className="brand" href="/">
        OnePDF
      </a>
      <div className="nav-scroll">
        {filters.slice(0, afterStarred).map(filterItem)}
        {editPdf && (
          <a className="nav-item" href={pathOf(editPdf)} aria-current={current === editPdf.slug ? "page" : undefined}>
            <Icon name={editPdf.icon} size={16} />
            <span>{editPdf.name}</span>
          </a>
        )}
        <details ref={toolsList} id={TOOLS_ANCHOR} className="nav-tools">
          <summary className="nav-item" aria-current={current && current !== editPdf?.slug && toolBySlug.has(current) ? "true" : undefined}>
            <Icon name="grid" size={16} />
            <span>Tools</span>
            <span className="nav-chevron">
              <Icon name="down" size={14} />
            </span>
          </summary>
          {categories.map((category) => (
            <div key={category} className="nav-tool-group">
              <h6 className="nav-tool-heading">{category}</h6>
              {toolsIn(category)
                // Edit PDF has its own place above the list.
                .filter((page) => page.slug !== editPdf?.slug)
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
        </details>
        {filters.slice(afterStarred).map(filterItem)}
      </div>
      <p className="nav-note">Files are opened and kept in this browser. Nothing is uploaded.</p>
      <button type="button" className="btn btn-primary btn-block" onClick={onOpen} disabled={busy}>
        <Icon name="upload" size={16} />
        Open file
      </button>
    </nav>
  );
}

/** A page with the library down its side and the footer below. `children` is the page's `<main>`. */
export function WithLibrary({ children, ...nav }: Props & { children: ReactNode }) {
  return (
    <>
      <div className="home">
        <LibraryNav {...nav} />
        {children}
      </div>
      <SiteFooter />
    </>
  );
}
