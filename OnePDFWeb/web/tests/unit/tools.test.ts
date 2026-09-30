/**
 * The tool list, and its agreement with the phone's.
 *
 * Two front-ends over one engine are meant to offer the same document editor.
 * A tool that exists on one and not the other is not a small inconsistency: it
 * is a user who cannot do on their phone what they did in the browser an hour
 * earlier, with nothing on screen to explain why.
 *
 * So this reads the phone's own `tools.dart` and checks the two lists name the
 * same tools with the same gestures. It reads the file rather than a copy of
 * the list, because a copy is a third thing to keep in step.
 */

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

import {
  boxRect,
  checkGrouping,
  groups,
  isDragged,
  isPlaceholder,
  isSegment,
  markOpacity,
  newTextSize,
  specOf,
  tools,
  toolsIn,
  worthDrawing,
  type DragBox,
  type Tool,
  type ToolGesture,
} from "../../src/app/tools";

/** `app/lib/src/ui/tools.dart`, as text. */
function phoneTools(): { tool: string; gesture: string }[] {
  const path = fileURLToPath(new URL("../../../../app/lib/src/ui/tools.dart", import.meta.url));
  const source = readFileSync(path, "utf8");
  // Each entry is `name('Label', Icons.thing, ToolGesture.gesture),`.
  const entries = [...source.matchAll(/^\s{2}([a-zA-Z]+)\('[^']*',\s*Icons\.[a-zA-Z0-9_]+,\s*ToolGesture\.([a-zA-Z]+)\)/gm)];
  return entries.map(([, tool, gesture]) => ({ tool: tool!, gesture: gesture! }));
}

describe("the tools", () => {
  it("are all in exactly one group", () => {
    // A tool in no group is armed by nothing; a tool in two makes the rail
    // contradict itself.
    const { ungrouped, emptyGroups } = checkGrouping();
    expect(ungrouped).toEqual([]);
    expect(emptyGroups).toEqual([]);
    expect(tools).toHaveLength(18);
    expect(groups.flatMap((entry) => toolsIn(entry.group))).toHaveLength(tools.length);
  });

  it("have names nothing else in the toolbar shares", () => {
    // The tool row and the group row sit in the same toolbar. A tool called
    // "Draw" inside a group called "Draw" gives two controls one name: a
    // person cannot tell which the label refers to, and a screen reader reads
    // them identically. It also made the audit script ambiguous, which is how
    // it was found.
    const labels = [...tools.map((spec) => spec.label), ...groups.map((entry) => entry.label)];
    const duplicated = labels.filter((label, index) => labels.indexOf(label) !== index);
    expect(duplicated).toEqual([]);
  });

  it("each say how they are used", () => {
    // The page dispatches on the gesture, so a gesture nothing handles would
    // be a tool that does nothing.
    const known: ToolGesture[] = ["select", "rectangle", "segment", "tap", "markup", "freehand"];
    for (const spec of tools) {
      expect(known, spec.label).toContain(spec.gesture);
    }
    expect(specOf("select").gesture).toBe("select");
    expect(specOf("note").gesture).toBe("tap");
    expect(specOf("ink").gesture).toBe("freehand");
    expect(specOf("highlight").gesture).toBe("markup");
  });

  it("draw a line and an arrow as a direction, not as a box", () => {
    // A box sorts its corners, so a tool given one cannot know which end the
    // pointer finished on, and the engine draws an arrowhead at the second
    // point it is given. That is why every arrow pointed south-east.
    expect(tools.filter(isSegment).map((spec) => spec.tool)).toEqual(["line", "arrow"]);
    for (const spec of tools.filter(isSegment)) {
      expect(isDragged(spec), spec.label).toBe(true);
    }
    expect(isSegment(specOf("rectangle"))).toBe(false);
    expect(isSegment(specOf("image"))).toBe(false);
  });

  it("keep both ends of a drag, whichever way it went", () => {
    const upLeft: DragBox = { from: { x: 80, y: 90 }, to: { x: 20, y: 30 } };
    // The ends are untouched: this is what makes an arrow point north-west.
    expect(upLeft.from).toEqual({ x: 80, y: 90 });
    expect(upLeft.to).toEqual({ x: 20, y: 30 });
    // The rectangle between them is still sorted, for the tools that fill
    // one, so the engine is never handed a negative width.
    expect(boxRect(upLeft)).toEqual({ left: 20, top: 30, width: 60, height: 60 });
  });

  it("act on a flat line, which has a box of no height", () => {
    // Measuring a line by its bounding box is why a horizontal line: the
    // commonest line anyone draws: was silently thrown away.
    const flat: DragBox = { from: { x: 10, y: 50 }, to: { x: 90, y: 50 } };
    expect(boxRect(flat).height).toBe(0);
    expect(worthDrawing(specOf("line"), flat)).toBe(true);
    expect(worthDrawing(specOf("arrow"), flat)).toBe(true);
    // The same drag as a rectangle really is nothing: a box of no height has
    // no inside.
    expect(worthDrawing(specOf("rectangle"), flat)).toBe(false);

    const upright: DragBox = { from: { x: 50, y: 10 }, to: { x: 50, y: 90 } };
    expect(worthDrawing(specOf("line"), upright)).toBe(true);

    // A click that slipped is not a drag, for any tool.
    const twitch: DragBox = { from: { x: 20, y: 20 }, to: { x: 21, y: 21 } };
    for (const spec of tools.filter(isDragged)) {
      expect(worthDrawing(spec, twitch), spec.label).toBe(false);
    }
  });

  it("say which tools have nothing to preview but their frame", () => {
    for (const tool of ["text", "textBox", "stamp", "image", "link"] as Tool[]) {
      expect(isPlaceholder(specOf(tool)), tool).toBe(true);
      expect(isDragged(specOf(tool)), tool).toBe(true);
    }
    // A shape is not one: it is drawn as itself while the pointer moves.
    for (const tool of ["rectangle", "ellipse", "line", "arrow", "redact"] as Tool[]) {
      expect(isPlaceholder(specOf(tool)), tool).toBe(false);
    }
  });

  it("let a highlighter through and keep every other mark solid", () => {
    expect(markOpacity(specOf("highlight"))).toBeLessThan(1);
    for (const spec of tools.filter((entry) => entry.tool !== "highlight")) {
      expect(markOpacity(spec), spec.label).toBe(1);
    }
  });

  it("name a mark only when they make one, and a shape only when they draw one", () => {
    expect(tools.filter((spec) => spec.markup !== null).map((spec) => spec.tool)).toEqual([
      "highlight",
      "underline",
      "strikeOut",
      "squiggly",
    ]);
    expect(tools.filter((spec) => spec.shape !== null).map((spec) => spec.tool)).toEqual([
      "rectangle",
      "ellipse",
      "line",
      "arrow",
    ]);
    // Every marking tool is used by dragging across words, and nothing else is.
    for (const spec of tools) {
      expect(spec.gesture === "markup", spec.label).toBe(spec.markup !== null);
    }
  });

  it("are the same tools the phone offers, used the same way", () => {
    const phone = phoneTools();
    expect(phone.length, "the phone's tools.dart could not be read").toBeGreaterThan(0);

    expect(phone.map((entry) => entry.tool).sort()).toEqual([...tools.map((spec) => spec.tool)].sort());
    for (const entry of phone) {
      expect(specOf(entry.tool as Tool).gesture, entry.tool).toBe(entry.gesture);
    }
  });

  it("take a new line of text's size from the box it was drawn in", () => {
    // The engine draws new text at its own natural width, so the box's width
    // says nothing about how big it should be, only its height can. This is
    // the same rule `app/lib/src/ui/tools.dart` keeps, read below.
    expect(newTextSize(12)).toBe(12);
    expect(newTextSize(40)).toBe(40);
    expect(newTextSize(0)).toBe(6);
    expect(newTextSize(-5)).toBe(6);
    expect(newTextSize(4000)).toBe(96);
    expect(newTextSize(Number.NaN)).toBe(12);
    expect(newTextSize(Number.POSITIVE_INFINITY)).toBe(12);
  });

  it("clamp new text to the same sizes the phone does", () => {
    // Read out of `tools.dart` rather than copied: a copy is a third thing to
    // keep in step, and the two front-ends are meant to behave alike.
    const path = fileURLToPath(new URL("../../../../app/lib/src/ui/tools.dart", import.meta.url));
    const source = readFileSync(path, "utf8");
    const clamp = /boxHeight\.clamp\(([\d.]+), ([\d.]+)\)/.exec(source);
    expect(clamp, "the phone's newTextSize could not be read").not.toBeNull();
    expect(newTextSize(0)).toBe(Number(clamp![1]));
    expect(newTextSize(1e9)).toBe(Number(clamp![2]));
  });
});
