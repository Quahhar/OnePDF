import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";

import { msg, t } from "../i18n";
import { score } from "./catalog";
import { Icon } from "./icons";

/** The headings things are listed under: English, shown through `t()`. */
export const paletteGroups = [msg("Actions"), msg("Tools"), msg("Files"), msg("Pages")] as const;

/** One thing the command bar can do. */
export interface PaletteItem {
  id: string;
  title: string;
  detail: string;
  /** The heading it is listed under: "Files", "Tools", "Actions". */
  group: (typeof paletteGroups)[number];
  keywords: readonly string[];
  run: () => void;
}

interface Props {
  items: readonly PaletteItem[];
  /** What is listed before anything is typed; everything, when absent. */
  initial?: readonly PaletteItem[];
  /** Rows that depend on what was typed, "Go to page 5", listed first. */
  extra?: (query: string) => PaletteItem[];
  placeholder: string;
  onClose: () => void;
}

/**
 * The command bar: one box that finds a file or a tool by name, over a dimmed
 * screen. Typing narrows the list, the arrows move through it, Enter runs the
 * lit row and Escape closes it.
 */
export function CommandPalette({ items, initial, extra, placeholder, onClose }: Props) {
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const results = useMemo(() => {
    if (query.trim() === "") return [...(initial ?? items)];
    const ranked = items
      .map((item, index) => ({ item, index, rank: score(query, item.title, item.keywords, item.detail) }))
      .filter((match) => match.rank > 0)
      .sort((a, b) => b.rank - a.rank || a.index - b.index)
      .map((match) => match.item);
    return [...(extra?.(query.trim()) ?? []), ...ranked];
  }, [items, initial, extra, query]);

  // Listed under their headings in the order the headings first appear, so
  // the best match's group comes first and a row never sits under the wrong
  // heading.
  const grouped = useMemo(() => {
    const order: string[] = [];
    const byGroup = new Map<string, PaletteItem[]>();
    for (const item of results) {
      if (!byGroup.has(item.group)) {
        order.push(item.group);
        byGroup.set(item.group, []);
      }
      byGroup.get(item.group)!.push(item);
    }
    return order.map((group) => ({ group, items: byGroup.get(group)! }));
  }, [results]);
  const flat = grouped.flatMap((entry) => entry.items);

  useEffect(() => setActive(0), [query]);
  useEffect(() => input.current?.focus(), []);
  useEffect(() => {
    list.current?.querySelector<HTMLElement>(`[data-index="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const run = (item: PaletteItem | undefined) => {
    if (!item) return;
    onClose();
    item.run();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setActive((index) => (flat.length === 0 ? 0 : (index + 1) % flat.length));
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setActive((index) => (flat.length === 0 ? 0 : (index - 1 + flat.length) % flat.length));
    } else if (event.key === "Enter") {
      event.preventDefault();
      run(flat[active]);
    } else if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    }
  };

  let index = -1;
  return (
    <div className="scrim palette-scrim" onMouseDown={onClose}>
      <div
        className="palette"
        role="dialog"
        aria-modal="true"
        aria-label={t("Command bar")}
        onMouseDown={(event) => event.stopPropagation()}
      >
        <label className="palette-input">
          <Icon name="search" />
          <input
            ref={input}
            type="text"
            role="combobox"
            aria-expanded="true"
            aria-controls="palette-results"
            aria-activedescendant={flat[active] ? `palette-${flat[active]!.id}` : undefined}
            aria-label={placeholder}
            placeholder={placeholder}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={onKeyDown}
            spellCheck={false}
            autoComplete="off"
          />
          <kbd className="tag">Esc</kbd>
        </label>
        <div className="palette-results" id="palette-results" role="listbox" ref={list}>
          {flat.length === 0 && <p className="palette-empty">{t("Nothing matches “{query}”.", { query: query.trim() })}</p>}
          {grouped.map((entry) => (
            <div key={entry.group} role="group" aria-label={t(entry.group)}>
              <h6 className="palette-heading">{t(entry.group)}</h6>
              {entry.items.map((item) => {
                index += 1;
                const at = index;
                return (
                  <div
                    key={item.id}
                    id={`palette-${item.id}`}
                    data-index={at}
                    role="option"
                    aria-selected={at === active}
                    className={at === active ? "palette-row palette-row-on" : "palette-row"}
                    onMouseMove={() => setActive(at)}
                    onClick={() => run(item)}
                  >
                    <span className="palette-title">{item.title}</span>
                    <span className="palette-detail">{item.detail}</span>
                    {at === active && (
                      <span className="palette-enter" aria-hidden="true">
                        ↵
                      </span>
                    )}
                  </div>
                );
              })}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
