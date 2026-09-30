import { useEffect, useState } from "react";

import { priced } from "../site/site";
import { Icon } from "./icons";
import { useModifierKey } from "./keys";
import { matchesFilter, whenOpened, type LibraryEntry, type LibraryFilter } from "./library";
import { filters, WithLibrary } from "./LibraryNav";

interface Props {
  entries: LibraryEntry[] | null;
  filter: LibraryFilter;
  onFilter: (filter: LibraryFilter) => void;
  onOpen: () => void;
  onOpenEntry: (entry: LibraryEntry) => void;
  onStar: (entry: LibraryEntry) => void;
  onForget: (entry: LibraryEntry) => void;
  onPalette: () => void;
  busy: boolean;
}

/**
 * The first screen: one box that finds a file or a tool, the files opened
 * before, and the library down the side. A file can also be dropped anywhere:
 * the whole window takes it, not a target that has to be found first. Below
 * it, only the footer: every tool is in the side panel and Ctrl+K.
 */
export function Home({ entries, filter, onFilter, onOpen, onOpenEntry, onStar, onForget, onPalette, busy }: Props) {
  const modifierKey = useModifierKey();
  // One object URL per thumbnail, released when the list changes.
  const [thumbs, setThumbs] = useState<ReadonlyMap<string, string>>(new Map());
  useEffect(() => {
    const made = new Map<string, string>();
    for (const entry of entries ?? []) {
      if (entry.thumbnail) made.set(entry.id, URL.createObjectURL(entry.thumbnail));
    }
    setThumbs(made);
    return () => {
      for (const url of made.values()) URL.revokeObjectURL(url);
    };
  }, [entries]);

  const shown = (entries ?? []).filter((entry) => matchesFilter(entry, filter));
  const current = filters.find((entry) => entry.filter === filter) ?? filters[0]!;

  return (
    <WithLibrary entries={entries} filter={filter} onFilter={onFilter} onOpen={onOpen} busy={busy}>
      <main id="main" className="home-main">
        <section className="hero">
          <h1>
            <span className="hero-kicker">{priced("[[Free ]]PDF editor & converter, private by design")}</span>
            What are we opening?
          </h1>
          <button type="button" className="command-pill" onClick={onPalette} aria-label="Search files or type a tool">
            <Icon name="search" size={20} />
            <span className="command-pill-text">Search files or type a tool: “merge”, “sign”, “compress”…</span>
            <kbd className="tag">{modifierKey} K</kbd>
          </button>
          <p className="hero-note">or drop a PDF, a picture or a text file anywhere on this window</p>
        </section>

        <section className="recent" aria-label={current.label}>
          <h6 className="eyebrow">{current.label}</h6>
          {entries === null ? null : shown.length === 0 ? (
            <p className="recent-empty">{current.empty}</p>
          ) : (
            <ul className="file-grid">
              {shown.map((entry) => (
                <li key={entry.id} className="file-card">
                  <button type="button" className="file-open" onClick={() => onOpenEntry(entry)} disabled={busy} title={entry.name}>
                    <span className="file-thumb">
                      {thumbs.get(entry.id) ? (
                        <img src={thumbs.get(entry.id)} alt="" />
                      ) : (
                        <span className="file-skeleton" aria-hidden="true">
                          <span />
                          <span />
                          <span />
                          <span />
                        </span>
                      )}
                    </span>
                    <span className="file-name">{entry.name.replace(/\.pdf$/i, "")}</span>
                    <span className="file-meta">
                      {entry.pages} page{entry.pages === 1 ? "" : "s"} · {whenOpened(entry.openedAt)}
                    </span>
                  </button>
                  <span className="file-actions">
                    <button
                      type="button"
                      className={entry.starred ? "icon-button starred" : "icon-button"}
                      aria-label={entry.starred ? `Unstar ${entry.name}` : `Star ${entry.name}`}
                      aria-pressed={entry.starred}
                      onClick={() => onStar(entry)}
                    >
                      <Icon name="star" size={15} filled={entry.starred} />
                    </button>
                    <button
                      type="button"
                      className="icon-button"
                      aria-label={`Remove ${entry.name} from this list`}
                      title="Remove from this list (the file itself is not touched)"
                      onClick={() => onForget(entry)}
                    >
                      <Icon name="close" size={15} />
                    </button>
                  </span>
                </li>
              ))}
            </ul>
          )}
        </section>
      </main>
    </WithLibrary>
  );
}
