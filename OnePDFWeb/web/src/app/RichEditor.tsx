import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

import { modifierKey } from "./keys";

import type {
  TitanPdfCanvasColor,
  TitanPdfFontChoice,
  TitanPdfTextAlignment,
  TitanPdfTextBlock,
  TitanPdfTextFormat,
  TitanPdfTextLayout,
  TitanPdfTextSpan,
} from "../engine/generated/api";

/** The CSS family a document font was loaded under, by font key. */
export type LoadedFonts = ReadonlyMap<string, string>;

interface Props {
  block: TitanPdfTextBlock;
  /** CSS pixels per PDF point. */
  scale: number;
  /** The page's own colour behind the paragraph, so the old text is hidden. */
  paper: string | null;
  /** Where the click that opened the paragraph landed, in client pixels. */
  caret?: { x: number; y: number } | null;
  fonts: LoadedFonts;
  /** The families text can be set in, from `pdfCanvasFonts`. */
  faces: readonly TitanPdfFontChoice[];
  disabled: boolean;
  refusal: string | null;
  onCommit: (text: string, formats: TitanPdfTextFormat[], layout: TitanPdfTextLayout | null) => void;
  onCancel: () => void;
  onChange: () => void;
  /** Offer a font file from the machine and register it with the document. */
  onAddFont?: () => void;
  /**
   * Load a family of the font library into the browser, so text set in it is
   * shown in it as it is typed. The engine fetches its own copy at the commit.
   */
  onShowFamily?: (family: string) => void;
  /**
   * Where the formatting controls go: the side panel, so the page carries
   * nothing but the paragraph. Without one they float under the paragraph.
   */
  controlsIn?: HTMLElement | null;
}

/** The formatting a person can switch on and off, and how a browser does it. */
const TOGGLES = [
  { key: "bold", label: "B", title: "Bold (Ctrl+B)", command: "bold" },
  { key: "italic", label: "I", title: "Italic (Ctrl+I)", command: "italic" },
  { key: "underline", label: "U", title: "Underline (Ctrl+U)", command: "underline" },
  { key: "strikethrough", label: "S", title: "Strikethrough (Alt+Shift+5)", command: "strikeThrough" },
] as const;

type ToggleKey = (typeof TOGGLES)[number]["key"];
type Flags = Record<ToggleKey, boolean>;

/** The sizes the size control offers; anything else is reached by stepping. */
const SIZES = [6, 8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 60, 72, 96];

/** One tap of the size stepper, as a ratio: the same change on 8pt and 72pt. */
const SIZE_STEP = 1.15;

const ALIGNMENTS: { value: TitanPdfTextAlignment; label: string }[] = [
  { value: "left", label: "Left" },
  { value: "center", label: "Centred" },
  { value: "right", label: "Right" },
  { value: "justify", label: "Justified" },
];

/**
 * Where a raised superscript sits and how much it shrinks, as a fraction of
 * the type's own size. A face's own superscript is designed at about these.
 */
const SUPERSCRIPT = { rise: 0.33, share: 0.62 };
const SUBSCRIPT = { rise: -0.18, share: 0.62 };

/**
 * The properties a browser has no styling of its own for, kept as custom
 * properties so they read back exactly as they were set.
 *
 * `letter-spacing`, `opacity` and the rest are real CSS and are read from the
 * computed style; these four are not, and a value recovered from a transform
 * matrix or a `top` in pixels would come back a little different every time.
 */
const CUSTOM = {
  scale: "--pdf-scale",
  rise: "--pdf-rise",
  outline: "--pdf-outline",
  outlineColor: "--pdf-outline-color",
} as const;

/** What text with no colour of its own is shown in: a PDF's default ink. */
const UNSTATED_INK: TitanPdfCanvasColor = { red: 0, green: 0, blue: 0 };

function css(color: TitanPdfCanvasColor | null, fallback: string): string {
  if (!color) return fallback;
  const byte = (value: number) => Math.round(Math.min(1, Math.max(0, value)) * 255);
  return `rgb(${byte(color.red)}, ${byte(color.green)}, ${byte(color.blue)})`;
}

/** A CSS colour as the engine takes it, or null when it cannot be read. */
function engineColor(value: string): TitanPdfCanvasColor | null {
  const match = /rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)/i.exec(value);
  if (!match) return null;
  return { red: Number(match[1]) / 255, green: Number(match[2]) / 255, blue: Number(match[3]) / 255 };
}

function quoted(family: string): string {
  return `"${family.replace(/["\\]/g, "")}"`;
}

/** How one stretch of the paragraph looks, as the page draws it. */
function spanStyle(span: TitanPdfTextSpan, block: TitanPdfTextBlock, scale: number, fonts: LoadedFonts): CSSProperties {
  const families: string[] = [];
  const loaded = span.fontKey ? fonts.get(span.fontKey) : undefined;
  if (loaded) families.push(quoted(loaded));
  if (span.fontFamily) families.push(quoted(span.fontFamily));
  families.push(span.monospace ? "ui-monospace, monospace" : span.serif ? "ui-serif, Georgia, serif" : "system-ui, sans-serif");
  const decorations = [span.underline ? "underline" : "", span.strikethrough ? "line-through" : ""].filter(Boolean);
  const color = css(span.color ?? block.color, "black");
  const style: CSSProperties = {
    fontFamily: families.join(", "),
    fontSize: span.fontSize * scale,
    fontWeight: span.fontWeight,
    fontStyle: span.italic ? "italic" : "normal",
    letterSpacing: span.letterSpacing * scale,
    wordSpacing: span.wordSpacing * scale,
    textDecorationLine: decorations.length > 0 ? decorations.join(" ") : "none",
    color: span.filled ? color : "transparent",
    opacity: span.opacity,
  };
  if (span.rise !== 0) {
    // Raised or lowered without changing the line's height.
    style.position = "relative";
    style.top = -span.rise * scale;
  }
  if (span.outlineColor) {
    style.WebkitTextStroke = `${Math.max(0.5, span.outlineWidth * scale)}px ${css(span.outlineColor, color)}`;
  }
  return style;
}

/** CSS properties written the way an inline `style` attribute spells them. */
function styleText(style: CSSProperties): string {
  const element = document.createElement("span");
  Object.assign(element.style, Object.fromEntries(Object.entries(style).map(([key, value]) => [key, typeof value === "number" && !["fontWeight", "opacity"].includes(key) ? `${value}px` : String(value)])));
  return element.style.cssText;
}

/** Offsets in the engine are UTF-16 code units, which is what JavaScript strings index. */
function fill(root: HTMLElement, block: TitanPdfTextBlock, scale: number, fonts: LoadedFonts) {
  root.replaceChildren();
  const spans = block.spans.length > 0 ? block.spans : [];
  let at = 0;
  const plain = (end: number) => {
    if (end > at) root.append(document.createTextNode(block.text.slice(at, end)));
  };
  for (const [index, span] of spans.entries()) {
    plain(span.start);
    const element = document.createElement("span");
    element.style.cssText = styleText(spanStyle(span, block, scale, fonts));
    // Which of the page's own runs this text came from, so a read can tell
    // what a person changed from what the page already did.
    element.dataset.span = String(index);
    element.style.setProperty(CUSTOM.scale, String(span.horizontalScale));
    element.style.setProperty(CUSTOM.rise, String(span.rise));
    element.style.setProperty(CUSTOM.outline, String(span.outlineWidth));
    if (span.outlineColor) element.style.setProperty(CUSTOM.outlineColor, css(span.outlineColor, "black"));
    element.textContent = block.text.slice(span.start, span.end);
    root.append(element);
    at = span.end;
  }
  plain(block.text.length);
}

/** A range over the editor's text from one UTF-16 offset to another. */
function rangeOver(root: HTMLElement, start: number, end: number): Range | null {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  let at = 0;
  let started = false;
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    const length = node.data.length;
    if (!started && start <= at + length) {
      range.setStart(node, start - at);
      started = true;
    }
    if (started && end <= at + length) {
      range.setEnd(node, end - at);
      return range;
    }
    at += length;
  }
  return null;
}

/**
 * How wide, in CSS pixels, the browser draws the widest of the page's own
 * lines of this paragraph, each set on one line.
 *
 * The editor's box is the paragraph's box on the page, but the browser does
 * not draw text to the page's exact widths: it adds letter spacing after a
 * line's last letter too, and its rounding differs from the producer's by
 * hundredths of a point. A line that fills its box on the page, every
 * heading, date and name does: would then wrap the moment it was opened,
 * before a key was pressed, and on the CV this was measured on seventeen of
 * thirty-five paragraphs did. The engine meets the same difference the same
 * way: until a new width is asked for, the frame a rewrite lays out in is at
 * least as wide as each existing line measures.
 */
function widestLine(editor: HTMLElement, block: TitanPdfTextBlock, firstLineIndent: number): number {
  return measuring(editor, (root) => {
    root.style.whiteSpace = "pre";
    root.style.width = "max-content";
    root.style.textIndent = "0px";
    let widest = 0;
    let at = 0;
    for (const [index, line] of block.lines.entries()) {
      const start = block.text.indexOf(line.text, at);
      if (start < 0 || line.text.length === 0) continue;
      at = start + line.text.length;
      const range = rangeOver(root, start, at);
      if (!range) continue;
      const width = range.getBoundingClientRect().width + (index === 0 ? Math.max(0, firstLineIndent) : 0);
      widest = Math.max(widest, width);
    }
    return widest;
  });
}

/**
 * Measure an invisible copy of the editor rather than the editor itself.
 *
 * Measuring means changing what is measured: a line set on its own, a marker
 * at a baseline, and the editor may already hold a caret or a selection when
 * the fonts finish loading and it is measured again. Changing the live text
 * under a selection moved it, and what was typed next went nowhere.
 */
function measuring<T>(editor: HTMLElement, measure: (copy: HTMLElement) => T): T {
  const copy = editor.cloneNode(true) as HTMLElement;
  copy.contentEditable = "false";
  copy.removeAttribute("role");
  copy.setAttribute("aria-hidden", "true");
  copy.style.visibility = "hidden";
  copy.style.pointerEvents = "none";
  editor.parentElement?.append(copy);
  try {
    return measure(copy);
  } finally {
    copy.remove();
  }
}

/**
 * How far below the top of the editor's content its first baseline sits, in
 * CSS pixels, or null with no text.
 *
 * A line box centres its text in the line height, so where the baseline lands
 * depends on the line height and the face's own ascent and descent, not on
 * where the page put it. A one-line heading whose paragraph pitch is two and a
 * quarter ems opened seven points below itself. Measured with an empty inline
 * block, whose bottom is the baseline of the line it sits on.
 */
function firstBaseline(editor: HTMLElement): number | null {
  return measuring(editor, (root) => {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    let first: Text | null = null;
    while (walker.nextNode()) {
      const node = walker.currentNode as Text;
      if (node.data.replace(WAITING, "").trim().length > 0) {
        first = node;
        break;
      }
    }
    if (!first) return null;
    const marker = document.createElement("span");
    marker.style.cssText = "display:inline-block;width:0;height:0;vertical-align:baseline";
    first.parentNode?.insertBefore(marker, first);
    const style = getComputedStyle(root);
    const top = root.getBoundingClientRect().top + (Number.parseFloat(style.paddingTop) || 0);
    return marker.getBoundingClientRect().bottom - top;
  });
}

/** The text position under a point on the screen, in whichever form the browser offers. */
function caretAt(x: number, y: number): { node: Node; offset: number } | null {
  const standard = (document as Document & { caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null })
    .caretPositionFromPoint;
  if (standard) {
    const position = standard.call(document, x, y);
    return position ? { node: position.offsetNode, offset: position.offset } : null;
  }
  const range = document.caretRangeFromPoint?.(x, y);
  return range ? { node: range.startContainer, offset: range.startOffset } : null;
}

/** Whether a decoration line is drawn under or through a node, anywhere up to the editor. */
function decorated(node: Node, root: HTMLElement, line: string): boolean {
  for (let element = node.parentElement; element; element = element.parentElement) {
    if (getComputedStyle(element).textDecorationLine.includes(line)) return true;
    if (element === root) break;
  }
  return false;
}

/** The page run a node came from, or null where the text was typed fresh. */
function originOf(node: Node, root: HTMLElement): number | null {
  for (let element = node.parentElement; element; element = element.parentElement) {
    const index = element.dataset?.span;
    if (index !== undefined) return Number(index);
    if (element === root) break;
  }
  return null;
}

/** Everything about how a stretch of text is drawn, in the engine's units. */
interface Look {
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strikethrough: boolean;
  family: string | null;
  /** Points. */
  size: number;
  color: TitanPdfCanvasColor | null;
  letterSpacing: number;
  horizontalScale: number;
  rise: number;
  opacity: number;
  outlineWidth: number;
  outlineColor: TitanPdfCanvasColor | null;
}

const BLANK: Look = {
  bold: false,
  italic: false,
  underline: false,
  strikethrough: false,
  family: null,
  size: 12,
  color: null,
  letterSpacing: 0,
  horizontalScale: 1,
  rise: 0,
  opacity: 1,
  outlineWidth: 0,
  outlineColor: null,
};

/** The first family of a CSS font stack, unquoted. */
function firstFamily(stack: string): string | null {
  const first = stack.split(",")[0]?.trim();
  if (!first) return null;
  return first.replace(/^["']|["']$/g, "") || null;
}

/**
 * The family each document font was loaded into the browser under, mapped
 * back to the family the engine knows it by.
 *
 * A document's own font is loaded as "OnePDF Document 3", not "Poppins": its
 * program may be a subset and must not answer for the real family. So a
 * computed style names the browser's family, and read back as it stands, every
 * word of an untouched paragraph said "set me in OnePDF Document 3": the font
 * control showed that name, and opening a paragraph and clicking away sent it
 * to the engine as a change, rewriting the paragraph for nothing.
 */
type Families = ReadonlyMap<string, string>;

function familiesOf(block: TitanPdfTextBlock, fonts: LoadedFonts): Families {
  const families = new Map<string, string>();
  for (const span of block.spans) {
    const loaded = span.fontKey ? fonts.get(span.fontKey) : undefined;
    if (loaded && span.fontFamily) families.set(loaded, span.fontFamily);
  }
  return families;
}

/** How a node is drawn, read off the page as the browser lays it out. */
function lookOf(node: Node, root: HTMLElement, scale: number, families: Families): Look {
  const parent = node.parentElement ?? root;
  const computed = getComputedStyle(parent);
  const custom = (name: string, fallback: number) => {
    const value = Number.parseFloat(computed.getPropertyValue(name));
    return Number.isFinite(value) ? value : fallback;
  };
  const stroke = computed.getPropertyValue(CUSTOM.outlineColor).trim();
  return {
    bold: Number.parseInt(computed.fontWeight, 10) >= 600,
    italic: computed.fontStyle === "italic" || computed.fontStyle.startsWith("oblique"),
    underline: decorated(node, root, "underline"),
    strikethrough: decorated(node, root, "line-through"),
    family: ((first) => (first !== null ? (families.get(first) ?? first) : null))(firstFamily(computed.fontFamily)),
    size: Number.parseFloat(computed.fontSize) / scale,
    color: engineColor(computed.color),
    letterSpacing: (Number.parseFloat(computed.letterSpacing) || 0) / scale,
    horizontalScale: custom(CUSTOM.scale, 1),
    rise: custom(CUSTOM.rise, 0),
    opacity: Number.parseFloat(computed.opacity) || 1,
    outlineWidth: custom(CUSTOM.outline, 0),
    outlineColor: stroke ? engineColor(stroke) : null,
  };
}

/** How the page itself draws one of its runs, in the same units. */
function lookOfSpan(span: TitanPdfTextSpan, block: TitanPdfTextBlock): Look {
  return {
    bold: span.fontWeight >= 600,
    italic: span.italic,
    underline: span.underline,
    strikethrough: span.strikethrough,
    family: span.fontFamily,
    size: span.fontSize,
    color: span.color ?? block.color,
    letterSpacing: span.letterSpacing,
    horizontalScale: span.horizontalScale,
    rise: span.rise,
    opacity: span.opacity,
    outlineWidth: span.outlineWidth,
    outlineColor: span.outlineColor,
  };
}

/**
 * How the engine will draw text that replaced everything the page had.
 *
 * A rewrite gives a character with nothing to inherit from the block's own
 * dominant style, so that is what such text has to be measured against:
 * otherwise formatting put on a wholly retyped paragraph is read as "no
 * change" and thrown away.
 */
function lookOfBlock(block: TitanPdfTextBlock): Look {
  return {
    ...BLANK,
    bold: block.bold,
    italic: block.italic,
    // A block whose family the engine does not state, such as recognised
    // words on a scan, is shown in its runs' family: that is what was shown,
    // not a family anyone chose, and sending it would override the face the
    // engine matches to the scan. Retyping the certificate's name whole sent
    // "Helvetica" and the blackletter the engine had found was never used.
    family: block.fontFamily ?? block.spans.find((span) => span.fontFamily !== null)?.fontFamily ?? null,
    size: block.fontSize > 0 ? block.fontSize : BLANK.size,
    color: block.color,
  };
}

function sameColor(a: TitanPdfCanvasColor | null, b: TitanPdfCanvasColor | null): boolean {
  if (!a || !b) return a === b;
  return Math.abs(a.red - b.red) < 0.004 && Math.abs(a.green - b.green) < 0.004 && Math.abs(a.blue - b.blue) < 0.004;
}

function near(a: number, b: number, tolerance: number): boolean {
  return Math.abs(a - b) <= tolerance;
}

/**
 * What changed between how the page drew a stretch and how it is drawn now.
 *
 * Only changes travel. A paragraph opened and closed again says nothing; a
 * word made bold says bold over that word. Sending the whole look back would
 * hand the engine its own reading of the page: a size the browser rounded to
 * the nearest pixel, a family it named but cannot resolve, as if a person
 * had asked for it.
 */
function difference(now: Look, was: Look | null): Omit<TitanPdfTextFormat, "start" | "end"> {
  const change: Omit<TitanPdfTextFormat, "start" | "end"> = {
    bold: null,
    italic: null,
    underline: null,
    strikethrough: null,
    fontFamily: null,
    fontSize: null,
    color: null,
    letterSpacing: null,
    horizontalScale: null,
    rise: null,
    opacity: null,
    outlineWidth: null,
    outlineColor: null,
  };
  if (!was) return change;
  if (now.bold !== was.bold) change.bold = now.bold;
  if (now.italic !== was.italic) change.italic = now.italic;
  if (now.underline !== was.underline) change.underline = now.underline;
  if (now.strikethrough !== was.strikethrough) change.strikethrough = now.strikethrough;
  if (now.family !== was.family && now.family !== null) change.fontFamily = now.family;
  if (!near(now.size, was.size, 0.05)) change.fontSize = Math.round(now.size * 100) / 100;
  // A stretch the engine gives no colour for, such as recognised words on a
  // scan, is shown in black: black read back from it is what was shown, not
  // a colour anyone chose, and sending it would override the ink the engine
  // reads off the scan.
  if (!sameColor(now.color, was.color ?? UNSTATED_INK) && now.color) change.color = now.color;
  if (!near(now.letterSpacing, was.letterSpacing, 0.02)) change.letterSpacing = Math.round(now.letterSpacing * 100) / 100;
  if (!near(now.horizontalScale, was.horizontalScale, 0.005)) change.horizontalScale = now.horizontalScale;
  if (!near(now.rise, was.rise, 0.02)) change.rise = Math.round(now.rise * 100) / 100;
  if (!near(now.opacity, was.opacity, 0.005)) change.opacity = now.opacity;
  if (!near(now.outlineWidth, was.outlineWidth, 0.02)) change.outlineWidth = now.outlineWidth;
  if (!sameColor(now.outlineColor, was.outlineColor) && now.outlineColor) change.outlineColor = now.outlineColor;
  return change;
}

function changed(format: Omit<TitanPdfTextFormat, "start" | "end">): boolean {
  return Object.values(format).some((value) => value !== null);
}

function sameChange(a: Omit<TitanPdfTextFormat, "start" | "end">, b: Omit<TitanPdfTextFormat, "start" | "end">): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** The empty character a style waits on before anything is typed into it. */
const WAITING = "\u200B";

/**
 * What the editor holds: its text, in the order it reads, and for every
 * stretch of it what a person changed about how it is drawn.
 */
function read(root: HTMLElement, block: TitanPdfTextBlock, scale: number, families: Families): { text: string; formats: TitanPdfTextFormat[] } {
  // Gathered first, compared second. Text typed into the paragraph belongs to
  // no run of the page's own, and what the engine will draw it like is the run
  // it was typed *beside*, so the comparison cannot be made until the runs on
  // either side are known. Comparing typed text against nothing dropped any
  // formatting put on it at the very start or end of a paragraph.
  let text = "";
  const looks: Look[] = [];
  const origins: (number | null)[] = [];
  const push = (value: string, look: Look, origin: number | null) => {
    text += value;
    for (let index = 0; index < value.length; index++) {
      looks.push(look);
      origins.push(origin);
    }
  };
  const walk = (node: Node) => {
    if (node.nodeType === Node.TEXT_NODE) {
      const value = (node.nodeValue ?? "").split(WAITING).join("");
      if (value.length === 0) return;
      push(value, lookOf(node, root, scale, families), originOf(node, root));
      return;
    }
    if (node instanceof HTMLBRElement) {
      push("\n", looks.at(-1) ?? BLANK, origins.at(-1) ?? null);
      return;
    }
    // A browser may wrap a new line in a block of its own.
    const isBlock = node instanceof HTMLElement && node !== root && getComputedStyle(node).display === "block";
    if (isBlock && text.length > 0 && !text.endsWith("\n")) {
      push("\n", looks.at(-1) ?? BLANK, origins.at(-1) ?? null);
    }
    node.childNodes.forEach(walk);
  };
  root.childNodes.forEach(walk);

  // The run each character is measured against: its own, or the nearest one
  // before it, or, for text typed in front of everything, the first after.
  const against: (Look | null)[] = origins.map((origin) => (origin === null ? null : (block.spans[origin] ? lookOfSpan(block.spans[origin]!, block) : null)));
  let carried: Look | null = null;
  for (let at = 0; at < against.length; at++) {
    if (against[at]) carried = against[at]!;
    else against[at] = carried;
  }
  carried = null;
  for (let at = against.length - 1; at >= 0; at--) {
    if (against[at]) carried = against[at]!;
    else against[at] = carried;
  }

  // Nothing of the page's own is left: a select-all and retype. The engine
  // will draw all of it in the block's own style, so that is what it is
  // measured against.
  const base = lookOfBlock(block);
  const changes = looks.map((look, at) => difference(look, against[at] ?? base));
  const formats: TitanPdfTextFormat[] = [];
  let start = 0;
  while (start < changes.length) {
    const here = changes[start]!;
    let end = start + 1;
    while (end < changes.length && sameChange(changes[end]!, here)) end++;
    if (changed(here)) formats.push({ start, end, ...here });
    start = end;
  }
  return { text, formats };
}

/** The editor's own selection, or null when the caret is somewhere else. */
function selectionIn(root: HTMLElement | null): Range | null {
  if (!root) return null;
  const selection = document.getSelection();
  if (!selection || selection.rangeCount === 0) return null;
  const range = selection.getRangeAt(0);
  return root.contains(range.commonAncestorContainer) ? range : null;
}

/**
 * Draw the selection with `style`, and hand back the style so a control can
 * be used again straight away.
 *
 * With nothing selected the style waits: an empty span holds it, the caret
 * goes inside, and whatever is typed next is drawn with it, which is what a
 * formatting button does in any editor. The empty character is dropped when
 * the text is read.
 */
function applyStyle(root: HTMLElement | null, style: Record<string, string>) {
  const range = selectionIn(root);
  if (!root || !range) return;
  const span = document.createElement("span");
  for (const [name, value] of Object.entries(style)) span.style.setProperty(name, value);
  if (range.collapsed) {
    span.textContent = WAITING;
    range.insertNode(span);
    const after = document.createRange();
    after.selectNodeContents(span);
    after.collapse(false);
    const selection = document.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(after);
    return;
  }
  const contents = range.extractContents();
  span.append(contents);
  // Anything inside that set the same properties would fight this one.
  const inner = span.querySelectorAll<HTMLElement>("*");
  for (const element of inner) {
    for (const name of Object.keys(style)) element.style.removeProperty(name);
  }
  range.insertNode(span);
  const around = document.createRange();
  around.selectNodeContents(span);
  const selection = document.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(around);
}

/** Replace the selected text, keeping how it is drawn: what a case change is. */
function transformSelection(root: HTMLElement | null, change: (text: string) => string) {
  const range = selectionIn(root);
  if (!root || !range || range.collapsed) return;
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    if (range.intersectsNode(node)) nodes.push(node);
  }
  for (const node of nodes) {
    const from = node === range.startContainer ? range.startOffset : 0;
    const to = node === range.endContainer ? range.endOffset : (node.nodeValue ?? "").length;
    const value = node.nodeValue ?? "";
    node.nodeValue = value.slice(0, from) + change(value.slice(from, to)) + value.slice(to);
  }
}

/** Every word's first letter up, the rest down; a word runs on across "'". */
export function titleCase(text: string): string {
  let starting = true;
  let out = "";
  for (const character of text) {
    const letter = /\p{L}/u.test(character);
    out += starting && letter ? character.toUpperCase() : character.toLowerCase();
    starting = !letter && !/[\d'\u2019]/.test(character);
  }
  return out;
}

/**
 * A paragraph opened for typing, drawn the way the page draws it, every
 * word in its own face, weight, slant, size, colour, spacing and lines, with
 * every one of those to change as it is typed.
 */
export function RichEditor({ block, scale, paper, caret, fonts, faces, disabled, refusal, onCommit, onCancel, onChange, onAddFont, onShowFamily, controlsIn }: Props) {
  const editor = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState<Flags>({ bold: false, italic: false, underline: false, strikethrough: false });
  const [look, setLook] = useState<Look>(BLANK);
  const [layout, setLayout] = useState<TitanPdfTextLayout>({ alignment: null, lineHeight: null, firstLineIndent: null });
  const [more, setMore] = useState(false);
  const committed = useRef(false);
  const touched = useRef(false);

  const alignment = layout.alignment ?? block.alignment;
  const lineHeight = layout.lineHeight ?? block.lineHeight;
  const firstLineIndent = layout.firstLineIndent ?? block.firstLineIndent;
  const blockSize = block.fontSize > 0 ? block.fontSize : 12;
  const families = useMemo(() => familiesOf(block, fonts), [block, fonts]);
  // The editor itself is set in the face most of the paragraph is drawn in.
  // Its line boxes are measured against that face, so a strut in the app's
  // own interface font made every line a pixel taller than the page's and the
  // editor drifted off the page a line at a time; and text typed where no run
  // of the page's reaches is drawn in it too, as the engine will draw it.
  const ownFont = useMemo<CSSProperties>(() => {
    const dominant = [...block.spans].sort((a, b) => b.end - b.start - (a.end - a.start))[0];
    if (!dominant) return { fontSize: blockSize * scale };
    const { fontFamily, fontSize, fontWeight, fontStyle } = spanStyle(dominant, block, scale, fonts);
    return { fontFamily, fontSize, fontWeight, fontStyle };
  }, [block, scale, fonts, blockSize]);

  // Filled once per paragraph; after that the text belongs to the person typing.
  useLayoutEffect(() => {
    const root = editor.current;
    if (!root) return;
    fill(root, block, scale, fonts);
    committed.current = false;
    touched.current = false;
    setLayout({ alignment: null, lineHeight: null, firstLineIndent: null });
    setMore(false);
    root.focus();
    // Styling as spans with CSS, which is what `read` understands.
    document.execCommand("styleWithCSS", false, "true");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [block.id]);

  // Where the editor has to sit for its text to lie on the page's own, in CSS
  // pixels: how much wider than the page's box it must be to keep the page's
  // lines whole, and how far its first baseline lands from the page's. Measured
  // once the paragraph is filled, and again once every font has loaded, as
  // long as nothing has been typed yet.
  const [fit, setFit] = useState({ widen: 0, lift: 0, drop: 0 });
  const caretPlaced = useRef(false);
  useLayoutEffect(() => {
    caretPlaced.current = false;
    const measure = () => {
      const root = editor.current;
      if (!root || touched.current) return;
      const needed = widestLine(root, block, block.firstLineIndent * scale);
      // Half a pixel over the widest line, so rounding cannot wrap it.
      const widen = Math.max(0, needed + 0.5 - block.bounds.width * scale);
      const first = firstBaseline(root);
      const line = block.lines[0];
      const off = first === null || !line ? 0 : first - (line.baseline - block.bounds.top) * scale;
      setFit({ widen, lift: Math.max(0, off), drop: Math.max(0, -off) });
    };
    measure();
    let current = true;
    void document.fonts.ready.then(() => current && measure());
    return () => {
      current = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [block.id, scale]);

  // The caret goes where the click that opened the paragraph landed, which
  // is the letter under it, now that the editor's text lies on the page's.
  useLayoutEffect(() => {
    const root = editor.current;
    if (!root || caretPlaced.current || !caret || touched.current) return;
    caretPlaced.current = true;
    const place = caretAt(caret.x, caret.y);
    if (!place || !root.contains(place.node)) return;
    const range = document.createRange();
    range.setStart(place.node, place.offset);
    range.collapse(true);
    const selection = document.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);
  }, [fit, caret]);

  const refresh = useCallback(() => {
    const root = editor.current;
    const selection = document.getSelection();
    const anchor = selection?.anchorNode ?? null;
    if (!root || !anchor || !root.contains(anchor)) return;
    setActive({
      bold: document.queryCommandState("bold"),
      italic: document.queryCommandState("italic"),
      underline: document.queryCommandState("underline"),
      strikethrough: document.queryCommandState("strikeThrough"),
    });
    setLook(lookOf(anchor, root, scale, families));
  }, [scale, families]);

  useEffect(() => {
    document.addEventListener("selectionchange", refresh);
    return () => document.removeEventListener("selectionchange", refresh);
  }, [refresh]);

  const commit = () => {
    const root = editor.current;
    if (!root || committed.current || disabled) return;
    committed.current = true;
    const { text, formats } = read(root, block, scale, families);
    const sent = layout.alignment === null && layout.lineHeight === null && layout.firstLineIndent === null ? null : layout;
    // Opened and left as it was: nothing to write. Sending it anyway rewrote
    // the paragraph, spent an undo step and marked the document changed.
    if (text === block.text && formats.length === 0 && sent === null) {
      onCancel();
      return;
    }
    onCommit(text, formats, sent);
  };

  // A refusal hands the text back to the person typing.
  useEffect(() => {
    if (refusal) committed.current = false;
  }, [refusal]);

  const after = useCallback(() => {
    touched.current = true;
    refresh();
    onChange();
  }, [refresh, onChange]);

  const toggle = (command: string) => {
    document.execCommand(command);
    after();
  };

  /** Draw the selection some other way, and keep the toolbar in step. */
  const style = useCallback(
    (properties: Record<string, string>) => {
      applyStyle(editor.current, properties);
      after();
    },
    [after],
  );

  const setSize = useCallback((points: number) => style({ "font-size": `${Math.min(720, Math.max(1, points)) * scale}px` }), [style, scale]);

  const setPlace = useCallback(
    (place: "normal" | "super" | "sub") => {
      // Back to the size the text would be if it were not raised, so raising
      // twice does not shrink it twice.
      const full = Math.abs(look.rise) < 0.08 * look.size ? look.size : look.size / SUPERSCRIPT.share;
      const spec = place === "super" ? SUPERSCRIPT : place === "sub" ? SUBSCRIPT : { rise: 0, share: 1 };
      const size = full * spec.share;
      const rise = full * spec.rise;
      style({
        "font-size": `${size * scale}px`,
        [CUSTOM.rise]: String(Math.round(rise * 100) / 100),
        position: "relative",
        top: `${-rise * scale}px`,
      });
    },
    [look, style, scale],
  );

  const changeLayout = (change: Partial<TitanPdfTextLayout>) => {
    touched.current = true;
    setLayout((now) => ({ ...now, ...change }));
    onChange();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      committed.current = true;
      onCancel();
    } else if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      commit();
    } else if (event.key === "Enter") {
      // A line break is a character of the paragraph, not a new block.
      event.preventDefault();
      document.execCommand("insertText", false, "\n");
    } else if (event.altKey && event.shiftKey && event.code === "Digit5") {
      event.preventDefault();
      toggle("strikeThrough");
    }
  };

  // The extra width goes where the page's lines are free to grow: right of
  // left-aligned text, left of right-aligned text, both sides of centred text.
  const grows = block.alignment === "right" ? 1 : block.alignment === "center" ? 0.5 : 0;
  const cover = paper ?? "white";
  const box: CSSProperties = {
    ...ownFont,
    left: block.bounds.left * scale - fit.widen * grows,
    // Text that would sit low is lifted by moving the box up; the strip that
    // rises above the paragraph is left clear, so it covers nothing of the
    // paragraph above. Text that would sit high is pushed down inside the box.
    top: block.bounds.top * scale - fit.lift,
    paddingTop: fit.drop,
    width: block.bounds.width * scale + fit.widen,
    minHeight: block.bounds.height * scale + fit.lift,
    lineHeight: `${lineHeight * scale}px`,
    textAlign: alignment === "justify" ? "justify" : alignment,
    textIndent: firstLineIndent * scale,
    background: fit.lift > 0 ? `linear-gradient(transparent ${fit.lift}px, ${cover} ${fit.lift}px)` : cover,
    color: css(block.color, "black"),
  };

  /**
   * A press on the controls must not take the caret from the text it is
   * about: except on a field, which has to take focus to be used at all.
   */
  const hold = (event: ReactMouseEvent) => {
    if ((event.target as HTMLElement).closest("select, input, textarea")) return;
    event.preventDefault();
  };

  /** Back into the text after a menu took focus, so typing carries on there. */
  const backToText = () => editor.current?.focus({ preventScroll: true });

  /**
   * Focus leaving the controls for somewhere that is neither the controls nor
   * the paragraph is leaving the paragraph: the same as clicking away from
   * the text itself.
   */
  const leaving = (event: FocusEvent<HTMLElement>) => {
    const going = event.relatedTarget;
    if (going instanceof Node && (event.currentTarget.contains(going) || editor.current?.contains(going))) return;
    if (!document.hasFocus() || committed.current) return;
    commit();
  };

  const cancel = () => {
    committed.current = true;
    onCancel();
  };

  const points = (value: number) => (Number.isInteger(value) ? value.toFixed(0) : value.toFixed(1));
  const summary = block.text.replace(/\s+/g, " ").trim();

  const controls = (
    <section
      className="text-controls"
      data-text-controls=""
      aria-label="Text formatting"
      onMouseDown={hold}
      // The controls sit in the side panel, but React delivers their events
      // up through the page they belong to. A click on a menu must not reach
      // the page as a click on whichever paragraph is under the same point.
      onClick={(event) => event.stopPropagation()}
      onPointerDown={(event) => event.stopPropagation()}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          cancel();
        }
      }}
      onBlur={leaving}
    >
      <header className="side-head">
        <h4 className="side-title">Text</h4>
        <p className="side-lede text-excerpt" title={summary}>
          {summary.length <= 90 ? summary : `${summary.slice(0, 87)}…`}
        </p>
      </header>

      <section className="side-section" aria-label="Type">
        <h5 className="side-heading" aria-hidden="true">
          Type
        </h5>
        <select
          className="field format-font"
          aria-label="Font"
          title="Font"
          disabled={disabled}
          value={faces.some((face) => face.family === look.family) ? (look.family ?? "") : ""}
          onChange={(event) => {
            if (event.target.value === "\u0000add") {
              onAddFont?.();
              return;
            }
            const picked = faces.find((face) => face.family === event.target.value);
            if (picked?.source === "library") onShowFamily?.(picked.family);
            style({ "font-family": quoted(event.target.value) });
            backToText();
          }}
        >
          {!faces.some((face) => face.family === look.family) && <option value="">{look.family ?? "Font"}</option>}
          {(["document", "standard", "registered"] as const).map((source) => {
            const group = faces.filter((face) => face.source === source);
            if (group.length === 0) return null;
            const label = source === "document" ? "In this document" : source === "standard" ? "Standard faces" : "Added here";
            return (
              <optgroup key={source} label={label}>
                {group.map((face) => (
                  <option key={face.family} value={face.family}>
                    {face.family}
                  </option>
                ))}
              </optgroup>
            );
          })}
          {/* The open font library, by kind: a family not fetched yet is
              fetched when text set in it is committed. */}
          {[...new Set(faces.filter((face) => face.source === "library").map((face) => face.category ?? "Other"))]
            .sort()
            .map((category) => (
              <optgroup key={`library-${category}`} label={`Font library: ${category}`}>
                {faces
                  .filter((face) => face.source === "library" && (face.category ?? "Other") === category)
                  .map((face) => (
                    <option key={face.family} value={face.family} title={face.needsDownload ? "Downloaded when you use it" : undefined}>
                      {face.needsDownload ? `${face.family} ↓` : face.family}
                    </option>
                  ))}
              </optgroup>
            ))}
          {onAddFont && <option value={"\u0000add"}>Add a font…</option>}
        </select>

        <div className="type-row">
          <div className="size-group" role="group" aria-label="Size">
            <button type="button" className="size-step" title="Smaller" aria-label="Smaller" disabled={disabled} onClick={() => setSize(look.size / SIZE_STEP)}>
              <Minus />
            </button>
            <select
              className="format-size"
              aria-label="Font size"
              title="Font size"
              disabled={disabled}
              value={SIZES.some((size) => Math.abs(size - look.size) < 0.05) ? String(Math.round(look.size)) : ""}
              onChange={(event) => {
                setSize(Number(event.target.value));
                backToText();
              }}
            >
              {!SIZES.some((size) => Math.abs(size - look.size) < 0.05) && <option value="">{points(look.size)} pt</option>}
              {SIZES.map((size) => (
                <option key={size} value={size}>
                  {size} pt
                </option>
              ))}
            </select>
            <button type="button" className="size-step" title="Bigger" aria-label="Bigger" disabled={disabled} onClick={() => setSize(look.size * SIZE_STEP)}>
              <Plus />
            </button>
          </div>
          <label className="format-color" title="Text colour">
            <span className="format-color-swatch" style={{ background: look.color ? rgbHex(look.color) : "#000000" }} aria-hidden="true" />
            <input
              type="color"
              aria-label="Text colour"
              disabled={disabled}
              value={look.color ? rgbHex(look.color) : "#000000"}
              onChange={(event) => style({ color: event.target.value })}
            />
          </label>
        </div>

        <div className="segmented segmented-wide" role="group" aria-label="Style">
          {TOGGLES.map((item) => (
            <button
              key={item.key}
              type="button"
              className={`format-${item.key}`}
              title={item.title}
              aria-label={item.title}
              aria-pressed={active[item.key]}
              disabled={disabled}
              onClick={() => toggle(item.command)}
            >
              {item.label}
            </button>
          ))}
        </div>
      </section>

      <section className="side-section" aria-label="Paragraph">
        <h5 className="side-heading" aria-hidden="true">
          Paragraph
        </h5>
        <div className="segmented segmented-wide" role="group" aria-label="Alignment">
          {ALIGNMENTS.map((item) => (
            <button
              key={item.value}
              type="button"
              className={`format-align format-align-${item.value}`}
              title={`${item.label} aligned`}
              aria-label={`${item.label} aligned`}
              aria-pressed={alignment === item.value}
              disabled={disabled}
              onClick={() => changeLayout({ alignment: item.value })}
            >
              <AlignGlyph alignment={item.value} />
            </button>
          ))}
        </div>
      </section>

      <section className="side-section">
        <button
          type="button"
          className="disclosure"
          aria-label="More text options"
          aria-expanded={more}
          aria-pressed={more}
          disabled={disabled}
          onClick={() => setMore(!more)}
        >
          <span>Spacing, case and effects</span>
          <svg className="disclosure-caret" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.25" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d="m6 9 6 6 6-6" />
          </svg>
        </button>

        {more && (
          <div className="format-more" role="group" aria-label="Spacing, case and effects">
            <div className="format-row">
              <span>On the line</span>
              <span className="format-group">
                <button type="button" title="Raised" onClick={() => setPlace("super")} aria-pressed={look.rise > 0.08 * look.size}>
                  x²
                </button>
                <button type="button" title="Lowered" onClick={() => setPlace("sub")} aria-pressed={look.rise < -0.08 * look.size}>
                  x₂
                </button>
                <button type="button" onClick={() => setPlace("normal")}>
                  Normal
                </button>
              </span>
            </div>
            <Stepper
              label="Letter spacing"
              value={`${points(look.letterSpacing)} pt`}
              onStep={(by) => style({ "letter-spacing": `${(look.letterSpacing + by * 0.2) * scale}px` })}
              onReset={() => style({ "letter-spacing": "0px" })}
            />
            <Stepper
              label="Width"
              value={`${Math.round(look.horizontalScale * 100)}%`}
              onStep={(by) => {
                const next = Math.min(4, Math.max(0.2, look.horizontalScale + by * 0.05));
                style({
                  [CUSTOM.scale]: String(Math.round(next * 1000) / 1000),
                  display: "inline-block",
                  transform: `scaleX(${next})`,
                  "transform-origin": "left center",
                });
              }}
              onReset={() => style({ [CUSTOM.scale]: "1", display: "inline", transform: "none" })}
            />
            <Stepper
              label="Solidity"
              value={`${Math.round(look.opacity * 100)}%`}
              onStep={(by) => style({ opacity: String(Math.min(1, Math.max(0.05, look.opacity + by * 0.1))) })}
              onReset={() => style({ opacity: "1" })}
            />
            <Stepper
              label="Outline"
              value={look.outlineWidth > 0 ? `${points(look.outlineWidth)} pt` : "None"}
              onStep={(by) => {
                const next = Math.min(10, Math.max(0, look.outlineWidth + by * 0.25));
                const color = look.outlineColor ?? look.color;
                style({
                  [CUSTOM.outline]: String(Math.round(next * 100) / 100),
                  [CUSTOM.outlineColor]: color ? css(color, "black") : "black",
                  "-webkit-text-stroke": next > 0 ? `${Math.max(0.5, next * scale)}px ${css(color, "black")}` : "0",
                });
              }}
              onReset={() => style({ [CUSTOM.outline]: "0", "-webkit-text-stroke": "0" })}
            />
            <div className="format-row">
              <span>Case</span>
              <span className="format-group">
                <button type="button" onClick={() => { transformSelection(editor.current, (text) => text.toUpperCase()); after(); }}>
                  UPPER
                </button>
                <button type="button" onClick={() => { transformSelection(editor.current, (text) => text.toLowerCase()); after(); }}>
                  lower
                </button>
                <button type="button" onClick={() => { transformSelection(editor.current, titleCase); after(); }}>
                  Title
                </button>
              </span>
            </div>
            <Stepper
              label="Line spacing"
              value={`${(lineHeight / blockSize).toFixed(2)}×`}
              onStep={(by) => changeLayout({ lineHeight: Math.min(4 * blockSize, Math.max(0.5 * blockSize, lineHeight + by * 0.1 * blockSize)) })}
              onReset={() => changeLayout({ lineHeight: blockSize * 1.2 })}
            />
            <Stepper
              label="First line"
              value={`${points(firstLineIndent)} pt`}
              onStep={(by) => changeLayout({ firstLineIndent: Math.round((firstLineIndent + by * 6) * 10) / 10 })}
              onReset={() => changeLayout({ firstLineIndent: 0 })}
            />
          </div>
        )}
      </section>

      <div className="key-hints">
        <p>Select words to change only them.</p>
        <ul>
          <li>
            <kbd>Enter</kbd> starts a new line
          </li>
          <li>
            <kbd>{modifierKey}+Enter</kbd>, Done or clicking away keeps the change
          </li>
          <li>
            <kbd>Esc</kbd> puts the paragraph back as it was
          </li>
        </ul>
      </div>
      <div className="side-actions">
        <button type="button" className="btn btn-primary" disabled={disabled} onClick={commit}>
          {disabled ? "Saving…" : "Done"}
        </button>
        <button type="button" className="btn btn-secondary" disabled={disabled} onClick={cancel}>
          Cancel
        </button>
      </div>
    </section>
  );

  return (
    <>
      {controlsIn
        ? createPortal(controls, controlsIn)
        : (
            <div
              className="format-float"
              style={{ left: block.bounds.left * scale, top: (block.bounds.top + block.bounds.height) * scale + 8 }}
            >
              {controls}
            </div>
          )}

      <div
        ref={editor}
        className="editor-text"
        role="textbox"
        aria-multiline="true"
        aria-label="Paragraph text"
        contentEditable={!disabled}
        suppressContentEditableWarning
        spellCheck
        style={box}
        onKeyDown={onKeyDown}
        onInput={() => {
          touched.current = true;
          onChange();
        }}
        onPaste={(event) => {
          // Pasted text takes the formatting where it lands, not the source's.
          event.preventDefault();
          document.execCommand("insertText", false, event.clipboardData.getData("text/plain"));
        }}
        onBlur={(event) => {
          // Moving to a control is not leaving the paragraph.
          const going = event.relatedTarget;
          if (going instanceof HTMLElement && going.closest("[data-text-controls]")) return;
          // Nor is the whole window losing focus: switching to another app or
          // tab, a notification, a screenshot tool. The browser gives focus
          // back to the paragraph on return; committing here closed it under
          // the person, and what they typed on returning went nowhere.
          if (!document.hasFocus()) return;
          commit();
        }}
      />
    </>
  );
}

/** Four lines set the way the alignment sets a paragraph's. */
function AlignGlyph({ alignment }: { alignment: TitanPdfTextAlignment }): ReactNode {
  const spans: Record<TitanPdfTextAlignment, [number, number][]> = {
    left: [[4, 20], [4, 14], [4, 18], [4, 11]],
    center: [[4, 20], [7, 17], [5, 19], [8, 16]],
    right: [[4, 20], [10, 20], [6, 20], [13, 20]],
    justify: [[4, 20], [4, 20], [4, 20], [4, 13]],
  };
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" stroke="currentColor" strokeWidth="2.25" strokeLinecap="round" aria-hidden="true">
      {spans[alignment].map(([from, to], index) => (
        <line key={index} x1={from} x2={to} y1={5 + index * 4.7} y2={5 + index * 4.7} />
      ))}
    </svg>
  );
}

/** A value with one step either way and a way back to normal. */
function Stepper({ label, value, onStep, onReset }: { label: string; value: string; onStep: (by: number) => void; onReset: () => void }) {
  return (
    <div className="format-row">
      <span>{label}</span>
      <span className="format-group">
        <button type="button" title={`Less ${label.toLowerCase()}`} onClick={() => onStep(-1)}>
          <Minus />
        </button>
        <output>{value}</output>
        <button type="button" title={`More ${label.toLowerCase()}`} onClick={() => onStep(1)}>
          <Plus />
        </button>
      </span>
      <button type="button" className="format-reset" title="Back to normal" aria-label={`${label}: back to normal`} onClick={onReset}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.25" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M3 12a9 9 0 1 0 3-6.7L3 8" />
          <path d="M3 3v5h5" />
        </svg>
      </button>
    </div>
  );
}

/** The two signs on a stepper, drawn rather than typed so they sit level with each other. */
const Minus = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" aria-hidden="true">
    <path d="M5 12h14" />
  </svg>
);

const Plus = () => (
  <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" aria-hidden="true">
    <path d="M12 5v14" />
    <path d="M5 12h14" />
  </svg>
);

/** A colour the way an `<input type="color">` spells it. */
function rgbHex(color: TitanPdfCanvasColor): string {
  const byte = (value: number) =>
    Math.round(Math.min(1, Math.max(0, value)) * 255)
      .toString(16)
      .padStart(2, "0");
  return `#${byte(color.red)}${byte(color.green)}${byte(color.blue)}`;
}

/** Exposed for tests: the reading of an editor's text and formatting. */
export const readEditor = read;
