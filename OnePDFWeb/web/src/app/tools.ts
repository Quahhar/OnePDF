/**
 * What a drag on the page does.
 *
 * `select` reaches the text already there: click a paragraph to retype it,
 * drag it to move it, drag the handles on its box to re-wrap it. Everything
 * else puts something new on the page, and each one names the *gesture* that
 * places it rather than being handled by a branch of its own. `PageView`
 * dispatches on the gesture, so a tool added here is armed the moment it
 * exists.
 *
 * This list is the same one the phone app keeps in `app/lib/src/ui/tools.dart`,
 * deliberately: the two front-ends are meant to offer the same document
 * editor, and a tool that exists on one and not the other is a bug report
 * waiting to happen. `tools.test.ts` checks the two lists against each other.
 */

import type { TitanPdfMarkupKind, TitanPdfShapeKind } from "../engine/generated/api";
import { msg } from "../i18n";

export type Tool =
  | "select"
  | "text"
  | "textBox"
  | "highlight"
  | "underline"
  | "strikeOut"
  | "squiggly"
  | "note"
  | "ink"
  | "rectangle"
  | "ellipse"
  | "line"
  | "arrow"
  | "polygon"
  | "stamp"
  | "image"
  | "link"
  | "redact";

/**
 * How a tool is used on the page.
 *
 * `segment` is a drag from one point to another, kept the way round the finger
 * went. A line and an arrow are not boxes: a box sorts its corners, and which
 * corner the drag finished on is exactly what those two need to know: the
 * engine draws an arrowhead at the second point it is given. Handing them a
 * sorted box is what made every arrow in both front-ends point south-east.
 */
export type ToolGesture = "select" | "rectangle" | "segment" | "tap" | "markup" | "freehand";

/** The families the tool row is divided into. */
export type ToolGroup = "edit" | "comment" | "draw" | "insert" | "protect";

export interface ToolSpec {
  tool: Tool;
  label: string;
  group: ToolGroup;
  gesture: ToolGesture;
  /** The mark it makes, when it makes one. */
  markup: TitanPdfMarkupKind | null;
  /** The shape a dragged box becomes, when it becomes one. */
  shape: TitanPdfShapeKind | null;
  /**
   * What this tool draws in until someone chooses otherwise, as CSS.
   *
   * A highlighter is yellow and a pen is red because that is what those
   * objects are. A shape follows no such convention: it keeps whatever colour
   * was last chosen, which is why these are empty. The colour control
   * overrides all of them: it used to override none of them.
   */
  color: string;
}

const MARK_RED = "#e53935";
const MARK_YELLOW = "#ffeb3b";

/** A drag across the page: both ends, in page points. */
export interface DragBox {
  from: { x: number; y: number };
  to: { x: number; y: number };
}

/** The two ends sorted into a rectangle, for the tools that fill one. */
export function boxRect(box: DragBox): { left: number; top: number; width: number; height: number } {
  return {
    left: Math.min(box.from.x, box.to.x),
    top: Math.min(box.from.y, box.to.y),
    width: Math.abs(box.to.x - box.from.x),
    height: Math.abs(box.to.y - box.from.y),
  };
}

/** How far the drag actually travelled. */
export const boxLength = (box: DragBox): number =>
  Math.hypot(box.to.x - box.from.x, box.to.y - box.from.y);

/**
 * The size new text is drawn at, from the height of the box it was drawn in.
 *
 * A box dragged tall gets big letters and a shallow one gets small letters,
 * which is the only thing the drag can be saying: the engine draws a line of
 * new text at its own natural width, so the box's *width* says nothing about
 * its size. Clamped at both ends: a flick should not produce type too small to
 * see or a single letter filling the page.
 *
 * The phone keeps the same rule in `app/lib/src/ui/tools.dart`.
 */
export const newTextSize = (boxHeight: number): number =>
  Number.isFinite(boxHeight) ? Math.min(96, Math.max(6, boxHeight)) : 12;

/** Needs a drag to say where it goes: a box for most tools, a direction for a line or an arrow. */
export const isDragged = (spec: ToolSpec): boolean =>
  spec.gesture === "rectangle" || spec.gesture === "segment";

/** The drag is a direction rather than a box. */
export const isSegment = (spec: ToolSpec): boolean => spec.gesture === "segment";

/**
 * Draws a box whose contents are chosen after it is drawn: a picture, a link,
 * some typing. There is nothing to show inside the frame while it is being
 * dragged, so the frame has to say what is going in it.
 */
export const isPlaceholder = (spec: ToolSpec): boolean =>
  spec.tool === "text" ||
  spec.tool === "textBox" ||
  spec.tool === "stamp" ||
  spec.tool === "image" ||
  spec.tool === "link";

/** How solid a tool's mark is. A highlighter has to let the words through. */
export const markOpacity = (spec: ToolSpec): number => (spec.tool === "highlight" ? 0.4 : 1);

/**
 * Whether a drag says enough for the tool to act on it.
 *
 * A box tool needs a box. A line or an arrow needs only a length, and
 * measuring one by the height of its bounding rectangle is why a flat line:
 * the commonest line anyone draws: was silently thrown away.
 */
export const worthDrawing = (spec: ToolSpec, box: DragBox): boolean => {
  if (isSegment(spec)) return boxLength(box) >= 4;
  const rect = boxRect(box);
  return rect.width >= 6 && rect.height >= 6;
};

/**
 * Every tool, in the order they are offered. The toolbar is built from this
 * list, so a tool cannot be added without a control to arm it.
 */
export const tools: ToolSpec[] = [
  { tool: "select", label: msg("Select"), group: "edit", gesture: "select", markup: null, shape: null, color: "" },
  { tool: "text", label: msg("Add text"), group: "edit", gesture: "rectangle", markup: null, shape: null, color: "" },

  { tool: "highlight", label: msg("Highlight"), group: "comment", gesture: "markup", markup: "highlight", shape: null, color: MARK_YELLOW },
  { tool: "underline", label: msg("Underline"), group: "comment", gesture: "markup", markup: "underline", shape: null, color: MARK_RED },
  { tool: "strikeOut", label: msg("Strike out"), group: "comment", gesture: "markup", markup: "strikeOut", shape: null, color: MARK_RED },
  { tool: "squiggly", label: msg("Squiggly"), group: "comment", gesture: "markup", markup: "squiggly", shape: null, color: MARK_RED },
  { tool: "note", label: msg("Note"), group: "comment", gesture: "tap", markup: null, shape: null, color: "#ffd54f" },
  { tool: "textBox", label: msg("Text box"), group: "comment", gesture: "rectangle", markup: null, shape: null, color: MARK_RED },

  { tool: "ink", label: msg("Freehand"), group: "draw", gesture: "freehand", markup: null, shape: null, color: "" },
  { tool: "rectangle", label: msg("Rectangle"), group: "draw", gesture: "rectangle", markup: null, shape: "rectangle", color: "" },
  { tool: "ellipse", label: msg("Ellipse"), group: "draw", gesture: "rectangle", markup: null, shape: "ellipse", color: "" },
  { tool: "line", label: msg("Line"), group: "draw", gesture: "segment", markup: null, shape: "line", color: "" },
  { tool: "arrow", label: msg("Arrow"), group: "draw", gesture: "segment", markup: null, shape: "arrow", color: "" },
  { tool: "polygon", label: msg("Polygon"), group: "draw", gesture: "freehand", markup: null, shape: null, color: "" },

  { tool: "image", label: msg("Image"), group: "insert", gesture: "rectangle", markup: null, shape: null, color: "" },
  { tool: "link", label: msg("Link"), group: "insert", gesture: "rectangle", markup: null, shape: null, color: "#1e88e5" },
  { tool: "stamp", label: msg("Stamp"), group: "insert", gesture: "rectangle", markup: null, shape: null, color: MARK_RED },

  { tool: "redact", label: msg("Redact"), group: "protect", gesture: "rectangle", markup: null, shape: null, color: "#000000" },
];

export const groups: { group: ToolGroup; label: string }[] = [
  { group: "edit", label: msg("Edit") },
  { group: "comment", label: msg("Comment") },
  { group: "draw", label: msg("Draw") },
  { group: "insert", label: msg("Insert") },
  { group: "protect", label: msg("Protect") },
];

export const specOf = (tool: Tool): ToolSpec => tools.find((spec) => spec.tool === tool) ?? tools[0]!;

export const toolsIn = (group: ToolGroup): ToolSpec[] => tools.filter((spec) => spec.group === group);

/**
 * Tools named by no group, and groups naming no tool.
 *
 * Returns empty arrays when the grouping is sound. Exposed rather than
 * asserted so a test can name exactly what is wrong: a tool in no group is
 * armed by nothing, which is the failure this file exists to prevent.
 */
export function checkGrouping(): { ungrouped: Tool[]; emptyGroups: ToolGroup[] } {
  const known = new Set(groups.map((entry) => entry.group));
  return {
    ungrouped: tools.filter((spec) => !known.has(spec.group)).map((spec) => spec.tool),
    emptyGroups: groups.filter((entry) => toolsIn(entry.group).length === 0).map((entry) => entry.group),
  };
}
