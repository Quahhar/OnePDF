import { useEffect, useState } from "react";

import { t, tn } from "../i18n";
import { HomeIntro } from "../site/HomeIntro";
import { signIn } from "./account";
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
  /** Signed in: the files are the account's, and saved to it. */
  signedIn: boolean;
  /** Files opened on this device while signed out, which could be added to the account. */
  deviceFiles: number;
  onAddDeviceFiles: () => void;
  onKeepOnDevice: (entry: LibraryEntry) => void;
  onSaveToAccount: (entry: LibraryEntry) => void;
  /** A file whose first page has no picture that loads, though this browser holds the file: draw one. */
  onMissingThumbnail: (entry: LibraryEntry) => void;
}

/** Where an account's file is, when that is worth a word on its card. */
function whereItIs(entry: LibraryEntry): { label: string; detail: string; tone: "busy" | "bad" | "device" } | null {
  switch (entry.cloud) {
    // Signed in, every file is in the account unless its card says otherwise.
    case "saved":
      return null;
    case "saving":
      return { label: t("Saving…"), detail: t("Saving to your TensorActivity account"), tone: "busy" };
    case "failed":
      return { label: t("Not saved yet"), detail: entry.cloudProblem ?? t("Not saved to your account yet"), tone: "bad" };
    case "device":
      return { label: t("This device only"), detail: t("Kept on this device only, not in your account"), tone: "device" };
    default:
      return null;
  }
}

/** The picture a card shows: this browser's copy, else the account's, of those that load. */
function picture(entry: LibraryEntry, kept: ReadonlyMap<string, string>, broken: ReadonlySet<string>): string | null {
  return [kept.get(entry.id), entry.thumbnailUrl].find((url): url is string => typeof url === "string" && !broken.has(url)) ?? null;
}

/**
 * The first screen: one box that finds a file or a tool, the files opened
 * before, and the library down the side. A file can also be dropped anywhere:
 * the whole window takes it, not a target that has to be found first. Below
 * it, only the footer: every tool is in the side panel and Ctrl+K.
 */
export function Home({
  entries,
  filter,
  onFilter,
  onOpen,
  onOpenEntry,
  onStar,
  onForget,
  onPalette,
  busy,
  signedIn,
  deviceFiles,
  onAddDeviceFiles,
  onKeepOnDevice,
  onSaveToAccount,
  onMissingThumbnail,
}: Props) {
  const modifierKey = useModifierKey();
  // One object URL per picture kept in this browser, released when the list changes.
  const [kept, setKept] = useState<ReadonlyMap<string, string>>(new Map());
  useEffect(() => {
    const made = new Map<string, string>();
    for (const entry of entries ?? []) if (entry.thumbnail) made.set(entry.id, URL.createObjectURL(entry.thumbnail));
    setKept(made);
    return () => {
      for (const url of made.values()) URL.revokeObjectURL(url);
    };
  }, [entries]);
  // Pictures that would not load. Safari can lose the bytes of a picture kept
  // in its storage while keeping the picture's record, which drew an empty
  // card until the file was opened again: a picture that fails gives way to
  // the account's copy, and a card left with none has one drawn again.
  const [broken, setBroken] = useState<ReadonlySet<string>>(new Set());
  const pictureOf = (entry: LibraryEntry): string | null => picture(entry, kept, broken);
  useEffect(() => {
    for (const entry of entries ?? []) {
      // A picture kept here gets its URL just after the list arrives: not missing meanwhile.
      const pending = entry.thumbnail !== null && !kept.has(entry.id);
      if (!pending && entry.local !== false && picture(entry, kept, broken) === null) onMissingThumbnail(entry);
    }
  }, [entries, kept, broken, onMissingThumbnail]);

  const shown = (entries ?? []).filter((entry) => matchesFilter(entry, filter));
  const current = filters.find((entry) => entry.filter === filter) ?? filters[0]!;

  return (
    <WithLibrary entries={entries} filter={filter} onFilter={onFilter} onOpen={onOpen} busy={busy}>
      <main id="main" className="home-main">
        <section className="hero">
          {/* The page's heading is the one below the files (HomeIntro), which
              says what the site is; this is the app's own question. */}
          <p className="hero-title">{t("What are we opening?")}</p>
          <button type="button" className="command-pill" onClick={onPalette} aria-label={t("Search files or type a tool")}>
            <Icon name="search" size={20} />
            <span className="command-pill-text">{t("Search files or tools")}</span>
            <kbd className="tag">{modifierKey} K</kbd>
          </button>
        </section>

        <section className="recent" aria-label={t(current.label)}>
          <h6 className="eyebrow">{t(current.label)}</h6>
          {!signedIn && (entries?.length ?? 0) > 0 && (
            <p className="session-note">
              {t("Kept in this browser for a day, or until you close it.")}{" "}
              <button type="button" className="link" onClick={() => signIn()}>
                {t("Sign in")}
              </button>{" "}
              {t("to keep your files.")}
            </p>
          )}
          {signedIn && deviceFiles > 0 && (
            <p className="device-files">
              <Icon name="laptop" size={16} />
              <span>
                {tn(
                  "{n} file opened on this device while signed out isn’t in your account.",
                  "{n} files opened on this device while signed out aren’t in your account.",
                  deviceFiles,
                )}
              </span>
              <button type="button" className="link" onClick={onAddDeviceFiles}>
                {t("Add to my account")}
              </button>
            </p>
          )}
          {/* On a phone the library's lists are chips here, not a side panel. */}
          <div className="filter-chips" role="group" aria-label={t("Show")}>
            {filters.map((entry) => (
              <button
                key={entry.filter}
                type="button"
                className="filter-chip"
                aria-pressed={entry.filter === filter}
                onClick={() => onFilter(entry.filter)}
              >
                {t(entry.label)}
              </button>
            ))}
          </div>
          {entries === null ? null : shown.length === 0 ? (
            <>
              <p className="recent-empty">{t(current.empty)}</p>
              {/* A phone has nothing to drop a file from: it gets a button instead. */}
              <div className="empty-state">
                <span className="empty-icon" aria-hidden="true">
                  <Icon name={current.icon} size={28} />
                </span>
                {filter === "recent" ? (
                  <>
                    <p className="empty-title">{t("No files yet")}</p>
                    <p className="empty-text">{t("Open a PDF to start.")}</p>
                    <button type="button" className="btn btn-primary" onClick={onOpen} disabled={busy}>
                      <Icon name="upload" size={16} />
                      {t("Open a PDF")}
                    </button>
                  </>
                ) : (
                  <p className="empty-title">{t(current.empty)}</p>
                )}
              </div>
            </>
          ) : (
            <ul className="file-grid">
              {shown.map((entry) => (
                <li key={entry.id} className="file-card">
                  <button type="button" className="file-open" onClick={() => onOpenEntry(entry)} disabled={busy} title={entry.name}>
                    <span className="file-thumb">
                      {pictureOf(entry) ? (
                        <img
                          src={pictureOf(entry)!}
                          alt=""
                          onError={(event) => {
                            const failed = event.currentTarget.getAttribute("src");
                            if (failed) setBroken((now) => new Set(now).add(failed));
                          }}
                        />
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
                      {tn("{n} page", "{n} pages", entry.pages)} · {whenOpened(entry.openedAt)}
                    </span>
                    {(() => {
                      const where = whereItIs(entry);
                      return where ? (
                        <span className={`file-where file-where-${where.tone}`} title={where.detail}>
                          <Icon name={where.tone === "device" ? "laptop" : "cloud"} size={13} />
                          {where.label}
                        </span>
                      ) : null;
                    })()}
                  </button>
                  <span className="file-actions">
                    <button
                      type="button"
                      className={entry.starred ? "icon-button starred" : "icon-button"}
                      aria-label={entry.starred ? t("Unstar {name}", { name: entry.name }) : t("Star {name}", { name: entry.name })}
                      aria-pressed={entry.starred}
                      onClick={() => onStar(entry)}
                    >
                      <Icon name="star" size={15} filled={entry.starred} />
                    </button>
                    {signedIn && entry.cloud === "saved" && (
                      <button
                        type="button"
                        className="icon-button"
                        aria-label={t("Keep {name} on this device only", { name: entry.name })}
                        title={t("Keep on this device only (removes it from your account)")}
                        onClick={() => onKeepOnDevice(entry)}
                      >
                        <Icon name="laptop" size={15} />
                      </button>
                    )}
                    {signedIn && entry.cloud === "device" && (
                      <button
                        type="button"
                        className="icon-button"
                        aria-label={t("Save {name} to your account", { name: entry.name })}
                        title={t("Save to your account")}
                        onClick={() => onSaveToAccount(entry)}
                      >
                        <Icon name="cloud" size={15} />
                      </button>
                    )}
                    {signedIn && entry.cloud !== "device" ? (
                      <button
                        type="button"
                        className="icon-button"
                        aria-label={t("Delete {name} from your account", { name: entry.name })}
                        title={t("Delete from your account")}
                        onClick={() => onForget(entry)}
                      >
                        <Icon name="trash" size={15} />
                      </button>
                    ) : (
                      <button
                        type="button"
                        className="icon-button"
                        aria-label={t("Remove {name} from this list", { name: entry.name })}
                        title={t("Remove from this list (the file itself is not touched)")}
                        onClick={() => onForget(entry)}
                      >
                        <Icon name="close" size={15} />
                      </button>
                    )}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </section>

        <HomeIntro />
      </main>
    </WithLibrary>
  );
}
