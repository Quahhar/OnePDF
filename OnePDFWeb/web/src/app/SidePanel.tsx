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

import { useEffect, useRef, type KeyboardEvent, type ReactNode } from "react";

import type { TitanPdfRedactionRegion } from "../engine/generated/api";
import {
  catalog,
  familyLabel,
  familyTools,
  panelDescription,
  panelLabel,
  sections,
  toolDescription,
  toolLabel,
  type PanelName,
  type Target,
} from "./catalog";
import { Icon } from "./icons";
import { modifierKey } from "./keys";
import { palette, colorShelf } from "./palette";
import { PanelBody } from "./Panels";
import type { PanelProps } from "./panelKit";
import { isWorded, pickImage, stampLabels, wordedFields, type PlacementContent } from "./placement";
import { specOf, type Tool, type ToolGroup } from "./tools";

/** "← All tools", at the top of every page but the first. */
export function BackLink({ onClick, children = "All tools" }: { onClick: () => void; children?: ReactNode }) {
  return (
    <button type="button" className="back-link" onClick={onClick}>
      <Icon name="back" size={16} />
      {children}
    </button>
  );
}

// ---------------------------------------------------------------------------

interface ToolsHomeProps {
  scannedPages: number;
  recognitionBlocked: string | null;
  busy: boolean;
  onRecognize: () => Promise<void>;
  onOpen: (target: Target) => void;
}

/** The first page: every tool, grouped by what a person is trying to do. */
export function ToolsHome({ scannedPages, recognitionBlocked, busy, onRecognize, onOpen }: ToolsHomeProps) {
  return (
    <div className="side-page">
      <header className="side-head">
        <h4 className="side-title">Tools</h4>
        <p className="side-lede">Pick a tool. The page stays as it is until you do: Edit text is the one that changes its words.</p>
      </header>
      {scannedPages > 0 && (
        <div className="callout callout-accent">
          <strong>
            {scannedPages} scanned page{scannedPages === 1 ? "" : "s"}
          </strong>
          <span>
            {scannedPages === 1 ? "It is a picture" : "They are pictures"} of text. Recognise the words to edit them.
          </span>
          <button
            type="button"
            className="btn btn-primary btn-block"
            onClick={() => void onRecognize()}
            disabled={busy || recognitionBlocked !== null}
            title={recognitionBlocked ?? undefined}
          >
            Recognise text ({scannedPages} scanned page{scannedPages === 1 ? "" : "s"})
          </button>
          {recognitionBlocked && <span className="field-error">{recognitionBlocked}</span>}
        </div>
      )}
      {sections.map((section) => {
        const entries = catalog.filter((entry) => entry.section === section);
        if (entries.length === 0) return null;
        return (
          <section key={section} className="tool-section" aria-label={section}>
            <h6 className="eyebrow">{section}</h6>
            <div className="chips">
              {entries.map((entry) => (
                <button key={entry.id} type="button" className="chip" title={entry.description} onClick={() => onOpen(entry.target)}>
                  {entry.label}
                </button>
              ))}
            </div>
          </section>
        );
      })}
      <p className="side-note">
        <kbd className="tag">{modifierKey} K</kbd> finds any tool by name.
      </p>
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
  switch (spec.gesture) {
    case "select":
      return (
        <>
          <strong>Click</strong> a paragraph to edit it, and its formatting opens here. <strong>Drag</strong> one to move it:
          it lines up with the paragraphs around it as it passes them. The circles on its box lengthen it; the diamond
          moves it. On a touchscreen, <strong>press and hold</strong> first.
        </>
      );
    case "markup":
      return (
        <>
          <strong>Drag across words</strong> to mark them. The mark follows the lines of text, not the paragraph.
        </>
      );
    case "segment":
      return (
        <>
          <strong>Drag</strong> from where the {spec.label.toLowerCase()} starts to where it ends.
        </>
      );
    case "tap":
      return (
        <>
          <strong>Click</strong> where the {spec.label.toLowerCase()} goes.
        </>
      );
    case "freehand":
      return tool === "polygon" ? (
        <>
          <strong>Drag</strong> round the shape; letting go closes it.
        </>
      ) : (
        <>
          <strong>Draw</strong> with the pointer held down.
        </>
      );
    case "rectangle":
      if (tool === "redact") {
        return (
          <>
            <strong>Drag a box</strong> over what has to go. Nothing is removed until the marks are applied below.
          </>
        );
      }
      // The engine sizes new text from the box's height, so that is worth
      // saying for the one tool whose box does not end up drawn.
      return tool === "text" ? (
        <>
          <strong>Drag a box</strong> where the words go. How tall it is sets how big they are.
        </>
      ) : (
        <>
          <strong>Drag a box</strong> on the page where it goes.
        </>
      );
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
  return (
    <div className="side-page">
      <BackLink onClick={onBack} />
      <header className="side-head">
        <h4 className="side-title">{familyLabel(group)}</h4>
        <p className="side-lede">{toolDescription(tool)}</p>
      </header>

      <div className="options" role="group" aria-label={`${familyLabel(group)} tools`}>
        {familyTools(group).map((entry) => (
          <button
            key={entry}
            type="button"
            className={tool === entry ? "option option-on" : "option"}
            aria-pressed={tool === entry}
            onClick={() => onTool(entry)}
          >
            <span className="option-label">{toolLabel(entry)}</span>
          </button>
        ))}
      </div>

      <Content {...props} />

      {takesColour(tool) && (
        <div className="styles control" role="group" aria-label="How marks are drawn">
          <span className="control-label" aria-hidden="true">
            Colour
          </span>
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
            <button type="button" className="swatch swatch-more" aria-label="More colours" aria-expanded={shelfOpen} onClick={() => onShelf(!shelfOpen)}>
              ⋯
            </button>
          </div>
          {shelfOpen && (
            <div className="shelf" role="group" aria-label="Every colour">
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
              <span className="control-label">Width</span>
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
        </div>
      )}

      {group === "protect" && <Redactions {...props} />}

      <p className="hint">{toolHint(tool)}</p>
    </div>
  );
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
      <div className="control">
        <span className="control-label">Picture</span>
        {content.image ? (
          <div className="picked">
            <span className="picked-name">{content.image.name}</span>
            <button type="button" className="link" onClick={() => onContent({ image: null })}>
              Clear
            </button>
          </div>
        ) : (
          <p className="side-note">Choose one now, or drag a box first and choose it then.</p>
        )}
        <button
          type="button"
          className="btn btn-secondary btn-block"
          onClick={() => {
            void pickImage().then((picked) => picked && onContent({ image: picked }));
          }}
        >
          {content.image ? "Choose another picture" : "Choose picture"}
        </button>
      </div>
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
    <div className={isWaiting ? "control waiting" : "control"}>
      <label className="field-block">
        <span className="control-label">{about.label}</span>
        {about.multiline ? (
          <textarea
            ref={field}
            className="field"
            rows={3}
            value={value}
            placeholder={about.placeholder}
            onChange={(event) => onContent({ [tool]: event.target.value })}
            onKeyDown={onKeyDown}
          />
        ) : (
          <input
            ref={field}
            className="field"
            value={value}
            placeholder={about.placeholder}
            onChange={(event) => onContent({ [tool]: event.target.value })}
            onKeyDown={onKeyDown}
          />
        )}
      </label>
      {tool === "stamp" && (
        <div className="chips">
          {stampLabels.map((label) => (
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
          <p className="side-note">{about.waiting}</p>
          <button type="button" className="btn btn-primary" disabled={value.trim() === ""} onClick={onPlace}>
            Place it
          </button>
          <button type="button" className="btn btn-secondary" onClick={onCancelWaiting}>
            Cancel
          </button>
        </div>
      )}
    </div>
  );
}

/** Regions marked for removal, and the one button that removes them. */
function Redactions({ redactions, onRemoveRedaction, onApplyRedactions, applying, onOpen }: FamilyProps) {
  const rewrite = useRef<HTMLInputElement>(null);
  const pages = [...new Set(redactions.map((region) => region.pageIndex + 1))].sort((a, b) => a - b);
  return (
    <div className="control">
      <span className="control-label">Marked for removal</span>
      {redactions.length === 0 ? (
        <p className="side-note">Nothing yet. Marks show black on the page; nothing is removed until you apply them.</p>
      ) : (
        <>
          <ul className="list">
            {redactions.map((region, index) => (
              <li key={index} className="list-item">
                <span className="list-row static">
                  <strong>Region {index + 1}</strong>
                  <span>
                    Page {region.pageIndex + 1} · {Math.round(region.width)} × {Math.round(region.height)} pt
                  </span>
                </span>
                <button type="button" className="icon-button" aria-label={`Unmark region ${index + 1}`} onClick={() => onRemoveRedaction(index)}>
                  ✕
                </button>
              </li>
            ))}
          </ul>
          <label className="check">
            <input ref={rewrite} type="checkbox" defaultChecked />
            <span>Also rewrite the file, so what is removed is gone from its saved history too</span>
          </label>
          <button
            type="button"
            className="btn btn-primary btn-block"
            disabled={applying}
            onClick={() => onApplyRedactions(rewrite.current?.checked ?? true)}
          >
            {applying
              ? "Removing…"
              : `Apply ${redactions.length} redaction${redactions.length === 1 ? "" : "s"} (page${pages.length === 1 ? "" : "s"} ${pages.join(", ")})`}
          </button>
          <p className="side-note">
            A mark must cover whole words or pictures: the engine refuses rather than guess at half of one. It cannot be
            undone.
          </p>
        </>
      )}
      <button type="button" className="link" onClick={() => onOpen({ kind: "panel", name: "protect" })}>
        Lock the file with a password instead
      </button>
    </div>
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
        <p className="side-lede">{panelDescription(name)}</p>
      </header>
      <PanelBody name={name} {...props} />
    </div>
  );
}
