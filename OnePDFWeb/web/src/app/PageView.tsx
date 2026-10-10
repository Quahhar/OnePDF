import {
  useCallback,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
  type Ref,
} from "react";

import type { Engine } from "../engine/client";
import { EngineError } from "../engine/errors";
import type {
  TitanPdfCanvasBounds,
  TitanPdfCanvasPage,
  TitanPdfFontChoice,
  TitanPdfTextBlock,
  TitanPdfTextFormat,
  TitanPdfTextLayout,
} from "../engine/generated/api";
import { locale, localeInfo, msg, t } from "../i18n";
import { collisions, named } from "./collisions";
import { documentFonts } from "./documentFonts";
import { prepareLibraryFonts, showLibraryFamily } from "./libraryFonts";
import { trackEdit } from "./pendingEdits";
import { dragEdge, dropPlace, edgePush, type DropPlace, type Edge } from "./drag";
import { markupRegions } from "./markup";
import { colorOf } from "./palette";
import { paperColor } from "./paper";
import { isWorded, pickImage, type PlacementContent } from "./placement";
import {
  boxRect,
  isDragged,
  isPlaceholder,
  isSegment,
  markOpacity,
  newTextSize,
  specOf,
  worthDrawing,
  type DragBox,
  type Tool,
  type ToolSpec,
} from "./tools";
import { RichEditor, type LoadedFonts } from "./RichEditor";

interface Props {
  engine: Engine;
  documentId: number;
  pageIndex: number;
  /** Changes whenever the document may have; the page is read and drawn again. */
  version: number;
  /** What a drag on the page does; `null` while the file is only being read. */
  tool: Tool | null;
  /**
   * The colour and width the armed tool draws in, as the page will show it.
   *
   * Passed in rather than read from the tool so that what a drag shows is what
   * the engine is about to draw. The preview used to be the colour written
   * into the tool, so a pen set to blue drew a red line and turned blue a
   * second later.
   */
  markColor: string;
  strokeWidth: number;
  /** Regions marked for redaction on this page, drawn until they are applied. */
  redactions: { left: number; top: number; width: number; height: number }[];
  /**
   * A region was marked for redaction.
   *
   * Marks are deliberately *not* put in the document: redaction is mark,
   * review, then apply, and a mark that had already changed the file could not
   * be taken back. The app holds them until they are applied.
   */
  onRedact: (region: { pageIndex: number; left: number; top: number; width: number; height: number }) => void;
  onEdited: () => void;
  onError: (message: string) => void;
  /** What the tools that put words or a picture down are holding, from the side panel. */
  content: PlacementContent;
  /**
   * A box was drawn, or a spot clicked, for a tool whose words have not been
   * typed yet. The box waits on the page and the panel asks for the words;
   * `placer` finishes or drops it.
   */
  onWaiting: (tool: Tool | null) => void;
  placer: Ref<Placer>;
  /** Something was put down: the panel empties the fields that are used once. */
  onPlaced: (tool: Tool) => void;
  /** Where the paragraph editor puts its formatting controls: the side panel. */
  textControls: HTMLElement | null;
  /** A paragraph was opened for typing, or closed. */
  onEditingChange: (editing: boolean) => void;
  /** A stretch of this page to point out, a search result, in page points. */
  found: TitanPdfCanvasBounds | null;
}

/** Finishes, or drops, a placement that is waiting for its words. */
export interface Placer {
  place: () => Promise<void>;
  cancel: () => void;
}

/** A box drawn, or a spot clicked, for words not yet typed. */
interface Waiting {
  spec: ToolSpec;
  box: DragBox | null;
  at: Point | null;
}

interface Editing {
  block: TitanPdfTextBlock;
  paper: string | null;
  /** Where the click that opened it landed, in client pixels, for the caret. */
  caret: { x: number; y: number } | null;
  refusal: string | null;
  saving: boolean;
}

/** How far a pointer has to travel before a press counts as a move, in CSS pixels. */
const DRAG_SLOP = 4;

/** How long a finger has to rest on a paragraph to pick it up, in milliseconds. */
const PRESS_DELAY = 450;

/**
 * How near a paragraph's edge or centre has to come to another's, or to the
 * page's: to line up with it exactly, in CSS pixels.
 */
const SNAP_REACH = 8;

/**
 * How close to the edge of the window a paragraph has to be carried before the
 * view follows it, and how far it goes in a frame at the very edge. Both in
 * CSS pixels.
 */
const EDGE_BAND = 72;
const EDGE_SPEED = 14;

/**
 * What a drag has hold of: the whole paragraph, or one side of its box.
 * `move` carries it; `left` and `right` lengthen the box that way, which
 * re-wraps the lines inside it.
 */
type Grip = "move" | Edge;

/** Where a drag has got to, whichever handle it has hold of. */
interface Reached {
  bounds: TitanPdfCanvasBounds;
  dx: number;
  dy: number;
  verticalGuide: number | null;
  horizontalGuide: number | null;
}

/** What is being carried, while a paragraph is. */
interface Carry {
  block: TitanPdfTextBlock;
  grip: Grip;
  /** Where on the paragraph it was taken hold of, in page points. */
  grabX: number;
  grabY: number;
  /** Everything lifted off the page with it, in page points. */
  lift: TitanPdfCanvasBounds;
  /** The page behind it, and its own pixels, both read off the page as drawn. */
  paper: string | null;
  lifted: string | null;
  /** Past the slop, or picked up by a long press: this is a move, not a click. */
  moved: boolean;
  /** Where it has got to, once it has moved. */
  place: Reached | null;
  /** The pointer's last place in the window, for following it to the edge. */
  clientX: number;
  clientY: number;
}

/**
 * How big the handles on a box may be, in CSS pixels. Three of them sit on a
 * box's own lines, so on a small paragraph they are shrunk rather than left to
 * cover the words they belong to: a date or a recognised word is a box only a
 * few pixels tall.
 */
function gripSize(bounds: TitanPdfCanvasBounds, cssScale: number): number {
  const across = bounds.width * cssScale;
  const down = bounds.height * cssScale;
  return Math.max(10, Math.min(28, down * 1.6, across / 3));
}

/** A point in page coordinates. */
interface Point {
  x: number;
  y: number;
}

/**
 * A mark the pointer has finished making, drawn over the page until the
 * engine's own drawing of it arrives.
 *
 * It holds what the tool was given rather than a picture of it, so the same
 * code draws the drag under the pointer and the mark left behind it and the
 * two cannot look different from each other.
 */
interface Afterglow {
  spec: ToolSpec;
  box: DragBox | null;
  stroke: Point[];
  marking: TitanPdfCanvasBounds[];
  color: string;
  width: number;
  /** The document version it was drawn over; it goes once the page is past it. */
  version: number;
}

/**
 * Whose name goes on a comment.
 *
 * A PDF annotation carries an author and readers show it. Nothing here knows
 * the user's name, and inventing one would put a stranger's name on their
 * comment, so it says what is true.
 */
const AUTHOR = "OnePDF";

/**
 * The element the page scrolls inside, or null when it is the window's own
 * scroll. The workspace scrolls its canvas rather than the window, so the
 * top bar and the side panel stay where they are.
 */
function scrollerOf(element: HTMLElement | null): HTMLElement | null {
  return element?.closest<HTMLElement>("[data-scroller]") ?? null;
}

/**
 * A pointer handler that only hears the first finger. A second finger is the
 * start of a two-finger scroll, never a second stroke or the end of the first.
 */
function primaryOnly(handler: ((event: ReactPointerEvent<HTMLElement>) => void) | undefined) {
  return (
    handler &&
    ((event: ReactPointerEvent<HTMLElement>) => {
      if (event.isPrimary) handler(event);
    })
  );
}

/** The midpoint of the first two fingers on the screen. */
const midpoint = (touches: TouchList) => ({
  x: (touches[0]!.clientX + touches[1]!.clientX) / 2,
  y: (touches[0]!.clientY + touches[1]!.clientY) / 2,
});

/**
 * The most pixels a page is drawn in. A phone zoomed in at three times its
 * screen's density would ask for more than iOS lets a canvas hold (about
 * 16.7 million), and would draw nothing at all.
 */
const MAX_PIXELS = 12_000_000;

/**
 * The largest box of `aspect` (width ÷ height) that fits inside `box`, centred
 * in it. A null aspect leaves the box alone.
 *
 * Nobody drags a box that happens to be 3:2, and a photograph stretched to
 * fill one is the first thing anyone notices. The drag says how big and where;
 * the picture says what shape.
 */
function fitWithin(box: TitanPdfCanvasBounds, aspect: number | null): TitanPdfCanvasBounds {
  if (aspect === null || !Number.isFinite(aspect) || aspect <= 0) return box;
  if (box.width <= 0 || box.height <= 0) return box;
  const wide = box.width / box.height < aspect;
  const width = wide ? box.width : box.height * aspect;
  const height = wide ? box.width / aspect : box.height;
  return {
    left: box.left + (box.width - width) / 2,
    top: box.top + (box.height - height) / 2,
    width,
    height,
  };
}

/**
 * A paragraph's first words, for naming the control that opens it.
 *
 * The whole paragraph used to be the accessible name. On a CV that is three
 * lines of prose, newlines and all: a screen reader reads every word of it
 * before saying what the control does, and it collides with every other label
 * on the page: "tools like Nginx" inside a paragraph made that button answer
 * to "Tools". The control is named; the text belongs to the editor it opens.
 */
function summarise(text: string): string {
  const line = text.replace(/\s+/g, " ").trim();
  return line.length <= 60 ? line : `${line.slice(0, 57)}…`;
}


/**
 * How a mark is drawn over the words while it is being dragged, so what is
 * released is what was seen: a highlighter behind the words, a pen on them.
 */
function markStyle(
  region: TitanPdfCanvasBounds,
  cssScale: number,
  spec: ToolSpec,
  color: string,
): CSSProperties {
  const left = region.left * cssScale;
  const top = region.top * cssScale;
  const width = region.width * cssScale;
  const height = region.height * cssScale;
  switch (spec.markup) {
    case "highlight":
      return { left, top, width, height, background: color, opacity: 0.4 };
    case "underline":
      return { left, top: top + height - 2, width, height: 2, background: color };
    case "strikeOut":
      return { left, top: top + height / 2 - 1, width, height: 2, background: color };
    case "squiggly":
      // A wave along the foot of the line, a third of its height a step.
      return {
        left,
        top: top + height - 4,
        width,
        height: 4,
        backgroundImage: `repeating-linear-gradient(135deg, ${color} 0 2px, transparent 2px 4px)`,
      };
    default:
      return { left, top, width, height };
  }
}

/**
 * A dragged tool, drawn as what it will put on the page.
 *
 * This is the whole of the fix for "everything shows a red rectangle before
 * placing": a line was previewed as a box, an arrow as a box, a picture as a
 * box, every one of them outlined in the same red. A shape is now drawn as
 * that shape in its own colour and width, a redaction as the black box it
 * becomes, and a tool whose contents are picked afterwards gets a dashed frame
 * saying what is going in it and how big it is.
 */
function Drafting({
  spec,
  box,
  stroke,
  color,
  width,
  cssScale,
}: {
  spec: ToolSpec;
  box: DragBox | null;
  stroke: Point[];
  color: string;
  width: number;
  cssScale: number;
}) {
  if (cssScale <= 0) return null;
  const at = (point: Point) => ({ x: point.x * cssScale, y: point.y * cssScale });
  const line = width * cssScale;

  if (stroke.length > 1) {
    return (
      <svg className="drawing-stroke" aria-hidden="true">
        <polyline
          points={stroke.map((point) => `${point.x * cssScale},${point.y * cssScale}`).join(" ")}
          fill="none"
          stroke={color}
          strokeWidth={Math.max(line, 1)}
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
    );
  }
  if (box === null) return null;

  const rect = boxRect(box);
  const frame = {
    left: rect.left * cssScale,
    top: rect.top * cssScale,
    width: rect.width * cssScale,
    height: rect.height * cssScale,
  };

  if (isSegment(spec)) {
    const from = at(box.from);
    const to = at(box.to);
    const along = Math.hypot(to.x - from.x, to.y - from.y);
    // The head goes at the end the pointer finished on, which is the whole
    // reason both ends are kept.
    const head = spec.tool === "arrow" ? headPath(from, to, along, line) : null;
    return (
      <svg className="drawing-stroke" aria-hidden="true">
        <line
          x1={from.x}
          y1={from.y}
          x2={to.x}
          y2={to.y}
          stroke={color}
          strokeWidth={Math.max(line, 1)}
          strokeLinecap="round"
        />
        {head && <polygon points={head} fill={color} />}
      </svg>
    );
  }

  if (spec.tool === "ellipse") {
    return (
      <svg className="drawing-stroke" aria-hidden="true">
        <ellipse
          cx={frame.left + frame.width / 2}
          cy={frame.top + frame.height / 2}
          rx={Math.max(frame.width / 2, 0)}
          ry={Math.max(frame.height / 2, 0)}
          fill="none"
          stroke={color}
          strokeWidth={Math.max(line, 1)}
        />
      </svg>
    );
  }

  if (spec.tool === "rectangle") {
    return (
      <svg className="drawing-stroke" aria-hidden="true">
        <rect
          x={frame.left}
          y={frame.top}
          width={frame.width}
          height={frame.height}
          fill="none"
          stroke={color}
          strokeWidth={Math.max(line, 1)}
        />
      </svg>
    );
  }

  if (spec.tool === "redact") {
    return <span className="redaction" aria-hidden="true" style={pixels(frame)} />;
  }

  // Everything left draws a frame whose contents are chosen after it: the
  // label is what stops it being an unexplained coloured box.
  return (
    <span className="drawing-box" aria-hidden="true" style={pixels(frame)}>
      {isPlaceholder(spec) && (
        <span className="drawing-label">
          {t(spec.label)} {Math.round(rect.width)} × {Math.round(rect.height)} pt
        </span>
      )}
    </span>
  );
}

const pixels = (frame: { left: number; top: number; width: number; height: number }): CSSProperties => ({
  left: `${frame.left}px`,
  top: `${frame.top}px`,
  width: `${frame.width}px`,
  height: `${frame.height}px`,
});

/** The three corners of an arrowhead at `to`, pointing away from `from`. */
function headPath(from: Point, to: Point, along: number, line: number): string | null {
  if (along < 0.01) return null;
  const unit = { x: (to.x - from.x) / along, y: (to.y - from.y) / along };
  // Big enough to read at a hairline width, never longer than the arrow.
  const arm = Math.min(along, Math.max(line * 4, 8));
  const across = { x: -unit.y * arm * 0.42, y: unit.x * arm * 0.42 };
  const base = { x: to.x - unit.x * arm, y: to.y - unit.y * arm };
  return [
    `${to.x},${to.y}`,
    `${base.x + across.x},${base.y + across.y}`,
    `${base.x - across.x},${base.y - across.y}`,
  ].join(" ");
}

/**
 * Where a search result is, outlined on the page and brought into view.
 */
function FoundMark({ bounds, cssScale }: { bounds: TitanPdfCanvasBounds; cssScale: number }) {
  const mark = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    mark.current?.scrollIntoView({ block: "center", inline: "nearest", behavior: "smooth" });
  }, [bounds]);
  const margin = 3;
  return (
    <span
      ref={mark}
      className="found"
      aria-hidden="true"
      style={{
        left: bounds.left * cssScale - margin,
        top: bounds.top * cssScale - margin,
        width: bounds.width * cssScale + 2 * margin,
        height: bounds.height * cssScale + 2 * margin,
      }}
    />
  );
}

/** What a paragraph under the pointer draws. */
interface CarryView {
  blockId: number;
  grip: Grip;
  lift: TitanPdfCanvasBounds;
  paper: string | null;
  lifted: string | null;
  place: Reached;
}

/**
 * One page, drawn by the engine, with its paragraphs laid over it. Clicking a
 * paragraph opens it for typing in place, in the document's own fonts and
 * formatting; leaving the box, or Ctrl+Enter, rewrites it in the document;
 * Escape leaves it as it was.
 *
 * Dragging a paragraph instead, with a mouse straight away, with a finger
 * after a press: picks it up and puts it down somewhere else on the page. It
 * travels as itself, drawn from the page's own pixels, and lines up with the
 * paragraphs around it and with the page as it passes them.
 */
export function PageView({
  engine,
  documentId,
  pageIndex,
  version,
  tool,
  markColor,
  strokeWidth,
  redactions,
  onRedact,
  onEdited,
  onError,
  content,
  onWaiting,
  placer,
  onPlaced,
  textControls,
  onEditingChange,
  found,
}: Props) {
  const frame = useRef<HTMLDivElement>(null);
  const sheet = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [width, setWidth] = useState(0);
  const [page, setPage] = useState<TitanPdfCanvasPage | null>(null);
  const [blocks, setBlocks] = useState<TitanPdfTextBlock[]>([]);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [drawnVersion, setDrawnVersion] = useState<number | null>(null);
  const [fonts, setFonts] = useState<LoadedFonts>(new Map());
  /** The families text on this document can be set in, for the font control. */
  const [faces, setFaces] = useState<TitanPdfFontChoice[]>([]);

  /** A paragraph just written, to see what it runs into once the page is read again. */
  const written = useRef<{ before: TitanPdfTextBlock; text: string } | null>(null);

  // A drag is mutable and per-frame; only what is drawn goes through state.
  const carry = useRef<Carry | null>(null);
  const press = useRef<number | null>(null);
  const swallowClick = useRef(false);
  const [carrying, setCarrying] = useState<number | null>(null);
  const [carried, setCarried] = useState<CarryView | null>(null);
  /** The paragraph whose box, and so whose handles, is showing. */
  const [showing, setShowing] = useState<number | null>(null);
  /** The words a mark is being dragged across, while one is. */
  const mark = useRef<{ from: { x: number; y: number } } | null>(null);
  const [marking, setMarking] = useState<TitanPdfCanvasBounds[]>([]);
  // Reading shares Select's spec for what it draws (nothing) and is told apart below.
  const reading = tool === null;
  const spec = specOf(tool ?? "select");
  /**
   * Whether the armed tool reaches the text already on the page.
   *
   * Only Select does. Every other tool puts something *new* down, and while
   * one of them is armed the paragraphs must be inert: no box under the
   * pointer, no handles, no click that opens the editor, no drag that carries
   * a paragraph away.
   *
   * This is one rule rather than a check at each of the four places that used
   * to decide for themselves, because they disagreed. The paragraph overlay is
   * a layer of buttons sitting over the whole page, so "the tool is armed but
   * the paragraphs still take the clicks" is not a cosmetic fault: it means a
   * rectangle drawn across a line of text opened the text for editing and
   * dragged the paragraph instead of drawing anything.
   */
  const reachesText = !reading && spec.gesture === "select";

  // The panel's fields, read at the moment something is put down rather than
  // when the gesture began: a person may type the words after drawing the box.
  const contentNow = useRef(content);
  contentNow.current = content;
  const [waiting, setWaiting] = useState<Waiting | null>(null);

  // A box drawn for one tool, or on one page, means nothing to another.
  useEffect(() => setWaiting(null), [tool, pageIndex]);
  useEffect(() => onWaiting(waiting?.spec.tool ?? null), [waiting, onWaiting]);

  // The side panel shows the paragraph's formatting while one is open.
  const isEditing = editing !== null;
  useEffect(() => onEditingChange(isEditing), [isEditing, onEditingChange]);

  useLayoutEffect(() => {
    const element = frame.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setWidth(Math.floor(entry.contentRect.width));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // The page's size and paragraphs, again after every change.
  useEffect(() => {
    let current = true;
    Promise.all([engine.pdfCanvasPage(documentId, pageIndex), engine.pdfCanvasTextBlocks(documentId, pageIndex)])
      .then(([pageInfo, pageBlocks]) => {
        if (!current) return;
        setPage(pageInfo);
        setBlocks(pageBlocks);
        const check = written.current;
        written.current = null;
        if (check) {
          const hit = collisions(check.before, check.text, pageBlocks);
          const edited = pageBlocks.find((block) => block.text === check.text);
          if (hit.length > 0 && edited) {
            onError(
              `${t("{paragraph} now runs into {others}.", {
                paragraph: named(edited),
                others: new Intl.ListFormat(localeInfo[locale()].tag, { type: "conjunction" }).format(hit.map(named)),
              })} ${t("Shorten it, set it smaller, or drag it where there is room.")}`,
            );
          }
        }
      })
      .catch((error: unknown) => current && onError(String(error instanceof Error ? error.message : error)));
    return () => {
      current = false;
    };
  }, [engine, documentId, pageIndex, version, onError]);

  // The families an editor can set text in: the document's own, the standard
  // faces, and anything registered since. Read again after every change,
  // because registering a font is one.
  useEffect(() => {
    let current = true;
    engine
      .pdfCanvasFonts(documentId)
      .then((listed) => current && setFaces(listed))
      .catch(() => {
        // Without a list the control offers nothing; the rest still works.
      });
    return () => {
      current = false;
    };
  }, [engine, documentId, version]);

  // The fonts the page's text is drawn in, loaded into the browser so a
  // paragraph opened for typing looks like the page.
  useEffect(() => {
    let current = true;
    const keys = blocks.flatMap((block) => block.spans.map((span) => span.fontKey)).filter((key): key is string => key !== null);
    documentFonts(engine, documentId)
      .load(keys)
      .then((loaded) => current && setFonts(loaded))
      .catch(() => {
        // A font the browser will not load is shown in the nearest face instead.
      });
    return () => {
      current = false;
    };
  }, [engine, documentId, blocks]);

  const cssScale = page && width > 0 ? width / page.width : 0;

  // Drawn at the screen's own resolution.
  useEffect(() => {
    if (!page || cssScale === 0) return;
    let current = true;
    const area = page.width * cssScale * page.height * cssScale;
    const pixelRatio = Math.min(window.devicePixelRatio || 1, Math.sqrt(MAX_PIXELS / area));
    engine
      .renderPage(documentId, pageIndex, cssScale * pixelRatio)
      .then((bitmap) => {
        const target = canvas.current;
        if (!current || !target) {
          bitmap.close();
          return;
        }
        target.width = bitmap.width;
        target.height = bitmap.height;
        target.getContext("2d")?.drawImage(bitmap, 0, 0);
        bitmap.close();
        setDrawnVersion(version);
      })
      .catch((error: unknown) => current && onError(String(error instanceof Error ? error.message : error)));
    return () => {
      current = false;
    };
  }, [engine, documentId, pageIndex, page, cssScale, version, onError]);

  const open = useCallback(
    (block: TitanPdfTextBlock, caret: { x: number; y: number } | null = null) => {
      const target = canvas.current;
      const context = target?.getContext("2d", { willReadFrequently: true });
      const pixelScale = target && page ? target.width / page.width : 0;
      const paper =
        context && pixelScale > 0
          ? paperColor(context, {
              left: block.bounds.left * pixelScale,
              top: block.bounds.top * pixelScale,
              width: block.bounds.width * pixelScale,
              height: block.bounds.height * pixelScale,
            })
          : null;
      setEditing({ block, paper, caret, refusal: null, saving: false });
      // Text set in a family of the font library is shown in it as it is
      // typed: the browser has it only once it is loaded.
      const library = new Set(faces.filter((face) => face.source === "library").map((face) => face.family));
      for (const family of new Set(block.spans.map((span) => span.fontFamily))) {
        if (family !== null && library.has(family)) void showLibraryFamily(engine, family);
      }
    },
    [engine, faces, page],
  );

  /**
   * Take a font file from the machine and register it with the document, so
   * text can be set in a face the document never had.
   *
   * The engine cannot open files, so the file is read here and handed over as
   * bytes: the same way the phone app does it. A licence that forbids
   * embedding is refused at registration, while the person is still choosing.
   */
  const addFont = useCallback(async () => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = ".ttf,.otf,font/ttf,font/otf";
    const chosen = new Promise<File | null>((resolve) => {
      input.onchange = () => resolve(input.files?.[0] ?? null);
      input.oncancel = () => resolve(null);
    });
    input.click();
    const file = await chosen;
    if (!file) return;
    try {
      await engine.registerPdfFont(documentId, new Uint8Array(await file.arrayBuffer()));
      setFaces(await engine.pdfCanvasFonts(documentId));
    } catch (error) {
      onError(String(error instanceof Error ? error.message : error));
    }
  }, [engine, documentId, onError]);

  const commit = useCallback(
    (text: string, formats: TitanPdfTextFormat[], layout: TitanPdfTextLayout | null) => {
      if (!editing || editing.saving) return Promise.resolve();
      setEditing({ ...editing, saving: true, refusal: null });
      // Tracked until it reaches the engine: a save or a conversion started
      // while the faces are fetched waits for it (pendingEdits.ts).
      return trackEdit(
        documentId,
        (async () => {
          try {
            // Faces of the font library the edit is set in, fetched first; one
            // that cannot be fetched leaves the text as it was set before.
            await prepareLibraryFonts(engine, documentId, editing.block.elementIds, text, formats);
            await engine.replacePdfCanvasTextBlockFormatted(documentId, editing.block.elementIds, text, formats, layout);
            written.current = { before: editing.block, text };
            setEditing(null);
            onEdited();
          } catch (error) {
            // A refused edit keeps what was typed.
            const refusal = error instanceof EngineError ? error.message : String(error instanceof Error ? error.message : error);
            setEditing({ ...editing, saving: false, refusal });
          }
        })(),
      );
    },
    [editing, engine, documentId, onEdited],
  );

  // ------------------------------------------------------------- carrying

  /**
   * Everything a paragraph draws, taken off the page as drawn: the colour of
   * the page behind it, and a picture of it to carry. The box is grown by the
   * margin the engine leaves around a cover it lays, so a letter that overhangs
   * its paragraph's box travels with it instead of being left behind.
   */
  const lift = useCallback(
    (block: TitanPdfTextBlock) => {
      const target = canvas.current;
      const context = target?.getContext("2d", { willReadFrequently: true });
      const bounds = block.bounds;
      if (!target || !context || !page || page.width <= 0) {
        return { lift: bounds, paper: null, lifted: null };
      }
      const pixelScale = target.width / page.width;
      const margin = 0.12 * (block.fontSize > 0 ? block.fontSize : bounds.height);
      const left = Math.max(0, bounds.left - margin);
      const top = Math.max(0, bounds.top - margin);
      const right = Math.min(page.width, bounds.left + bounds.width + margin);
      const bottom = Math.min(page.height, bounds.top + bounds.height + margin);
      const area: TitanPdfCanvasBounds = { left, top, width: right - left, height: bottom - top };
      const paper = paperColor(context, {
        left: bounds.left * pixelScale,
        top: bounds.top * pixelScale,
        width: bounds.width * pixelScale,
        height: bounds.height * pixelScale,
      });
      const crop = document.createElement("canvas");
      crop.width = Math.max(1, Math.round(area.width * pixelScale));
      crop.height = Math.max(1, Math.round(area.height * pixelScale));
      crop
        .getContext("2d")
        ?.drawImage(target, Math.round(left * pixelScale), Math.round(top * pixelScale), crop.width, crop.height, 0, 0, crop.width, crop.height);
      return { lift: area, paper, lifted: crop.toDataURL() };
    },
    [page],
  );

  /** Where the paragraph under the pointer has got to, and draw it there. */
  const advance = useCallback(
    (clientX: number, clientY: number) => {
      const held = carry.current;
      const element = sheet.current;
      if (!held || !element || !page || cssScale <= 0) return;
      held.clientX = clientX;
      held.clientY = clientY;
      // Measured against the page itself, so the view scrolling under the
      // pointer moves the paragraph rather than confusing it.
      const rect = element.getBoundingClientRect();
      const dx = (clientX - rect.left) / cssScale - held.grabX;
      const dy = (clientY - rect.top) / cssScale - held.grabY;
      if (!held.moved && Math.hypot(dx * cssScale, dy * cssScale) < DRAG_SLOP) return;
      held.moved = true;
      const others = blocks.filter((other) => other.id !== held.block.id).map((other) => other.bounds);
      const tolerance = SNAP_REACH / cssScale;
      const place: Reached =
        held.grip === "move"
          ? dropPlace({
              frame: held.block.bounds,
              dx,
              dy,
              others,
              pageWidth: page.width,
              pageHeight: page.height,
              tolerance,
            })
          : (() => {
              const edge = dragEdge({
                frame: held.block.bounds,
                edge: held.grip,
                dx,
                others,
                pageWidth: page.width,
                tolerance,
              });
              // A side handle lengthens the box; the box does not travel.
              return { bounds: edge.bounds, dx: 0, dy: 0, verticalGuide: edge.verticalGuide, horizontalGuide: null };
            })();
      held.place = place;
      setCarried({
        blockId: held.block.id,
        grip: held.grip,
        lift: held.lift,
        paper: held.paper,
        lifted: held.lifted,
        place,
      });
    },
    [blocks, cssScale, page],
  );

  const letGo = useCallback(async () => {
    const held = carry.current;
    carry.current = null;
    if (press.current !== null) {
      window.clearTimeout(press.current);
      press.current = null;
    }
    setCarrying(null);
    setCarried(null);
    if (!held?.moved || !held.place) return;
    // The click that follows a press is about where the paragraph came from,
    // not where it went; it must not open the editor.
    swallowClick.current = true;
    const was = held.block.bounds;
    const now = held.place.bounds;
    if (now.left === was.left && now.top === was.top && now.width === was.width) return;
    // Text set at an angle is placed by its frame, which travels as its box
    // on the page did.
    const target = turned(held.block)
      ? {
          ...held.block.frame,
          left: held.block.frame.left + now.left - was.left,
          top: held.block.frame.top + now.top - was.top,
        }
      : now;
    try {
      await engine.movePdfCanvasTextBlock(documentId, held.block.elementIds, target);
      onEdited();
    } catch (error) {
      onError(error instanceof EngineError ? error.message : String(error instanceof Error ? error.message : error));
    }
  }, [documentId, engine, onEdited, onError]);

  // ------------------------------------------------------------- new marks

  /**
   * The three gestures that put something new on the page.
   *
   * One set of handlers for all of them, dispatching on the armed tool's
   * `gesture` rather than on the tool itself: a tool added to `tools.ts` is
   * reachable the moment it exists, and none of the branches below knows what
   * a PDF is, each picks an engine call and hands it the geometry.
   */
  const draw = useRef<{ from: Point; to: Point } | null>(null);
  const [drawn, setDrawn] = useState<{ from: Point; to: Point } | null>(null);
  const stroke = useRef<Point[]>([]);
  const [strokePath, setStrokePath] = useState<Point[]>([]);

  /**
   * What the last finished drag drew, kept on screen until the page has been
   * drawn again with it on.
   *
   * The page is re-rendered by the engine, which takes a moment. Without this
   * the mark under the pointer vanishes the instant the button is released and
   * reappears when the redraw lands: the blink that made every shape look
   * like it had failed.
   */
  const [afterglow, setAfterglow] = useState<Afterglow | null>(null);

  /**
   * Draw it, and go on drawing it until the engine's own drawing of it
   * arrives.
   *
   * `act` reports whether anything actually landed: a refusal, or a dialog
   * someone cancelled, leaves the document where it was and there is nothing
   * to wait for.
   */
  const keepDrawn = useCallback(
    async (mark: Omit<Afterglow, "version">, act: () => Promise<boolean>) => {
      setAfterglow({ ...mark, version });
      if (!(await act())) setAfterglow(null);
    },
    [version],
  );

  // The page now shows the mark itself, so the copy over the top of it can go.
  useEffect(() => {
    if (afterglow !== null && drawnVersion !== null && drawnVersion > afterglow.version) {
      setAfterglow(null);
    }
  }, [afterglow, drawnVersion]);

  const pointOf = useCallback(
    (event: ReactPointerEvent<HTMLElement>): Point | null => {
      const element = sheet.current;
      if (!element || cssScale <= 0) return null;
      const rect = element.getBoundingClientRect();
      return { x: (event.clientX - rect.left) / cssScale, y: (event.clientY - rect.top) / cssScale };
    },
    [cssScale],
  );

  /**
   * The style every new mark is drawn in: the colour and width the controls
   * are set to, not a constant written into the tool.
   */
  const styleOf = useCallback(
    (spec: ToolSpec) => ({
      color: colorOf(markColor),
      fill: null,
      opacity: markOpacity(spec),
      borderWidth: strokeWidth,
      fontSize: 12,
    }),
    [markColor, strokeWidth],
  );

  /**
   * The words the side panel holds for a tool, or null when a tool that needs
   * words has none yet. Tools that need none get an empty string.
   */
  const wordsFor = useCallback((tool: Tool): string | null => {
    if (!isWorded(tool)) return "";
    const words = contentNow.current[tool].trim();
    return words === "" ? null : words;
  }, []);

  const placeRectangle = useCallback(
    async (spec: ToolSpec, from: Point, to: Point): Promise<boolean> => {
      const box: DragBox = { from, to };
      if (!worthDrawing(spec, box)) return false;
      const bounds: TitanPdfCanvasBounds = boxRect(box);
      const style = styleOf(spec);
      const words = wordsFor(spec.tool);
      if (words === null) {
        // Nothing typed yet: the box stays where it was drawn and the panel
        // asks for the words, rather than a prompt over the page.
        setWaiting({ spec, box, at: null });
        return false;
      }
      try {
        switch (spec.tool) {
          case "text": {
            // A null font name lets the engine choose one that can draw the
            // text: the document's own where it has it, the device's
            // otherwise, rather than this side guessing at a face.
            // In the colour under the page, the way every other tool takes
            // it. New text used to be written black whatever the row said,
            // because the engine had nowhere to put a colour.
            await engine.addPdfCanvasText(documentId, pageIndex, bounds, words, null, newTextSize(bounds.height), 0, colorOf(markColor));
            break;
          }
          case "textBox": {
            await engine.addPdfCanvasTextBox(documentId, pageIndex, bounds, words, [], style, AUTHOR);
            break;
          }
          // The engine takes `from` and `to` as the two ends of a line or an
          // arrow and draws the head at `to`, so the drag's own ends go
          // straight through. They used to be rebuilt from the sorted box,
          // which runs top-left to bottom-right whichever way the pointer
          // went, so every arrow this app drew pointed south-east.
          case "rectangle":
          case "ellipse":
          case "line":
          case "arrow": {
            if (spec.shape === null) return false;
            await engine.addPdfCanvasShape(documentId, pageIndex, spec.shape, from, to, style, "", AUTHOR);
            break;
          }
          case "stamp": {
            await engine.addPdfCanvasStamp(documentId, pageIndex, bounds, words, style, AUTHOR);
            break;
          }
          case "image": {
            // The picture chosen in the panel, or, with none chosen, the
            // browser's file picker, straight after the drag.
            const picture = contentNow.current.image ?? (await pickImage());
            if (!picture) return false;
            // The engine puts a picture in exactly the box it is given, so a
            // box dragged by hand squashed every photograph that went into
            // it. The picture's own proportions decide the box; the drag
            // decides how big and where.
            await engine.addPdfCanvasImage(documentId, pageIndex, fitWithin(bounds, picture.aspect), picture.bytes, 0);
            break;
          }
          case "link": {
            const page = Number.parseInt(words, 10);
            if (!Number.isNaN(page) && String(page) === words) {
              await engine.addPdfCanvasPageLink(documentId, pageIndex, bounds, page - 1);
            } else {
              await engine.addPdfCanvasUrlLink(documentId, pageIndex, bounds, words);
            }
            break;
          }
          case "redact": {
            // Nothing is put in the document, so the page is not redrawn and
            // there is no afterglow to keep: the marked region is drawn from
            // the list the app holds, for as long as it holds it.
            onRedact({ pageIndex, ...bounds });
            return false;
          }
          default:
            return false;
        }
        onPlaced(spec.tool);
        onEdited();
        return true;
      } catch (error) {
        onError(error instanceof EngineError ? error.message : String(error instanceof Error ? error.message : error));
        return false;
      }
    },
    [documentId, engine, markColor, onEdited, onError, onPlaced, onRedact, pageIndex, styleOf, wordsFor],
  );

  const placeTap = useCallback(
    async (spec: ToolSpec, at: Point) => {
      if (spec.tool !== "note") return;
      const words = wordsFor(spec.tool);
      if (words === null) {
        setWaiting({ spec, box: null, at });
        return;
      }
      try {
        await engine.addPdfCanvasNote(documentId, pageIndex, at, styleOf(spec), words, AUTHOR);
        onPlaced(spec.tool);
        onEdited();
      } catch (error) {
        onError(error instanceof EngineError ? error.message : String(error instanceof Error ? error.message : error));
      }
    },
    [documentId, engine, onEdited, onError, onPlaced, pageIndex, styleOf, wordsFor],
  );

  const placeStroke = useCallback(
    async (points: Point[]): Promise<boolean> => {
      if (points.length < 2) return false;
      try {
        if (spec.tool === "ink") {
          await engine.addPdfCanvasInk(documentId, pageIndex, [points], strokeWidth, colorOf(markColor));
        } else if (spec.tool === "polygon") {
          await engine.addPdfCanvasPolygon(documentId, pageIndex, true, points, styleOf(spec), "", AUTHOR);
        } else {
          return false;
        }
        onEdited();
        return true;
      } catch (error) {
        onError(error instanceof EngineError ? error.message : String(error instanceof Error ? error.message : error));
        return false;
      }
    },
    [documentId, engine, markColor, onEdited, onError, pageIndex, spec, strokeWidth, styleOf],
  );

  const placingDown = useCallback(
    (event: ReactPointerEvent<HTMLElement>) => {
      const element = sheet.current;
      if (event.button !== 0 || !element) return;
      const at = pointOf(event);
      if (!at) return;
      element.setPointerCapture?.(event.pointerId);
      if (isDragged(spec)) {
        draw.current = { from: at, to: at };
        setDrawn({ from: at, to: at });
      } else if (spec.gesture === "freehand") {
        stroke.current = [at];
        setStrokePath([at]);
      }
    },
    [pointOf, spec],
  );

  const placingMove = useCallback(
    (event: ReactPointerEvent<HTMLElement>) => {
      const at = pointOf(event);
      if (!at) return;
      if (draw.current) {
        draw.current = { from: draw.current.from, to: at };
        setDrawn({ from: draw.current.from, to: at });
      } else if (stroke.current.length > 0) {
        const last = stroke.current[stroke.current.length - 1]!;
        // Points closer together than a third of a point say nothing about
        // the shape and cost an entry in the saved path apiece.
        if ((at.x - last.x) ** 2 + (at.y - last.y) ** 2 < 0.1) return;
        stroke.current = [...stroke.current, at];
        setStrokePath(stroke.current);
      }
    },
    [pointOf],
  );

  const placingUp = useCallback(
    (event: ReactPointerEvent<HTMLElement>) => {
      const box = draw.current;
      const path = stroke.current;
      draw.current = null;
      stroke.current = [];
      setDrawn(null);
      setStrokePath([]);
      if (box) {
        if (worthDrawing(spec, box)) {
          void keepDrawn(
            { spec, box, stroke: [], marking: [], color: markColor, width: strokeWidth },
            () => placeRectangle(spec, box.from, box.to),
          );
        }
        return;
      }
      if (path.length > 1) {
        void keepDrawn(
          { spec, box: null, stroke: path, marking: [], color: markColor, width: strokeWidth },
          () => placeStroke(path),
        );
        return;
      }
      if (spec.gesture === "tap") {
        const at = pointOf(event);
        if (at) void placeTap(spec, at);
      }
    },
    [keepDrawn, markColor, placeRectangle, placeStroke, placeTap, pointOf, spec, strokeWidth],
  );

  // The panel's Place and Cancel, for a box that is waiting for its words.
  useImperativeHandle(
    placer,
    () => ({
      place: async () => {
        const held = waiting;
        if (!held || wordsFor(held.spec.tool) === null) return;
        setWaiting(null);
        if (held.box) {
          const box = held.box;
          await keepDrawn(
            { spec: held.spec, box, stroke: [], marking: [], color: markColor, width: strokeWidth },
            () => placeRectangle(held.spec, box.from, box.to),
          );
        } else if (held.at) {
          await placeTap(held.spec, held.at);
        }
      },
      cancel: () => setWaiting(null),
    }),
    [keepDrawn, markColor, placeRectangle, placeTap, strokeWidth, waiting, wordsFor],
  );

  /** Whether the armed tool puts something new on the page. */
  const placing = isDragged(spec) || spec.gesture === "freehand" || spec.gesture === "tap";

  /**
   * A mark is drawn by dragging across words, the way a pen goes over a line
   * of print, not by boxing a region, which would mark the paper between two
   * columns as readily as the words.
   */
  // A stroke or box under way is dropped, not kept.
  const dropGesture = useCallback(() => {
    mark.current = null;
    setMarking([]);
    draw.current = null;
    stroke.current = [];
    setDrawn(null);
    setStrokePath([]);
  }, []);

  // With a drawing tool in hand one finger draws (styles.css takes the page's
  // scrolling from the browser), so two fingers scroll it here. A stroke the
  // first finger had begun was the start of the scroll, and is dropped.
  const drawsWithFinger = spec.gesture !== "select" && spec.gesture !== "tap";
  useEffect(() => {
    const element = sheet.current;
    if (!element || !drawsWithFinger) return;
    let last: { x: number; y: number } | null = null;
    const start = (event: TouchEvent) => {
      if (event.touches.length !== 2) return;
      dropGesture();
      last = midpoint(event.touches);
    };
    const move = (event: TouchEvent) => {
      if (event.touches.length !== 2 || !last) return;
      const at = midpoint(event.touches);
      (scrollerOf(element) ?? document.scrollingElement)?.scrollBy(last.x - at.x, last.y - at.y);
      last = at;
    };
    const end = (event: TouchEvent) => {
      if (event.touches.length < 2) last = null;
    };
    element.addEventListener("touchstart", start, { passive: true });
    element.addEventListener("touchmove", move, { passive: true });
    element.addEventListener("touchend", end);
    element.addEventListener("touchcancel", end);
    return () => {
      element.removeEventListener("touchstart", start);
      element.removeEventListener("touchmove", move);
      element.removeEventListener("touchend", end);
      element.removeEventListener("touchcancel", end);
    };
  }, [drawsWithFinger, dropGesture]);

  const markFrom = useCallback(
    (event: ReactPointerEvent<HTMLElement>) => {
      const element = sheet.current;
      if (event.button !== 0 || !element || cssScale <= 0 || spec.markup === null) return;
      const rect = element.getBoundingClientRect();
      mark.current = { from: { x: (event.clientX - rect.left) / cssScale, y: (event.clientY - rect.top) / cssScale } };
      setMarking([]);
      element.setPointerCapture?.(event.pointerId);
    },
    [cssScale, spec.markup],
  );

  const markTo = useCallback(
    (event: ReactPointerEvent<HTMLElement>) => {
      const held = mark.current;
      const element = sheet.current;
      if (!held || !element || cssScale <= 0) return;
      const rect = element.getBoundingClientRect();
      const to = { x: (event.clientX - rect.left) / cssScale, y: (event.clientY - rect.top) / cssScale };
      setMarking(markupRegions(blocks, held.from, to));
    },
    [blocks, cssScale],
  );

  const markDone = useCallback(async () => {
    const held = mark.current;
    mark.current = null;
    const regions = marking;
    setMarking([]);
    if (!held || regions.length === 0 || spec.markup === null) return;
    const kind = spec.markup;
    await keepDrawn(
      { spec, box: null, stroke: [], marking: regions, color: markColor, width: strokeWidth },
      async () => {
        try {
          await engine.addPdfCanvasMarkup(
            documentId,
            pageIndex,
            kind,
            regions,
            {
              // The colour the control is set to, whatever it is. This used to
              // be the constant written into the tool, so a highlighter was
              // always the same yellow however the colour was set.
              color: colorOf(markColor),
              fill: null,
              // A highlighter lets the words through; a pen mark is solid.
              opacity: markOpacity(spec),
              borderWidth: 1,
              fontSize: 12,
            },
            "",
            "",
          );
          onEdited();
          return true;
        } catch (error) {
          onError(
            error instanceof EngineError ? error.message : String(error instanceof Error ? error.message : error),
          );
          return false;
        }
      },
    );
  }, [documentId, engine, keepDrawn, markColor, marking, onEdited, onError, pageIndex, spec, strokeWidth]);

  const takeHold = useCallback(
    (event: ReactPointerEvent<HTMLElement>, block: TitanPdfTextBlock, grip: Grip = "move") => {
      const element = sheet.current;
      if (!reachesText || event.button !== 0 || block.refusal !== null || editing) return;
      if (!element || cssScale <= 0) return;
      swallowClick.current = false;
      setShowing(block.id);
      const rect = element.getBoundingClientRect();
      // Only a move carries the paragraph's pixels; a side handle redraws its
      // frame and leaves the text where the page has it until the engine
      // re-wraps it.
      const taken = grip === "move" ? lift(block) : { lift: block.bounds, paper: null, lifted: null };
      carry.current = {
        block,
        grip,
        grabX: (event.clientX - rect.left) / cssScale,
        grabY: (event.clientY - rect.top) / cssScale,
        lift: taken.lift,
        paper: taken.paper,
        lifted: taken.lifted,
        moved: false,
        place: null,
        clientX: event.clientX,
        clientY: event.clientY,
      };
      setCarrying(block.id);
      // A mouse means to move the moment it drags. A finger has to say so:
      // until it has rested, the window is still free to scroll under it,
      // unless it came down on a handle, which is already a statement.
      if (event.pointerType === "touch" && grip === "move") {
        press.current = window.setTimeout(() => {
          press.current = null;
          const held = carry.current;
          if (!held) return;
          held.moved = true;
          advance(held.clientX, held.clientY);
        }, PRESS_DELAY);
      }
    },
    [advance, cssScale, editing, lift, reachesText],
  );

  // While a paragraph is being carried the whole window is the drag: it can be
  // taken past the edge of the page, and let go anywhere.
  useEffect(() => {
    if (carrying === null) return;
    const move = (event: PointerEvent) => {
      const held = carry.current;
      if (!held) return;
      if (!held.moved && press.current !== null) {
        // A finger that moves before it has rested was scrolling, not moving.
        const travelled = Math.hypot(event.clientX - held.clientX, event.clientY - held.clientY);
        if (travelled >= DRAG_SLOP) {
          void letGo();
          return;
        }
      }
      advance(event.clientX, event.clientY);
    };
    const up = () => void letGo();
    const cancel = () => {
      carry.current = null;
      if (press.current !== null) window.clearTimeout(press.current);
      press.current = null;
      setCarrying(null);
      setCarried(null);
    };
    // Scrolling would otherwise take the gesture away from a finger that has
    // already picked a paragraph up.
    const hold = (event: TouchEvent) => {
      if (carry.current?.moved) event.preventDefault();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("touchmove", hold, { passive: false });
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("touchmove", hold);
      if (press.current !== null) window.clearTimeout(press.current);
      press.current = null;
    };
  }, [advance, carrying, letGo]);

  // A paragraph carried to the edge of the window takes the view with it, so
  // where it is going does not have to be on screen when it sets off.
  useEffect(() => {
    if (carrying === null) return;
    const timer = window.setInterval(() => {
      const held = carry.current;
      if (!held?.moved) return;
      // The edges of whatever the page scrolls in: the canvas, in the
      // workspace, whose edges are not the window's.
      const area = scrollerOf(frame.current);
      const view = area?.getBoundingClientRect() ?? { left: 0, top: 0, width: window.innerWidth, height: window.innerHeight };
      const dx = edgePush(held.clientX - view.left, view.width, EDGE_BAND, EDGE_SPEED);
      const dy = edgePush(held.clientY - view.top, view.height, EDGE_BAND, EDGE_SPEED);
      if (dx === 0 && dy === 0) return;
      (area ?? window).scrollBy(dx, dy);
      // The page has moved under a pointer that may not have: the paragraph is
      // somewhere new on it either way.
      advance(held.clientX, held.clientY);
    }, 16);
    return () => window.clearInterval(timer);
  }, [advance, carrying]);

  const box = (bounds: TitanPdfCanvasBounds): CSSProperties => ({
    left: bounds.left * cssScale,
    top: bounds.top * cssScale,
    width: bounds.width * cssScale,
    height: bounds.height * cssScale,
  });

  /**
   * Where a paragraph is drawn: a level box, or, for text set at an angle,
   * the box of its own frame turned about its centre.
   */
  const placed = useCallback(
    (block: TitanPdfTextBlock): CSSProperties =>
      turned(block)
        ? {
            left: block.frame.left * cssScale,
            top: block.frame.top * cssScale,
            width: block.frame.width * cssScale,
            height: block.frame.height * cssScale,
            transform: `rotate(${block.rotationDegrees}deg)`,
          }
        : {
            left: block.bounds.left * cssScale,
            top: block.bounds.top * cssScale,
            width: block.bounds.width * cssScale,
            height: block.bounds.height * cssScale,
          },
    [cssScale],
  );

  // A drag redraws on every pointer move; the paragraphs under it do not change
  // while it lasts, so they are not laid out again with each frame.
  const carriedId = carried?.grip === "move" ? carried.blockId : null;
  const editingId = editing?.block.id ?? null;
  const overlay = useMemo(
    () =>
      cssScale <= 0 || !reachesText
        ? null
        : blocks.map((block) =>
            editingId === block.id ? null : (
              <button
                key={block.id}
                type="button"
                className={block.refusal ? "block block-locked" : "block"}
                style={{
                  ...placed(block),
                  visibility: carriedId === block.id ? "hidden" : undefined,
                }}
                title={block.refusal ?? t("Click to edit, drag to move")}
                aria-label={block.refusal ? t("Locked: {text}", { text: summarise(block.text) }) : t("Edit: {text}", { text: summarise(block.text) })}
                data-text={block.text}
                disabled={block.refusal !== null}
                onPointerEnter={() => setShowing(block.id)}
                onPointerDown={(event) => takeHold(event, block)}
                onClick={(event) => {
                  if (swallowClick.current) {
                    swallowClick.current = false;
                    return;
                  }
                  // A click from the keyboard has no point; the caret then
                  // goes where the editor puts it.
                  open(block, event.detail > 0 ? { x: event.clientX, y: event.clientY } : null);
                }}
              />
            ),
          ),
    [blocks, carriedId, cssScale, editingId, open, placed, reachesText, takeHold],
  );

  // The box that is showing, and, while a side handle is being dragged,
  // where it now reaches. Handles are hidden while the whole paragraph is in
  // the air, because the box they belong to is no longer where they are.
  const framedId = carried?.blockId ?? showing;
  const framed = blocks.find((block) => block.id === framedId) ?? null;
  // Text set at an angle is moved by dragging it; its box is not lengthened.
  const handled =
    reachesText &&
    framed !== null &&
    framed.refusal === null &&
    !turned(framed) &&
    !editing &&
    carried?.grip !== "move";
  const frameBounds = carried && carried.grip !== "move" ? carried.place.bounds : (framed?.bounds ?? null);

  return (
    <div className="page-frame" ref={frame}>
      <div
        className={carried ? "page page-carrying" : "page"}
        ref={sheet}
        onPointerLeave={() => {
          if (!carry.current) setShowing(null);
        }}
        // The cursor says what the armed tool will do. Without this the page
        // still offered Select's grab hand while a pen was in hand.
        data-gesture={reading ? "read" : spec.gesture}
        onPointerDown={primaryOnly(spec.markup !== null ? markFrom : placing ? placingDown : undefined)}
        onPointerMove={primaryOnly(spec.markup !== null ? markTo : placing ? placingMove : undefined)}
        onPointerUp={primaryOnly(spec.markup !== null ? () => void markDone() : placing ? placingUp : undefined)}
        onPointerCancel={dropGesture}
        onClick={(event) => {
          // A press that began on a paragraph and ended on a handle that
          // appeared over it belongs to neither, so the browser delivers the
          // click here, to their common ancestor. It still means the
          // paragraph, and on a box a few pixels tall it is every click.
          if (swallowClick.current) {
            swallowClick.current = false;
            return;
          }
          if (!reachesText) return;
          const target = event.target as HTMLElement;
          if (target.closest("button.block") || target.closest(".grip")) return;
          const rect = sheet.current?.getBoundingClientRect();
          if (!framed || framed.refusal !== null || !rect || cssScale <= 0) return;
          const at = { x: (event.clientX - rect.left) / cssScale, y: (event.clientY - rect.top) / cssScale };
          const box = framed.bounds;
          const inside =
            at.x >= box.left && at.x <= box.left + box.width && at.y >= box.top && at.y <= box.top + box.height;
          if (inside) open(framed, { x: event.clientX, y: event.clientY });
        }}
        style={page ? { aspectRatio: `${page.width} / ${page.height}` } : undefined}
        aria-busy={drawnVersion !== version}
      >
        <canvas ref={canvas} className="page-canvas" aria-label={t("Page {n}", { n: pageIndex + 1 })} />
        {overlay}
        {/* What has been marked for redaction, drawn as what applying it will
            leave. These are held outside the document until they are applied,
            so nothing but this draws them. A marked region used to be
            invisible the moment the pointer lifted. */}
        {redactions.length > 0 && cssScale > 0 && (
          <div className="marking" aria-hidden="true">
            {redactions.map((region, index) => (
              <span
                key={index}
                className="redaction"
                style={{
                  left: `${region.left * cssScale}px`,
                  top: `${region.top * cssScale}px`,
                  width: `${region.width * cssScale}px`,
                  height: `${region.height * cssScale}px`,
                }}
              />
            ))}
          </div>
        )}
        {marking.length > 0 && cssScale > 0 && (
          <div className="marking" aria-hidden="true">
            {marking.map((region, index) => (
              <span key={index} className="mark" style={markStyle(region, cssScale, spec, markColor)} />
            ))}
          </div>
        )}
        {/* The drag under the pointer, drawn as the thing it is about to
            become, and then what it became, until the page itself shows it. */}
        <Drafting
          spec={spec}
          box={drawn}
          stroke={strokePath}
          color={markColor}
          width={strokeWidth}
          cssScale={cssScale}
        />
        {/* A box drawn for words not yet typed stays up, labelled, while the
            panel asks for them. */}
        {waiting?.box && (
          <Drafting spec={waiting.spec} box={waiting.box} stroke={[]} color={markColor} width={strokeWidth} cssScale={cssScale} />
        )}
        {waiting?.at && cssScale > 0 && (
          <span
            className="waiting-pin"
            aria-hidden="true"
            style={{ left: waiting.at.x * cssScale, top: waiting.at.y * cssScale }}
          />
        )}
        {found && cssScale > 0 && <FoundMark bounds={found} cssScale={cssScale} />}
        {afterglow && (
          <>
            <Drafting
              spec={afterglow.spec}
              box={afterglow.box}
              stroke={afterglow.stroke}
              color={afterglow.color}
              width={afterglow.width}
              cssScale={cssScale}
            />
            {afterglow.marking.length > 0 && cssScale > 0 && (
              <div className="marking" aria-hidden="true">
                {afterglow.marking.map((region, index) => (
                  <span
                    key={index}
                    className="mark"
                    style={markStyle(region, cssScale, afterglow.spec, afterglow.color)}
                  />
                ))}
              </div>
            )}
          </>
        )}
        {handled && framed && frameBounds && cssScale > 0 && (
          <div
            className="frame"
            style={{ ...box(frameBounds), ["--grip" as string]: `${gripSize(frameBounds, cssScale)}px` }}
          >
            {/* On the line, not inside it: the box is what they act on. A grip
                pressed and released without travelling is a click on the
                paragraph under it, so a small box stays editable. */}
            {(
              [
                ["move", "grip grip-move", msg("Drag to move this paragraph")],
                ["left", "grip grip-side grip-left", msg("Drag to lengthen the box to the left")],
                ["right", "grip grip-side grip-right", msg("Drag to lengthen the box to the right")],
              ] as const
            ).map(([grip, className, title]) => (
              <span
                key={grip}
                className={className}
                title={t(title)}
                onPointerDown={(event) => takeHold(event, framed, grip)}
                onClick={() => {
                  if (swallowClick.current) {
                    swallowClick.current = false;
                    return;
                  }
                  open(framed);
                }}
              />
            ))}
          </div>
        )}
        {carried && carried.grip === "move" && cssScale > 0 && (
          <div className="carry" aria-hidden="true">
            <div className="carry-paper" style={{ ...box(carried.lift), background: carried.paper ?? "white" }} />
            {carried.lifted && (
              <img
                className="carry-lift"
                src={carried.lifted}
                alt=""
                style={box({
                  ...carried.lift,
                  left: carried.lift.left + carried.place.dx,
                  top: carried.lift.top + carried.place.dy,
                })}
              />
            )}
            <div className="carry-frame" style={box(carried.place.bounds)} />
            {carried.place.verticalGuide !== null && (
              <div className="carry-guide carry-guide-down" style={{ left: carried.place.verticalGuide * cssScale }} />
            )}
            {carried.place.horizontalGuide !== null && (
              <div className="carry-guide carry-guide-across" style={{ top: carried.place.horizontalGuide * cssScale }} />
            )}
          </div>
        )}
        {carried && carried.grip !== "move" && carried.place.verticalGuide !== null && cssScale > 0 && (
          <div className="carry-guide carry-guide-down" style={{ left: carried.place.verticalGuide * cssScale }} aria-hidden="true" />
        )}
        {editing && cssScale > 0 && (
          <div
            className="editor"
            style={
              turned(editing.block)
                ? {
                    left: 0,
                    top: 0,
                    // Typed into level in the paragraph's own frame, and
                    // turned with it about the frame's centre.
                    transform: `rotate(${editing.block.rotationDegrees}deg)`,
                    transformOrigin: `${(editing.block.frame.left + editing.block.frame.width / 2) * cssScale}px ${
                      (editing.block.frame.top + editing.block.frame.height / 2) * cssScale
                    }px`,
                  }
                : { left: 0, top: 0 }
            }
          >
            <RichEditor
              block={turned(editing.block) ? { ...editing.block, bounds: editing.block.frame } : editing.block}
              scale={cssScale}
              paper={editing.paper}
              caret={editing.caret}
              fonts={fonts}
              faces={faces}
              disabled={editing.saving}
              refusal={editing.refusal}
              controlsIn={textControls}
              onCommit={(text, formats, layout) => void commit(text, formats, layout)}
              onAddFont={() => void addFont()}
              onShowFamily={(family) => void showLibraryFamily(engine, family)}
              onCancel={() => setEditing(null)}
              onChange={() => editing.refusal && setEditing({ ...editing, refusal: null })}
            />
            {editing.refusal && (
              <p
                className="editor-refusal"
                role="alert"
                style={((drawn) => ({
                  left: drawn.left * cssScale,
                  top: (drawn.top + drawn.height) * cssScale + 4,
                }))(turned(editing.block) ? editing.block.frame : editing.block.bounds)}
              >
                {editing.refusal}
              </p>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

/**
 * Whether a paragraph is set at an angle and drawn from its own frame: its
 * frame turned about its centre covers exactly its box on the page. A single
 * word recognition read at a slant is refused and boxed as it lies.
 */
function turned(block: TitanPdfTextBlock): boolean {
  const degrees = ((block.rotationDegrees % 360) + 360) % 360;
  if (degrees < 0.01 || degrees > 359.99) return false;
  const radians = (degrees * Math.PI) / 180;
  const [cos, sin] = [Math.abs(Math.cos(radians)), Math.abs(Math.sin(radians))];
  const { frame, bounds } = block;
  const width = frame.width * cos + frame.height * sin;
  const height = frame.width * sin + frame.height * cos;
  const [cx, cy] = [frame.left + frame.width / 2, frame.top + frame.height / 2];
  const close = (a: number, b: number) => Math.abs(a - b) < 0.5;
  return (
    close(cx - width / 2, bounds.left) &&
    close(cy - height / 2, bounds.top) &&
    close(width, bounds.width) &&
    close(height, bounds.height)
  );
}
