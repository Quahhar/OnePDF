/**
 * What the writer's editor holds, as a `WriterDocument` the Word file is
 * made from (docx.ts).
 *
 * The editor is a `contenteditable` page, so its content is whatever the
 * browser's editing commands and a paste leave there: paragraphs and
 * headings, lists inside lists, tables, spans carrying colours and sizes in
 * their `style`, links, pictures as `data:` addresses. Only what was asked for
 * is read: formatting set inline, never what a stylesheet happens to give an
 * element, so the app's theme does not leak into the document. Anything the
 * Word file cannot carry is read as plain text rather than dropped.
 */

import { pageTwips, type Block, type Inline, type PageSetup, type Paragraph, type ParagraphStyle, type Run, type TableCell, type WriterDocument, type WriterImage } from "./docx";

export interface WriterSettings {
  title: string;
  font: string;
  sizePt: number;
  page: PageSetup;
}

/** The element that marks a page break in the editor. */
export const PAGE_BREAK_ATTRIBUTE = "data-page-break";

type Format = Omit<Run, "text">;

const BLOCKS = new Set([
  "P", "DIV", "H1", "H2", "H3", "H4", "H5", "H6", "BLOCKQUOTE", "UL", "OL", "LI", "TABLE", "PRE", "SECTION",
  "ARTICLE", "HEADER", "FOOTER", "FIGURE", "FIGCAPTION", "HR", "ADDRESS", "ASIDE", "NAV", "MAIN", "DL", "DT", "DD",
]);

const isBlock = (node: Node): node is HTMLElement => node.nodeType === Node.ELEMENT_NODE && BLOCKS.has((node as HTMLElement).tagName);

/** `RRGGBB` from what an editing command or a paste writes: `rgb(…)`, `#rgb`, `#rrggbb`. */
export function cssColor(value: string | null | undefined): string | undefined {
  const text = value?.trim().toLowerCase();
  if (!text || text === "transparent" || text === "inherit" || text === "initial") return undefined;
  const rgb = /^rgba?\(\s*(\d+)[\s,]+(\d+)[\s,]+(\d+)(?:[\s,/]+([\d.]+%?))?\s*\)$/.exec(text);
  if (rgb) {
    const alpha = rgb[4] === undefined ? 1 : rgb[4].endsWith("%") ? Number(rgb[4].slice(0, -1)) / 100 : Number(rgb[4]);
    if (alpha === 0) return undefined;
    return [rgb[1], rgb[2], rgb[3]].map((part) => Math.max(0, Math.min(255, Number(part))).toString(16).padStart(2, "0")).join("").toUpperCase();
  }
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6})$/.exec(text);
  if (hex) {
    const digits = hex[1]!;
    return (digits.length === 3 ? [...digits].map((d) => d + d).join("") : digits).toUpperCase();
  }
  return undefined;
}

/** Points from a CSS font size the editor writes: `px`, `pt`, or `font size="1…7"`. */
export function cssSizePt(value: string | null | undefined): number | undefined {
  const text = value?.trim().toLowerCase();
  if (!text) return undefined;
  const match = /^([\d.]+)(px|pt)$/.exec(text);
  if (!match) return undefined;
  const size = Number(match[1]);
  if (!Number.isFinite(size) || size <= 0) return undefined;
  return Math.round((match[2] === "px" ? size * 0.75 : size) * 2) / 2;
}

const FONT_SIZES: Record<string, number> = { "1": 8, "2": 10, "3": 12, "4": 14, "5": 18, "6": 24, "7": 36 };

/** The first family a `font-family` names, without quotes. */
function firstFamily(value: string | null | undefined): string | undefined {
  const first = value?.split(",")[0]?.trim().replace(/^["']|["']$/g, "");
  if (!first) return undefined;
  const generic: Record<string, string> = { serif: "Times New Roman", "sans-serif": "Arial", monospace: "Courier New", "system-ui": "Arial" };
  return generic[first.toLowerCase()] ?? first;
}

function formatOf(element: HTMLElement, inherited: Format): Format {
  const format: Format = { ...inherited };
  switch (element.tagName) {
    case "B":
    case "STRONG":
      format.bold = true;
      break;
    case "I":
    case "EM":
    case "CITE":
      format.italic = true;
      break;
    case "U":
    case "INS":
      format.underline = true;
      break;
    case "S":
    case "STRIKE":
    case "DEL":
      format.strike = true;
      break;
    case "SUP":
      format.superscript = true;
      delete format.subscript;
      break;
    case "SUB":
      format.subscript = true;
      delete format.superscript;
      break;
    case "CODE":
    case "KBD":
    case "SAMP":
    case "TT":
      format.font = "Courier New";
      break;
    case "A": {
      const href = element.getAttribute("href");
      if (href) format.link = href;
      break;
    }
    case "FONT": {
      const color = cssColor(element.getAttribute("color"));
      if (color) format.color = color;
      const face = firstFamily(element.getAttribute("face"));
      if (face) format.font = face;
      const size = FONT_SIZES[element.getAttribute("size") ?? ""];
      if (size) format.sizePt = size;
      break;
    }
  }
  const style = element.style;
  const weight = style.fontWeight;
  if (weight === "bold" || weight === "bolder" || Number(weight) >= 600) format.bold = true;
  else if (weight === "normal" || (weight !== "" && Number(weight) > 0 && Number(weight) < 600)) delete format.bold;
  if (style.fontStyle === "italic" || style.fontStyle === "oblique") format.italic = true;
  else if (style.fontStyle === "normal") delete format.italic;
  const decoration = `${style.textDecorationLine || ""} ${style.textDecoration || ""}`;
  if (decoration.includes("underline")) format.underline = true;
  if (decoration.includes("line-through")) format.strike = true;
  const color = cssColor(style.color);
  if (color) format.color = color;
  const highlight = cssColor(style.backgroundColor);
  if (highlight) format.highlight = highlight;
  const size = cssSizePt(style.fontSize);
  if (size) format.sizePt = size;
  const family = firstFamily(style.fontFamily);
  if (family) format.font = family;
  if (style.verticalAlign === "super") format.superscript = true;
  if (style.verticalAlign === "sub") format.subscript = true;
  return format;
}

function alignOf(element: HTMLElement): Paragraph["align"] {
  const value = (element.style.textAlign || element.getAttribute("align") || "").toLowerCase();
  if (value === "center" || value === "right" || value === "justify") return value;
  if (value === "end") return "right";
  return undefined;
}

function styleOf(element: HTMLElement): ParagraphStyle {
  switch (element.tagName) {
    case "H1":
      return "h1";
    case "H2":
      return "h2";
    case "H3":
    case "H4":
    case "H5":
    case "H6":
      return "h3";
    case "BLOCKQUOTE":
      return "quote";
    default:
      return "normal";
  }
}

/** Bytes, type and size of a picture in the editor, made ready for the Word file. */
async function pictureOf(image: HTMLImageElement): Promise<WriterImage | null> {
  const source = image.getAttribute("src") ?? "";
  const match = /^data:image\/(png|jpe?g);base64,(.+)$/i.exec(source);
  let bytes: Uint8Array;
  let type: WriterImage["type"];
  if (match) {
    type = match[1]!.toLowerCase() === "png" ? "png" : "jpeg";
    const binary = atob(match[2]!);
    bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  } else if (/^data:image\//i.test(source)) {
    // Another kind (GIF, WebP, SVG) pasted in: drawn once, kept as a PNG.
    const drawn = await redraw(image);
    if (!drawn) return null;
    ({ bytes, type } = drawn);
  } else {
    // A picture from another site, pasted in: not fetched, which would tell
    // that site what is being written.
    return null;
  }
  const width = image.naturalWidth || image.width;
  const height = image.naturalHeight || image.height;
  if (!width || !height) return null;
  return { bytes, type, width, height };
}

async function redraw(image: HTMLImageElement): Promise<{ bytes: Uint8Array; type: "png" } | null> {
  try {
    await image.decode?.();
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    canvas.getContext("2d")?.drawImage(image, 0, 0);
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
    return blob ? { bytes: new Uint8Array(await blob.arrayBuffer()), type: "png" } : null;
  } catch {
    return null;
  }
}

/** The editor's content as a document, for `buildDocx`. */
export async function documentFromEditor(root: HTMLElement, settings: WriterSettings): Promise<WriterDocument> {
  const images = new Map<string, WriterImage>();
  const blocks: Block[] = [];
  let lists = 0;
  // How wide the text is in the editor and on the page, so a picture keeps
  // its share of the line: half the editor's width is half the page's.
  const editorWidth = Math.max(1, root.clientWidth - parseFloat(getComputedStyle(root).paddingLeft || "0") - parseFloat(getComputedStyle(root).paddingRight || "0"));
  const twips = pageTwips(settings.page);
  const pageTextPx = ((twips.width - 2 * twips.margin) / 1440) * 96;
  const pending: Promise<void>[] = [];

  const picture = (image: HTMLImageElement): Inline | null => {
    const key = `image${images.size + pending.length + 1}`;
    const shown = image.offsetWidth || image.width || image.naturalWidth;
    if (!shown) return null;
    pending.push(
      pictureOf(image).then((made) => {
        if (made) images.set(key, made);
      }),
    );
    return { image: key, widthPx: Math.min(pageTextPx, (shown / editorWidth) * pageTextPx) };
  };

  /** The inline content of `node`, in reading order. Blocks inside become line breaks. */
  const inlines = (node: Node, format: Format, out: Inline[]) => {
    for (const child of node.childNodes) {
      if (child.nodeType === Node.TEXT_NODE) {
        // Line ends inside text are a paste's wrapping, not the writer's.
        const text = (child.textContent ?? "").replace(/[\r\n]+/g, " ").replace(/ /g, " ");
        if (text) out.push({ ...format, text });
      } else if (child.nodeType === Node.ELEMENT_NODE) {
        const element = child as HTMLElement;
        if (element.tagName === "BR") {
          out.push({ lineBreak: true });
        } else if (element.tagName === "IMG") {
          const made = picture(element as HTMLImageElement);
          if (made) out.push(made);
        } else if (element.tagName === "UL" || element.tagName === "OL" || element.tagName === "TABLE") {
          // Read as blocks by the caller.
        } else if (element.hasAttribute(PAGE_BREAK_ATTRIBUTE)) {
          // Only meaningful between blocks.
        } else {
          if (isBlock(element) && out.length > 0 && !("lineBreak" in out[out.length - 1]!)) out.push({ lineBreak: true });
          inlines(element, formatOf(element, format), out);
        }
      }
    }
  };

  /** A paragraph's runs, without the trailing line break a browser leaves in an empty one. */
  const trimmed = (out: Inline[]): Inline[] => {
    while (out.length > 0 && "lineBreak" in out[out.length - 1]!) out.pop();
    return out;
  };

  const paragraph = (element: HTMLElement, style: ParagraphStyle, format: Format, extra: Partial<Paragraph> = {}): Paragraph => {
    const out: Inline[] = [];
    inlines(element, format, out);
    const align = alignOf(element) ?? extra.align;
    return { kind: "paragraph", style, ...(align ? { align } : {}), ...(extra.list ? { list: extra.list } : {}), inlines: trimmed(out) };
  };

  const list = (element: HTMLElement, level: number, id: number, format: Format) => {
    const type = element.tagName === "OL" ? "number" : "bullet";
    // A list inside a list of the same kind is its next level; of the other
    // kind, a list of its own, indented as deep.
    const nested = (inner: HTMLElement) => list(inner, level + 1, inner.tagName === element.tagName ? id : ++lists, format);
    for (const item of element.children) {
      if (item.tagName === "UL" || item.tagName === "OL") {
        // A list straight inside a list, as some editors nest them.
        nested(item as HTMLElement);
        continue;
      }
      if (item.tagName !== "LI") continue;
      const li = item as HTMLElement;
      blocks.push(paragraph(li, "normal", formatOf(li, format), { list: { type, level: Math.min(level, 8), list: id } }));
      for (const child of li.children) {
        if (child.tagName === "UL" || child.tagName === "OL") nested(child as HTMLElement);
      }
    }
  };

  const table = (element: HTMLTableElement, format: Format) => {
    const rows: TableCell[][] = [];
    for (const row of element.rows) {
      const cells: TableCell[] = [];
      for (const cell of row.cells) {
        const header = cell.tagName === "TH" || row.parentElement?.tagName === "THEAD";
        const paragraphs: Paragraph[] = [];
        let loose: Inline[] = [];
        const flush = () => {
          if (loose.length) paragraphs.push({ kind: "paragraph", style: "normal", inlines: trimmed(loose) });
          loose = [];
        };
        for (const child of cell.childNodes) {
          if (isBlock(child) && child.tagName !== "TABLE") {
            flush();
            paragraphs.push(paragraph(child, styleOf(child), formatOf(child, format)));
          } else {
            const holder = document.createElement("span");
            holder.appendChild(child.cloneNode(true));
            inlines(holder, format, loose);
          }
        }
        flush();
        cells.push({ ...(header ? { header: true } : {}), paragraphs });
      }
      if (cells.length) rows.push(cells);
    }
    if (rows.length) blocks.push({ kind: "table", rows });
  };

  const block = (element: HTMLElement, format: Format) => {
    if (element.hasAttribute(PAGE_BREAK_ATTRIBUTE)) {
      blocks.push({ kind: "pageBreak" });
      return;
    }
    switch (element.tagName) {
      case "UL":
      case "OL":
        list(element, 0, ++lists, format);
        return;
      case "TABLE":
        table(element as HTMLTableElement, format);
        return;
      case "HR":
        blocks.push({ kind: "paragraph", style: "normal", inlines: [] });
        return;
    }
    // A block holding blocks (a quote of paragraphs, a pasted div of divs)
    // gives each its own paragraph, in the outer one's style where it has none.
    const hasBlocks = [...element.childNodes].some(isBlock);
    if (hasBlocks) {
      let loose: Inline[] = [];
      const style = styleOf(element);
      const flush = () => {
        if (loose.some((inline) => !("lineBreak" in inline))) blocks.push({ kind: "paragraph", style, ...(alignOf(element) ? { align: alignOf(element)! } : {}), inlines: trimmed(loose) });
        loose = [];
      };
      for (const child of element.childNodes) {
        if (isBlock(child)) {
          flush();
          const inner = styleOf(child);
          if (inner === "normal" && style !== "normal" && !["UL", "OL", "TABLE"].includes(child.tagName) && !child.hasAttribute(PAGE_BREAK_ATTRIBUTE)) {
            const outer = alignOf(element);
            blocks.push(paragraph(child, style, formatOf(child, formatOf(element, format)), outer ? { align: outer } : {}));
          } else {
            block(child, formatOf(element, format));
          }
        } else {
          const holder = document.createElement("span");
          holder.appendChild(child.cloneNode(true));
          inlines(holder, formatOf(element, format), loose);
        }
      }
      flush();
      return;
    }
    blocks.push(paragraph(element, styleOf(element), formatOf(element, format)));
  };

  // The top level: blocks as they are, and loose text gathered into paragraphs.
  let loose: Inline[] = [];
  const flushLoose = () => {
    if (loose.some((inline) => !("lineBreak" in inline))) blocks.push({ kind: "paragraph", style: "normal", inlines: trimmed(loose) });
    loose = [];
  };
  for (const child of root.childNodes) {
    if (isBlock(child)) {
      flushLoose();
      block(child, {});
    } else {
      const holder = document.createElement("span");
      holder.appendChild(child.cloneNode(true));
      inlines(holder, {}, loose);
    }
  }
  flushLoose();

  await Promise.all(pending);
  // A picture that could not be read leaves no empty frame behind.
  const known = (inline: Inline) => !("image" in inline) || images.has(inline.image);
  for (const item of blocks) {
    if (item.kind === "paragraph") item.inlines = item.inlines.filter(known);
    if (item.kind === "table") for (const row of item.rows) for (const cell of row) for (const p of cell.paragraphs) p.inlines = p.inlines.filter(known);
  }
  return { title: settings.title, font: settings.font, sizePt: settings.sizePt, page: settings.page, blocks, images };
}
