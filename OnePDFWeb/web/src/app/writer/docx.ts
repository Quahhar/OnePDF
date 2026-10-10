/**
 * A Word file from a written document: what "Create PDF" hands the engine.
 *
 * The engine already sets Word files as PDF (`officeToPdfDocument`, the same
 * converter as Word to PDF), and reads everything a writer needs from one:
 * paragraph styles, bold and the rest, sizes, colours, faces, links, lists,
 * tables, pictures, page breaks, and the paper and margins of the page. So
 * the writer describes its document as WordprocessingML, and the engine does
 * the setting: one typesetter for both, rather than a second one that would
 * drift from the first. The same file is offered as "Download as Word".
 *
 * Nothing here touches the page: `fromHtml.ts` turns the editor's content into
 * a `WriterDocument`, and this turns that into the bytes of a .docx.
 */

import { msg } from "../../i18n";
import { zipStored } from "./zip";

export type PageSize = "a4" | "letter" | "legal" | "a5";

export interface PageSetup {
  size: PageSize;
  landscape: boolean;
  /** Every margin, in millimetres. */
  marginMm: number;
}

/** The paper sizes offered, in twentieths of a point (twips), portrait. */
export const PAPER: Record<PageSize, { label: string; width: number; height: number }> = {
  a4: { label: "A4", width: 11906, height: 16838 },
  letter: { label: msg("Letter"), width: 12240, height: 15840 },
  legal: { label: msg("Legal"), width: 12240, height: 20160 },
  a5: { label: "A5", width: 8391, height: 11906 },
};

export interface Run {
  text: string;
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  strike?: boolean;
  superscript?: boolean;
  subscript?: boolean;
  /** `RRGGBB`. */
  color?: string;
  /** `RRGGBB`, drawn behind the text. */
  highlight?: string;
  sizePt?: number;
  font?: string;
  /** An address the run links to. */
  link?: string;
}

export interface LineBreak {
  lineBreak: true;
}

export interface Picture {
  /** A key into `WriterDocument.images`. */
  image: string;
  /** How wide to draw it, in CSS pixels; the height keeps its proportions. */
  widthPx: number;
}

export type Inline = Run | LineBreak | Picture;

export type ParagraphStyle = "normal" | "title" | "h1" | "h2" | "h3" | "quote";

export interface Paragraph {
  kind: "paragraph";
  style: ParagraphStyle;
  align?: "left" | "center" | "right" | "justify";
  /** A list item: which kind, how deep (0 is the outermost), and which list it belongs to. */
  list?: { type: "bullet" | "number"; level: number; list: number };
  inlines: Inline[];
}

export interface TableCell {
  header?: boolean;
  paragraphs: Paragraph[];
}

export interface TableBlock {
  kind: "table";
  rows: TableCell[][];
}

export interface PageBreak {
  kind: "pageBreak";
}

export type Block = Paragraph | TableBlock | PageBreak;

export interface WriterImage {
  bytes: Uint8Array;
  type: "png" | "jpeg";
  /** Its own size, in pixels. */
  width: number;
  height: number;
}

export interface WriterDocument {
  title: string;
  /** The face the document is written in, by name. */
  font: string;
  sizePt: number;
  page: PageSetup;
  blocks: Block[];
  images: ReadonlyMap<string, WriterImage>;
}

/** A twentieth of a point, the unit of Word's page measures. */
const TWIPS_PER_MM = 1440 / 25.4;
/** English Metric Units per CSS pixel (96 to the inch), the unit of a picture's size. */
const EMU_PER_PX = 9525;
const EMU_PER_TWIP = 635;

const W_NS = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R_NS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/** Text as XML may hold it: escaped, and without the control characters XML 1.0 forbids. */
export function xmlText(text: string): string {
  return text
    .replace(/[\u0000-\u0008\u000B\u000C\u000E-\u001F￾￿]/g, "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

const hex = (value: string | undefined): string | null => {
  const clean = value?.replace(/^#/, "").toUpperCase();
  return clean && /^[0-9A-F]{6}$/.test(clean) ? clean : null;
};

/** The page's size and margins, in twips, after orientation. */
export function pageTwips(page: PageSetup): { width: number; height: number; margin: number } {
  const paper = PAPER[page.size];
  const [width, height] = page.landscape ? [paper.height, paper.width] : [paper.width, paper.height];
  const margin = Math.round(Math.max(0, Math.min(page.marginMm, 60)) * TWIPS_PER_MM);
  return { width, height, margin };
}

/** Everything the parts need to share while they are written. */
class Writing {
  readonly relationships: { id: string; type: string; target: string; external?: boolean }[] = [];
  readonly media: { name: string; bytes: Uint8Array }[] = [];
  private readonly imageIds = new Map<string, string>();
  private pictures = 0;
  /** The numbering instance each list uses, by the list's own number. */
  readonly lists = new Map<number, { type: "bullet" | "number"; num: number }>();

  constructor(readonly document: WriterDocument) {
    this.relationships.push(
      { id: "rIdStyles", type: `${REL}/styles`, target: "styles.xml" },
      { id: "rIdNumbering", type: `${REL}/numbering`, target: "numbering.xml" },
      { id: "rIdSettings", type: `${REL}/settings`, target: "settings.xml" },
    );
  }

  link(target: string): string {
    const id = `rIdLink${this.relationships.length + 1}`;
    this.relationships.push({ id, type: `${REL}/hyperlink`, target, external: true });
    return id;
  }

  image(key: string): { id: string; picture: number } | null {
    const image = this.document.images.get(key);
    if (!image) return null;
    let id = this.imageIds.get(key);
    if (!id) {
      const name = `image${this.media.length + 1}.${image.type === "png" ? "png" : "jpeg"}`;
      id = `rIdImage${this.media.length + 1}`;
      this.media.push({ name, bytes: image.bytes });
      this.relationships.push({ id, type: `${REL}/image`, target: `media/${name}` });
      this.imageIds.set(key, id);
    }
    this.pictures += 1;
    return { id, picture: this.pictures };
  }

  numbering(list: { type: "bullet" | "number"; list: number }): number {
    const known = this.lists.get(list.list);
    if (known) return known.num;
    // Every list of its own numbering, so each numbered list starts at 1.
    const num = this.lists.size + 1;
    this.lists.set(list.list, { type: list.type, num });
    return num;
  }
}

function runProperties(run: Run): string {
  const parts: string[] = [];
  if (run.link) parts.push('<w:rStyle w:val="Hyperlink"/>');
  if (run.font) parts.push(`<w:rFonts w:ascii="${xmlText(run.font)}" w:hAnsi="${xmlText(run.font)}" w:cs="${xmlText(run.font)}"/>`);
  if (run.bold) parts.push("<w:b/>");
  if (run.italic) parts.push("<w:i/>");
  if (run.strike) parts.push("<w:strike/>");
  const color = hex(run.color);
  if (color) parts.push(`<w:color w:val="${color}"/>`);
  if (run.sizePt && run.sizePt > 0) parts.push(`<w:sz w:val="${Math.round(Math.min(run.sizePt, 400) * 2)}"/>`);
  if (run.underline || run.link) parts.push('<w:u w:val="single"/>');
  const highlight = hex(run.highlight);
  if (highlight) parts.push(`<w:shd w:val="clear" w:color="auto" w:fill="${highlight}"/>`);
  if (run.superscript) parts.push('<w:vertAlign w:val="superscript"/>');
  else if (run.subscript) parts.push('<w:vertAlign w:val="subscript"/>');
  return parts.length ? `<w:rPr>${parts.join("")}</w:rPr>` : "";
}

function textRun(run: Run): string {
  // Tabs inside text become Word's own tab, so they keep their meaning.
  const pieces = run.text.split("\t");
  const body = pieces.map((piece, index) => `${index > 0 ? "<w:tab/>" : ""}${piece ? `<w:t xml:space="preserve">${xmlText(piece)}</w:t>` : ""}`).join("");
  return `<w:r>${runProperties(run)}${body}</w:r>`;
}

function pictureRun(writing: Writing, picture: Picture, contentWidthTwips: number): string {
  const image = writing.document.images.get(picture.image);
  const found = writing.image(picture.image);
  if (!image || !found || image.width <= 0 || image.height <= 0) return "";
  // As wide as it was shown, never wider than the space between the margins.
  const widest = contentWidthTwips * EMU_PER_TWIP;
  const cx = Math.max(1, Math.round(Math.min(picture.widthPx * EMU_PER_PX, widest)));
  const cy = Math.max(1, Math.round((cx * image.height) / image.width));
  const n = found.picture;
  return (
    `<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0">` +
    `<wp:extent cx="${cx}" cy="${cy}"/><wp:docPr id="${n}" name="Picture ${n}"/>` +
    `<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">` +
    `<a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">` +
    `<pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">` +
    `<pic:nvPicPr><pic:cNvPr id="${n}" name="Picture ${n}"/><pic:cNvPicPr/></pic:nvPicPr>` +
    `<pic:blipFill><a:blip r:embed="${found.id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>` +
    `<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="${cx}" cy="${cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>` +
    `</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>`
  );
}

const STYLE_IDS: Record<ParagraphStyle, string | null> = {
  normal: null,
  title: "Title",
  h1: "Heading1",
  h2: "Heading2",
  h3: "Heading3",
  quote: "Quote",
};

function paragraphXml(writing: Writing, paragraph: Paragraph, contentWidthTwips: number): string {
  const properties: string[] = [];
  const style = STYLE_IDS[paragraph.style];
  if (paragraph.list) properties.push('<w:pStyle w:val="ListParagraph"/>');
  else if (style) properties.push(`<w:pStyle w:val="${style}"/>`);
  if (paragraph.list) {
    const level = Math.max(0, Math.min(8, paragraph.list.level));
    properties.push(`<w:numPr><w:ilvl w:val="${level}"/><w:numId w:val="${writing.numbering(paragraph.list)}"/></w:numPr>`);
  }
  if (paragraph.align && paragraph.align !== "left") {
    properties.push(`<w:jc w:val="${paragraph.align === "justify" ? "both" : paragraph.align}"/>`);
  }

  const body: string[] = [];
  // Consecutive runs to one address share one hyperlink.
  const open: { link: { target: string; runs: string[] } | null } = { link: null };
  const closeLink = () => {
    if (!open.link) return;
    body.push(`<w:hyperlink r:id="${writing.link(open.link.target)}" w:history="1">${open.link.runs.join("")}</w:hyperlink>`);
    open.link = null;
  };
  for (const inline of paragraph.inlines) {
    if ("lineBreak" in inline) {
      closeLink();
      body.push("<w:r><w:br/></w:r>");
    } else if ("image" in inline) {
      closeLink();
      body.push(pictureRun(writing, inline, contentWidthTwips));
    } else if (inline.text) {
      // Only addresses a reader can follow safely; anything else stays words.
      const target = inline.link && /^(https?:|mailto:|tel:)/i.test(inline.link) ? inline.link : null;
      if (target) {
        if (!open.link || open.link.target !== target) {
          closeLink();
          open.link = { target, runs: [] };
        }
        open.link.runs.push(textRun(inline));
      } else {
        closeLink();
        const { link: _dropped, ...plain } = inline;
        body.push(textRun(plain));
      }
    }
  }
  closeLink();
  return `<w:p>${properties.length ? `<w:pPr>${properties.join("")}</w:pPr>` : ""}${body.join("")}</w:p>`;
}

function tableXml(writing: Writing, table: TableBlock, contentWidthTwips: number): string {
  const columns = Math.max(1, ...table.rows.map((row) => row.length));
  const width = Math.floor(contentWidthTwips / columns);
  const border = (side: string) => `<w:${side} w:val="single" w:sz="4" w:space="0" w:color="A6A6A6"/>`;
  const rows = table.rows
    .map((row) => {
      const cells = [];
      for (let column = 0; column < columns; column++) {
        const cell = row[column] ?? { paragraphs: [] };
        const paragraphs = cell.paragraphs.length ? cell.paragraphs : [{ kind: "paragraph" as const, style: "normal" as const, inlines: [] }];
        const shade = cell.header ? '<w:shd w:val="clear" w:color="auto" w:fill="F2F2F2"/>' : "";
        const content = paragraphs
          .map((paragraph) =>
            paragraphXml(
              writing,
              cell.header ? { ...paragraph, inlines: paragraph.inlines.map((inline) => ("text" in inline ? { ...inline, bold: true } : inline)) } : paragraph,
              width,
            ),
          )
          .join("");
        cells.push(`<w:tc><w:tcPr><w:tcW w:w="${width}" w:type="dxa"/>${shade}</w:tcPr>${content}</w:tc>`);
      }
      return `<w:tr>${cells.join("")}</w:tr>`;
    })
    .join("");
  return (
    `<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="${width * columns}" w:type="dxa"/>` +
    `<w:tblBorders>${["top", "left", "bottom", "right", "insideH", "insideV"].map(border).join("")}</w:tblBorders>` +
    `<w:tblLayout w:type="fixed"/></w:tblPr>` +
    `<w:tblGrid>${Array.from({ length: columns }, () => `<w:gridCol w:w="${width}"/>`).join("")}</w:tblGrid>` +
    `${rows}</w:tbl>` +
    // Word wants a paragraph after a table, and the gap reads better too.
    `<w:p/>`
  );
}

function documentXml(writing: Writing): string {
  const { page } = writing.document;
  const twips = pageTwips(page);
  const content = twips.width - 2 * twips.margin;
  const body = writing.document.blocks
    .map((block) => {
      switch (block.kind) {
        case "paragraph":
          return paragraphXml(writing, block, content);
        case "table":
          return tableXml(writing, block, content);
        case "pageBreak":
          return '<w:p><w:r><w:br w:type="page"/></w:r></w:p>';
      }
    })
    .join("");
  const section =
    `<w:sectPr><w:pgSz w:w="${twips.width}" w:h="${twips.height}"${page.landscape ? ' w:orient="landscape"' : ""}/>` +
    `<w:pgMar w:top="${twips.margin}" w:right="${twips.margin}" w:bottom="${twips.margin}" w:left="${twips.margin}" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>`;
  return (
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` +
    `<w:document xmlns:w="${W_NS}" xmlns:r="${R_NS}" ` +
    `xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" ` +
    `xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" ` +
    `xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">` +
    `<w:body>${body || "<w:p/>"}${section}</w:body></w:document>`
  );
}

function stylesXml(document: WriterDocument): string {
  const font = xmlText(document.font || "Arial");
  const size = Math.round(Math.max(6, Math.min(document.sizePt || 11, 72)) * 2);
  const heading = (id: string, name: string, sizePt: number, extra = "") =>
    `<w:style w:type="paragraph" w:styleId="${id}"><w:name w:val="${name}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>` +
    `<w:pPr><w:keepNext/><w:spacing w:before="${Math.round(sizePt * 12)}" w:after="${Math.round(sizePt * 6)}"/>${extra}</w:pPr>` +
    `<w:rPr><w:b/><w:sz w:val="${sizePt * 2}"/></w:rPr></w:style>`;
  return (
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` +
    `<w:styles xmlns:w="${W_NS}">` +
    `<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="${font}" w:hAnsi="${font}" w:cs="${font}" w:eastAsia="${font}"/>` +
    `<w:sz w:val="${size}"/><w:szCs w:val="${size}"/><w:lang w:val="en-GB"/></w:rPr></w:rPrDefault>` +
    `<w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>` +
    `<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>` +
    `<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>` +
    `<w:pPr><w:spacing w:after="240"/></w:pPr><w:rPr><w:b/><w:sz w:val="56"/></w:rPr></w:style>` +
    heading("Heading1", "heading 1", 20) +
    heading("Heading2", "heading 2", 16) +
    heading("Heading3", "heading 3", 13) +
    `<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>` +
    `<w:pPr><w:ind w:left="567" w:right="567"/></w:pPr><w:rPr><w:i/><w:color w:val="595959"/></w:rPr></w:style>` +
    `<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/>` +
    `<w:pPr><w:spacing w:after="60"/><w:contextualSpacing/></w:pPr></w:style>` +
    `<w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="1F5FBF"/><w:u w:val="single"/></w:rPr></w:style>` +
    `<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:tblPr><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>` +
    `</w:styles>`
  );
}

const BULLETS = ["•", "◦", "▪"];
const NUMBERS = ["decimal", "lowerLetter", "lowerRoman"];

function numberingXml(writing: Writing): string {
  const levels = (type: "bullet" | "number") =>
    Array.from({ length: 9 }, (_, level) => {
      const indent = 720 * (level + 1);
      const format = type === "bullet" ? "bullet" : NUMBERS[level % NUMBERS.length]!;
      const text = type === "bullet" ? BULLETS[level % BULLETS.length]! : `%${level + 1}.`;
      return (
        `<w:lvl w:ilvl="${level}"><w:start w:val="1"/><w:numFmt w:val="${format}"/><w:lvlText w:val="${text}"/><w:lvlJc w:val="left"/>` +
        `<w:pPr><w:ind w:left="${indent}" w:hanging="360"/></w:pPr></w:lvl>`
      );
    }).join("");
  const nums = [...writing.lists.values()]
    .map(({ type, num }) => `<w:num w:numId="${num}"><w:abstractNumId w:val="${type === "bullet" ? 0 : 1}"/>${type === "number" ? '<w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride>' : ""}</w:num>`)
    .join("");
  return (
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` +
    `<w:numbering xmlns:w="${W_NS}">` +
    `<w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/>${levels("bullet")}</w:abstractNum>` +
    `<w:abstractNum w:abstractNumId="1"><w:multiLevelType w:val="hybridMultilevel"/>${levels("number")}</w:abstractNum>` +
    `${nums}</w:numbering>`
  );
}

function relationshipsXml(relationships: Writing["relationships"]): string {
  return (
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` +
    `<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">` +
    relationships
      .map((r) => `<Relationship Id="${r.id}" Type="${r.type}" Target="${xmlText(r.target)}"${r.external ? ' TargetMode="External"' : ""}/>`)
      .join("") +
    `</Relationships>`
  );
}

function coreXml(title: string): string {
  const now = new Date().toISOString().replace(/\.\d{3}Z$/, "Z");
  return (
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` +
    `<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" ` +
    `xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" ` +
    `xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">` +
    `<dc:title>${xmlText(title)}</dc:title><dc:creator>OnePDF</dc:creator>` +
    `<dcterms:created xsi:type="dcterms:W3CDTF">${now}</dcterms:created>` +
    `<dcterms:modified xsi:type="dcterms:W3CDTF">${now}</dcterms:modified>` +
    `</cp:coreProperties>`
  );
}

/** The written document as the bytes of a .docx. */
export function buildDocx(document: WriterDocument): Uint8Array {
  const writing = new Writing(document);
  // The body first: writing it is what registers the links, pictures and lists the other parts list.
  const body = documentXml(writing);
  const encode = (text: string) => new TextEncoder().encode(text);
  const files: { name: string; data: Uint8Array }[] = [
    {
      name: "[Content_Types].xml",
      data: encode(
        `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` +
          `<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">` +
          `<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>` +
          `<Default Extension="xml" ContentType="application/xml"/>` +
          `<Default Extension="png" ContentType="image/png"/>` +
          `<Default Extension="jpeg" ContentType="image/jpeg"/>` +
          `<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>` +
          `<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>` +
          `<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>` +
          `<Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>` +
          `<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>` +
          `</Types>`,
      ),
    },
    {
      name: "_rels/.rels",
      data: encode(
        relationshipsXml([
          { id: "rId1", type: `${REL}/officeDocument`, target: "word/document.xml" },
          { id: "rId2", type: "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", target: "docProps/core.xml" },
        ]),
      ),
    },
    { name: "docProps/core.xml", data: encode(coreXml(document.title)) },
    { name: "word/document.xml", data: encode(body) },
    { name: "word/styles.xml", data: encode(stylesXml(document)) },
    { name: "word/numbering.xml", data: encode(numberingXml(writing)) },
    {
      name: "word/settings.xml",
      data: encode(`<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:settings xmlns:w="${W_NS}"><w:defaultTabStop w:val="720"/></w:settings>`),
    },
    { name: "word/_rels/document.xml.rels", data: encode(relationshipsXml(writing.relationships)) },
    ...writing.media.map((media) => ({ name: `word/media/${media.name}`, data: media.bytes })),
  ];
  return zipStored(files);
}

/** Blank pages: a document of `count` empty pages, to write on with the editor's tools. */
export function blankDocument(page: PageSetup, count: number): WriterDocument {
  const pages = Math.max(1, Math.min(Math.round(count), 200));
  const blocks: Block[] = [];
  for (let index = 0; index < pages; index++) {
    if (index > 0) blocks.push({ kind: "pageBreak" });
    blocks.push({ kind: "paragraph", style: "normal", inlines: [] });
  }
  return { title: "Blank", font: "Arial", sizePt: 11, page, blocks, images: new Map() };
}
