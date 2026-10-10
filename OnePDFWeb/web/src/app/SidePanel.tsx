/**
 * The side panel: every tool, and, once one is chosen, everything about it.
 *
 * It works the way a page builder's side panel does. The first page lists
 * every tool by what it is for. Choosing one turns the panel into that tool's
 * own page: its choices, its colour, what it needs typed, what the pointer will
 * do. Clicking a paragraph turns it into the paragraph's formatting. The page
 * itself carries nothing but the document, so what is being changed is always
 * in full view, and "back" is always in the same place.
 */

import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";

import type { TitanPdfRedactionRegion } from "../engine/generated/api";
import { t, tn } from "../i18n";
import {
  catalog,
  familyLabel,
  familyTools,
  panelLabel,
  searchCatalog,
  sections,
  toolDescription,
  toolIcon,
  toolLabel,
  type CatalogEntry,
  type PanelName,
  type Target,
} from "./catalog";
import { Icon } from "./icons";
import { palette, colorShelf } from "./palette";
import { PanelBody } from "./Panels";
import type { PanelProps } from "./panelKit";
import { isWorded, pickImage, stampLabels, wordedFields, type PlacementContent } from "./placement";
import { specOf, type Tool, type ToolGroup } from "./tools";

/**
 * "← All tools", at the top of every page but the first. It stays at the top
 * of the panel however far the page below it is scrolled, so the way back is
 * always in the same place.
 */
export function BackLink({ onClick, children }: { onClick: () => void; children?: ReactNode }) {
  return (
    <div className="side-bar">
      <button type="button" className="back-link" onClick={onClick}>
        <Icon name="back" size={16} />
        {children ?? t("All tools")}
      </button>
    </div>
  );
}

/** One tool or page in a grid: its picture over its name. */
function ToolTile({ entry, onOpen, disabled = false }: { entry: CatalogEntry; onOpen: (target: Target) => void; disabled?: boolean }) {
  return (
    <button type="button" className="tool-tile" title={t(entry.description)} onClick={() => onOpen(entry.target)} disabled={disabled}>
      <Icon name={entry.icon} size={20} />
      <span className="tool-tile-label">{t(entry.label)}</span>
    </button>
  );
}

// ---------------------------------------------------------------------------

interface ToolsHomeProps {
  scannedPages: number;
  recognitionBlocked: string | null;
  /** A scan whose text is still to be read: every tool waits for Recognise text. */
  locked: boolean;
  busy: boolean;
  onRecognize: () => Promise<void>;
  onOpen: (target: Target) => void;
}

/** The first page: every tool, grouped by what a person is trying to do. */
export function ToolsHome({ scannedPages, recognitionBlocked, locked, busy, onRecognize, onOpen }: ToolsHomeProps) {
  // Narrows the list in place; Ctrl+K is still the way to reach anything from anywhere.
  const [query, setQuery] = useState("");
  const matches = query.trim() === "" ? null : searchCatalog(query);
  return (
    <div className="side-page">
      <header className="side-head">
        <h4 className="side-title">{t("Tools")}</h4>
      </header>
      {scannedPages > 0 && (
        <div className="callout callout-accent">
          <strong>{tn("{n} scanned page", "{n} scanned pages", scannedPages)}</strong>
          {locked && <span>{scannedPages === 1 ? t("Recognise the text to edit it.") : t("Recognise the text to edit them.")}</span>}
          <button
            type="button"
            className="btn btn-primary btn-block"
            onClick={() => void onRecognize()}
            disabled={busy || recognitionBlocked !== null}
            title={recognitionBlocked ?? undefined}
          >
            {t("Recognise text")}
          </button>
          {recognitionBlocked && <span className="field-error">{recognitionBlocked}</span>}
        </div>
      )}
      <label className="tool-search">
        <Icon name="search" size={16} />
        <input
          type="search"
          value={query}
          placeholder={t("Find a tool")}
          aria-label={t("Find a tool")}
          disabled={locked}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && matches && matches[0]) {
              event.preventDefault();
              onOpen(matches[0].target);
            } else if (event.key === "Escape" && query !== "") {
              event.preventDefault();
              setQuery("");
            }
          }}
        />
      </label>
      {matches ? (
        <section className="tool-section" aria-label={t("Matching tools")}>
          {matches.length === 0 ? (
            <p className="side-note">{t("Nothing matches “{query}”.", { query: query.trim() })}</p>
          ) : (
            <div className="tool-grid">
              {matches.map((entry) => (
                <ToolTile key={entry.id} entry={entry} onOpen={onOpen} disabled={locked} />
              ))}
            </div>
          )}
        </section>
      ) : (
        sections.map((section) => {
          const entries = catalog.filter((entry) => entry.section === section);
          if (entries.length === 0) return null;
          return (
            <section key={section} className="tool-section" aria-label={t(section)}>
              <h6 className="eyebrow">{t(section)}</h6>
              <div className="tool-grid">
                {entries.map((entry) => (
                  <ToolTile key={entry.id} entry={entry} onOpen={onOpen} disabled={locked} />
                ))}
              </div>
            </section>
          );
        })
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------

/**
 * What the armed tool does with the pointer, from the way it is used, so a
 * tool added to the list says the right thing without a line of its own here.
 * One sentence for every tool said "drag across words to mark them", which
 * was true of four of them.
 */
function toolHint(tool: Tool): ReactNode {
  const spec = specOf(tool);
  const finger = window.matchMedia("(hover: none) and (pointer: coarse)").matches;
  // One finger draws with these, so the page scrolls under two (PageView).
  const scrolls = finger ? ` ${t("Scroll with two fingers.")}` : "";
  switch (spec.gesture) {
    case "select":
      return finger ? t("Tap a paragraph to edit it. Hold it, then drag, to move it.") : t("Click a paragraph to edit it. Drag it to move it.");
    case "markup":
      return t("Drag across words.") + scrolls;
    case "segment":
      return t("Drag from start to end.") + scrolls;
    case "tap":
      return finger ? t("Tap where it goes.") : t("Click where it goes.");
    case "freehand":
      return (tool === "polygon" ? t("Drag round the shape.") : finger ? t("Draw with your finger.") : t("Draw with the pointer held down.")) + scrolls;
    case "rectangle":
      if (tool === "redact") return t("Drag a box over what has to go.") + scrolls;
      // The engine sizes new text from the box's height, so that is worth
      // saying for the one tool whose box does not end up drawn.
      return (tool === "text" ? t("Drag a box. Its height sets the size.") : t("Drag a box where it goes.")) + scrolls;
  }
}

/** Whether the colour row means anything for a tool. */
const takesColour = (tool: Tool): boolean => !["select", "image", "link", "redact"].includes(tool);

/** Whether a tool draws a line whose width can be set. */
const takesWidth = (tool: Tool): boolean => specOf(tool).shape !== null || tool === "ink" || tool === "polygon";

interface FamilyProps {
  group: ToolGroup;
  tool: Tool;
  onTool: (tool: Tool) => void;
  onBack: () => void;
  markColor: string;
  onColor: (color: string) => void;
  strokeWidth: number;
  onStrokeWidth: (width: number) => void;
  shelfOpen: boolean;
  onShelf: (open: boolean) => void;
  content: PlacementContent;
  onContent: (change: Partial<PlacementContent>) => void;
  /** The tool whose box is on the page waiting for its words. */
  waiting: Tool | null;
  onPlace: () => void;
  onCancelWaiting: () => void;
  redactions: TitanPdfRedactionRegion[];
  onRemoveRedaction: (index: number) => void;
  onApplyRedactions: (rewrite: boolean) => void;
  applying: boolean;
  onOpen: (target: Target) => void;
}

/** One family of tools: which one is armed, and how it draws. */
export function FamilyPage(props: FamilyProps) {
  const { group, tool, onTool, onBack, markColor, onColor, strokeWidth, onStrokeWidth, shelfOpen, onShelf } = props;
  // Here rather than in Redactions: the phone's Apply at the top reads it too.
  const [rewrite, setRewrite] = useState(true);
  return (
    <div className="side-page">
      <BackLink onClick={onBack} />
      <PhoneActions {...props} rewrite={rewrite} />
      <header className="side-head">
        <h4 className="side-title">{familyLabel(group)}</h4>
      </header>

      <div className="tool-grid tool-grid-pick" role="group" aria-label={t("{family} tools", { family: familyLabel(group) })}>
        {familyTools(group).map((entry) => (
          <button
            key={entry}
            type="button"
            className="tool-tile"
            title={toolDescription(entry)}
            aria-pressed={tool === entry}
            onClick={() => onTool(entry)}
          >
            <Icon name={toolIcon(entry)} size={20} />
            <span className="tool-tile-label">{toolLabel(entry)}</span>
          </button>
        ))}
      </div>

      <p className="hint">
        <Icon name="pointer" size={16} />
        <span>{toolHint(tool)}</span>
      </p>

      <Content {...props} />

      {takesColour(tool) && (
        <section className="side-section styles" role="group" aria-label={t("How marks are drawn")}>
          <h5 className="side-heading" aria-hidden="true">
            {t("Colour")}
          </h5>
          <div className="swatches">
            {(palette.includes(markColor) ? palette : [markColor, ...palette]).map((color) => (
              <button
                key={color}
                type="button"
                className={color === markColor ? "swatch swatch-on" : "swatch"}
                style={{ background: color }}
                aria-label={color}
                aria-pressed={color === markColor}
                onClick={() => onColor(color)}
              />
            ))}
            <button type="button" className="swatch swatch-more" aria-label={t("More colours")} aria-expanded={shelfOpen} onClick={() => onShelf(!shelfOpen)}>
              ⋯
            </button>
          </div>
          {shelfOpen && (
            <div className="shelf" role="group" aria-label={t("Every colour")}>
              {colorShelf().map((row, index) => (
                <div className="shelf-row" key={index}>
                  {row.map((color) => (
                    <button
                      key={color}
                      type="button"
                      className={color === markColor ? "swatch swatch-on" : "swatch"}
                      style={{ background: color }}
                      aria-label={color}
                      onClick={() => {
                        onColor(color);
                        onShelf(false);
                      }}
                    />
                  ))}
                </div>
              ))}
            </div>
          )}
          {takesWidth(tool) && (
            <label className="stroke">
              <span className="control-label">{t("Width")}</span>
              <input
                type="range"
                min={0.5}
                max={12}
                step={0.5}
                value={strokeWidth}
                onChange={(event) => onStrokeWidth(Number(event.target.value))}
              />
              <output>{strokeWidth} pt</output>
            </label>
          )}
        </section>
      )}

      {group === "protect" && <Redactions {...props} rewrite={rewrite} onRewrite={setRewrite} />}
    </div>
  );
}

/**
 * On a phone, the button the page is waiting on, at the top of the sheet
 * (styles.css), where it stays in sight however the sheet is dragged or
 * scrolled: Place it or Cancel for a box waiting for its words, Apply for
 * marked redactions. A wide window keeps them where they are in the page.
 */
function PhoneActions({ tool, content, waiting, onPlace, onCancelWaiting, group, redactions, onApplyRedactions, applying, rewrite }: FamilyProps & { rewrite: boolean }) {
  if (waiting === tool && isWorded(tool)) {
    return (
      <div className="side-actions phone-actions">
        <button type="button" className="btn btn-primary" disabled={content[tool].trim() === ""} onClick={onPlace}>
          {t("Place it")}
        </button>
        <button type="button" className="btn btn-secondary" onClick={onCancelWaiting}>
          {t("Cancel")}
        </button>
      </div>
    );
  }
  if (group === "protect" && redactions.length > 0) {
    return (
      <div className="side-actions phone-actions">
        <button type="button" className="btn btn-primary" disabled={applying} onClick={() => onApplyRedactions(rewrite)}>
          {applying ? t("Removing…") : tn("Apply {n} redaction", "Apply {n} redactions", redactions.length)}
        </button>
      </div>
    );
  }
  return null;
}

/** What the armed tool puts down, when it puts down words or a picture. */
function Content({ tool, content, onContent, waiting, onPlace, onCancelWaiting }: FamilyProps) {
  const field = useRef<HTMLTextAreaElement & HTMLInputElement>(null);
  const isWaiting = waiting === tool;
  // The box is on the page: the words are what is missing, so that is where
  // the keyboard goes.
  useEffect(() => {
    if (isWaiting) field.current?.focus();
  }, [isWaiting]);

  if (tool === "image") {
    return (
      <section className="side-section">
        <h5 className="side-heading">{t("Picture")}</h5>
        {content.image ? (
          <div className="picked">
            <Icon name="image" size={16} />
            <span className="picked-name">{content.image.name}</span>
            <button type="button" className="link" onClick={() => onContent({ image: null })}>
              {t("Clear")}
            </button>
          </div>
        ) : null}
        <button
          type="button"
          className="btn btn-secondary btn-block"
          onClick={() => {
            void pickImage().then((picked) => picked && onContent({ image: picked }));
          }}
        >
          <Icon name="upload" size={16} />
          {content.image ? t("Choose another picture") : t("Choose picture")}
        </button>
      </section>
    );
  }
  if (!isWorded(tool)) return null;

  const about = wordedFields[tool];
  const value = content[tool];
  const onKeyDown = (event: KeyboardEvent) => {
    const submit = about.multiline ? event.key === "Enter" && (event.ctrlKey || event.metaKey) : event.key === "Enter";
    if (submit && isWaiting && value.trim() !== "") {
      event.preventDefault();
      onPlace();
    } else if (event.key === "Escape" && isWaiting) {
      event.preventDefault();
      onCancelWaiting();
    }
  };
  return (
    <section className={isWaiting ? "side-section control waiting" : "side-section control"}>
      <label className="field-block">
        <span className="control-label">{t(about.label)}</span>
        {about.multiline ? (
          <textarea
            ref={field}
            className="field"
            rows={3}
            value={value}
            placeholder={t(about.placeholder)}
            onChange={(event) => onContent({ [tool]: event.target.value })}
            onKeyDown={onKeyDown}
          />
        ) : (
          <input
            ref={field}
            className="field"
            value={value}
            placeholder={t(about.placeholder)}
            onChange={(event) => onContent({ [tool]: event.target.value })}
            onKeyDown={onKeyDown}
          />
        )}
      </label>
      {tool === "stamp" && (
        <div className="chips" role="group" aria-label={t("Common stamps")}>
          {stampLabels.map((english) => t(english)).map((label) => (
            <button
              key={label}
              type="button"
              className={value === label ? "chip chip-on" : "chip"}
              aria-pressed={value === label}
              onClick={() => onContent({ stamp: label })}
            >
              {label}
            </button>
          ))}
        </div>
      )}
      {isWaiting && (
        <div className="waiting-actions">
          <button type="button" className="btn btn-primary" disabled={value.trim() === ""} onClick={onPlace}>
            {t("Place it")}
          </button>
          <button type="button" className="btn btn-secondary" onClick={onCancelWaiting}>
            {t("Cancel")}
          </button>
        </div>
      )}
    </section>
  );
}

/** Regions marked for removal, and the one button that removes them. */
function Redactions({ redactions, onRemoveRedaction, onApplyRedactions, applying, rewrite, onRewrite }: FamilyProps & { rewrite: boolean; onRewrite: (rewrite: boolean) => void }) {
  const pages = [...new Set(redactions.map((region) => region.pageIndex + 1))].sort((a, b) => a - b);
  return (
    <section className="side-section">
      <h5 className="side-heading">{t("Marked for removal")}</h5>
      {redactions.length === 0 ? (
        <p className="side-note">{t("Nothing marked yet.")}</p>
      ) : (
        <>
          <ul className="list">
            {redactions.map((region, index) => (
              <li key={index} className="list-item">
                <span className="list-row static">
                  <strong>{t("Region {n}", { n: index + 1 })}</strong>
                  <span>
                    {t("Page {n}", { n: region.pageIndex + 1 })} · {Math.round(region.width)} × {Math.round(region.height)} pt
                  </span>
                </span>
                <button type="button" className="icon-button" aria-label={t("Unmark region {n}", { n: index + 1 })} onClick={() => onRemoveRedaction(index)}>
                  <Icon name="close" size={16} />
                </button>
              </li>
            ))}
          </ul>
          <label className="check">
            <input type="checkbox" checked={rewrite} onChange={(event) => onRewrite(event.target.checked)} />
            <span>{t("Also remove it from the file's history")}</span>
          </label>
          <button type="button" className="btn btn-primary btn-block redact-apply" disabled={applying} onClick={() => onApplyRedactions(rewrite)}>
            {applying
              ? t("Removing…")
              : `${tn("Apply {n} redaction", "Apply {n} redactions", redactions.length)} (${tn("page {pages}", "pages {pages}", pages.length, { pages: pages.join(", ") })})`}
          </button>
          <p className="side-note">{t("This can't be undone.")}</p>
        </>
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------

/** A whole-document page: its title, what it is for, and its controls. */
export function PanelPage({ name, onBack, ...props }: PanelProps & { name: PanelName; onBack: () => void }) {
  return (
    <div className="side-page">
      <BackLink onClick={onBack} />
      <header className="side-head">
        <h4 className="side-title">{panelLabel(name)}</h4>
      </header>
      <PanelBody name={name} {...props} />
    </div>
  );
}
