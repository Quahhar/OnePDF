/**
 * Everything a person can do to an open file, as the side panel and the
 * command bar offer it.
 *
 * Two kinds of thing live here. A *tool* is armed and used on the page: a
 * highlighter, a pen, the paragraph editor, and comes from `tools.ts`. A
 * *panel* is a page of the side panel that acts on the whole file: compress,
 * merge, sign. Both are described once, here, and the tools list, the command
 * bar and the page titles are all built from this: a tool cannot exist without
 * a way to reach it, because `Record<Tool, …>` and `Record<PanelName, …>`
 * refuse to compile without an entry for each.
 */

import { msg, t } from "../i18n";
import type { IconName } from "./icons";
import { groups, specOf, tools, toolsIn, type Tool, type ToolGroup } from "./tools";

export type PanelName =
  | "comments"
  | "forms"
  | "sign"
  | "pages"
  | "compress"
  | "merge"
  | "split"
  | "convert"
  | "watermark"
  | "pageNumbers"
  | "protect"
  | "ocr"
  | "find"
  | "outline"
  | "properties";

/**
 * What the side panel is showing.
 *
 * `tools` is the list of everything; `family` is one family of tools, with the
 * armed one's settings; `panel` is one whole-file page; `text` is the
 * paragraph being typed in, whose formatting the editor puts there itself.
 */
export type SidePage =
  | { kind: "tools" }
  | { kind: "family"; group: ToolGroup }
  | { kind: "panel"; name: PanelName }
  | { kind: "text" };

/** What Convert can make of the open PDF. */
export type ConvertFormat = "word" | "excel" | "powerpoint" | "jpg" | "png" | "text" | "markdown";

/**
 * Something a page arrives already set up to do: how a tool page on the site
 * opens straight onto the job it is about: Convert with Word chosen, Merge
 * with the other files already in its list.
 */
export type Preset = { kind: "convert"; format: ConvertFormat } | { kind: "merge"; files: readonly File[] };

export type Target = { kind: "tool"; tool: Tool } | { kind: "panel"; name: PanelName; preset?: Preset };

/**
 * An entry's label, section and description are English, shown through
 * `t()`; {@link searchCatalog} matches a query against them in both.
 */
export interface CatalogEntry {
  id: string;
  label: string;
  /** The heading it sits under in the tools list. */
  section: Section;
  /** One line: what it does, in the words of someone who wants it done. */
  description: string;
  /** Other words people type for it. */
  keywords: readonly string[];
  /** The picture it goes by in the tools list. */
  icon: IconName;
  target: Target;
}

/** The headings of the tools list, grouped by what a person is trying to do. */
export const sections = [
  msg("Edit"),
  msg("Comment"),
  msg("Draw"),
  msg("Insert"),
  msg("Fill & sign"),
  msg("Organize"),
  msg("Protect"),
  msg("Text & info"),
] as const;
export type Section = (typeof sections)[number];

interface About {
  /** Overrides the tool's own label where the list needs a clearer one. */
  label?: string;
  icon: IconName;
  description: string;
  keywords: readonly string[];
}

const toolAbout: Record<Tool, About> = {
  select: {
    icon: "cursorText",
    label: msg("Edit text"),
    description: msg("Click a paragraph to retype it, drag it to move it"),
    keywords: ["edit", "type", "retype", "change text", "move", "paragraph", "select", "fix typo"],
  },
  text: { icon: "textAdd", description: msg("Type new words anywhere on the page"), keywords: ["type", "write", "insert text", "new text", "label"] },
  highlight: { icon: "highlight", description: msg("Mark words in colour"), keywords: ["marker", "highlighter", "mark"] },
  underline: { icon: "underline", description: msg("Draw a line under words"), keywords: ["mark", "line under"] },
  strikeOut: { icon: "strike", description: msg("Strike words through"), keywords: ["strikethrough", "cross out", "delete words"] },
  squiggly: { icon: "squiggly", description: msg("A wavy line under words"), keywords: ["wavy", "squiggle", "spelling"] },
  note: { icon: "note", description: msg("Pin a comment to a spot on the page"), keywords: ["comment", "sticky note", "annotation"] },
  textBox: { icon: "textBox", description: msg("A box of comment text on the page"), keywords: ["callout", "free text", "comment", "annotation"] },
  ink: { icon: "pen", description: msg("Draw with the pointer, or sign by hand"), keywords: ["pen", "draw", "signature", "scribble", "handwriting", "pencil"] },
  rectangle: { icon: "square", description: msg("A box"), keywords: ["square", "box", "shape"] },
  ellipse: { icon: "ellipse", description: msg("An oval or a circle"), keywords: ["circle", "oval", "shape"] },
  line: { icon: "line", description: msg("A straight line"), keywords: ["rule", "shape"] },
  arrow: { icon: "arrow", description: msg("An arrow, pointing where you finish"), keywords: ["pointer", "shape"] },
  polygon: { icon: "polygon", description: msg("A closed shape you draw round"), keywords: ["shape", "outline", "lasso"] },
  image: { icon: "image", description: msg("Put a picture on the page"), keywords: ["picture", "photo", "png", "jpg", "logo", "signature image"] },
  link: { icon: "link", description: msg("Make an area open a web page or another page"), keywords: ["url", "hyperlink", "web address"] },
  stamp: { icon: "stamp", description: msg("APPROVED, PAID, DRAFT and the like"), keywords: ["approved", "paid", "draft", "confidential", "rubber stamp"] },
  redact: { icon: "redact", description: msg("Black out and remove what is underneath"), keywords: ["black out", "censor", "hide", "remove", "private"] },
};

const panelAbout: Record<PanelName, About & { label: string; section: Section }> = {
  comments: {
    icon: "comments",
    label: msg("All comments"),
    section: "Comment",
    description: msg("Every comment and drawing in this file"),
    keywords: ["annotations", "notes", "review", "list"],
  },
  forms: {
    icon: "form",
    label: msg("Fill form"),
    section: "Fill & sign",
    description: msg("Type into the form's own fields"),
    keywords: ["form fields", "acroform", "checkbox", "fill in", "field"],
  },
  sign: {
    icon: "signature",
    label: msg("Sign"),
    section: "Fill & sign",
    description: msg("Sign or certify with a certificate"),
    keywords: ["signature", "certificate", "digital", "certify", "p12", "pfx", "verify"],
  },
  pages: {
    icon: "pages",
    label: msg("Pages"),
    section: "Organize",
    description: msg("Rotate, add, delete, reorder or copy pages"),
    keywords: ["rotate", "reorder", "insert page", "delete page", "duplicate", "flatten", "organise", "organize"],
  },
  compress: {
    icon: "compress",
    label: msg("Compress"),
    section: "Organize",
    description: msg("Make this file smaller"),
    keywords: ["shrink", "optimise", "optimize", "reduce size", "smaller", "file size"],
  },
  merge: {
    icon: "merge",
    label: msg("Merge"),
    section: "Organize",
    description: msg("Add other PDFs to the end of this one"),
    keywords: ["combine", "join", "append", "add files"],
  },
  split: {
    icon: "split",
    label: msg("Split"),
    section: "Organize",
    description: msg("Save pages as separate files"),
    keywords: ["extract", "separate", "pages", "cut"],
  },
  convert: {
    icon: "convert",
    label: msg("Convert"),
    section: "Organize",
    description: msg("Save as Word, Excel, PowerPoint, pictures or text"),
    keywords: [
      "export",
      "save as",
      "word",
      "docx",
      "doc",
      "excel",
      "xlsx",
      "spreadsheet",
      "powerpoint",
      "pptx",
      "slides",
      "jpg",
      "jpeg",
      "png",
      "image",
      "picture",
      "text",
      "txt",
      "markdown",
      "to word",
      "to excel",
      "to text",
    ],
  },
  watermark: {
    icon: "droplet",
    label: msg("Watermark"),
    section: "Insert",
    description: msg("Put words or a picture across every page"),
    keywords: ["confidential", "draft", "logo", "background text", "stamp pages", "copyright"],
  },
  pageNumbers: {
    icon: "hash",
    label: msg("Page numbers"),
    section: "Insert",
    description: msg("Number the pages, with headers and footers"),
    keywords: ["numbering", "number pages", "footer", "header", "page x of y", "bates"],
  },
  protect: {
    icon: "lock",
    label: msg("Password"),
    section: "Protect",
    description: msg("Lock the file with a password"),
    keywords: ["encrypt", "lock", "security", "protect", "permissions", "unlock"],
  },
  ocr: {
    icon: "scan",
    label: msg("OCR"),
    section: "Text & info",
    description: msg("Recognise the words on scanned pages"),
    keywords: ["recognise", "recognize", "scan", "scanned", "read text", "photo of text"],
  },
  find: {
    icon: "search",
    label: msg("Find"),
    section: "Text & info",
    description: msg("Search the words on every page"),
    keywords: ["search", "look for", "locate"],
  },
  outline: {
    icon: "bookmark",
    label: msg("Bookmarks"),
    section: "Text & info",
    description: msg("The file's table of contents"),
    keywords: ["outline", "navigation", "contents", "toc", "chapters"],
  },
  properties: {
    icon: "info",
    label: msg("Document info"),
    section: "Text & info",
    description: msg("Title, author, subject and keywords"),
    keywords: ["metadata", "properties", "title", "author", "subject"],
  },
};

const groupSection: Record<ToolGroup, Section> = {
  edit: "Edit",
  comment: "Comment",
  draw: "Draw",
  insert: "Insert",
  protect: "Protect",
};

/** The name a tool goes by in the panel and the command bar, in the language in use. */
export const toolLabel = (tool: Tool): string => t(toolAbout[tool].label ?? specOf(tool).label);

export const toolDescription = (tool: Tool): string => t(toolAbout[tool].description);

export const toolIcon = (tool: Tool): IconName => toolAbout[tool].icon;

export const panelLabel = (name: PanelName): string => t(panelAbout[name].label);

export const panelDescription = (name: PanelName): string => t(panelAbout[name].description);

/** Every panel name, in the order the list offers them. */
export const panelNames = Object.keys(panelAbout) as PanelName[];

/** The title of a family's page: the group's own label, in the language in use. */
export const familyLabel = (group: ToolGroup): string => t(groups.find((entry) => entry.group === group)?.label ?? group);

/** The tools a family's page offers, in the list's order. */
export const familyTools = (group: ToolGroup): Tool[] => toolsIn(group).map((spec) => spec.tool);

/** Every entry, in the order the tools list shows them. */
export const catalog: CatalogEntry[] = [
  ...tools.map(
    (spec): CatalogEntry => ({
      id: `tool:${spec.tool}`,
      label: toolAbout[spec.tool].label ?? spec.label,
      section: groupSection[spec.group],
      description: toolAbout[spec.tool].description,
      keywords: toolAbout[spec.tool].keywords,
      icon: toolAbout[spec.tool].icon,
      target: { kind: "tool", tool: spec.tool },
    }),
  ),
  ...panelNames.map(
    (name): CatalogEntry => ({
      id: `panel:${name}`,
      label: panelAbout[name].label,
      section: panelAbout[name].section,
      description: panelAbout[name].description,
      keywords: panelAbout[name].keywords,
      icon: panelAbout[name].icon,
      target: { kind: "panel", name },
    }),
  ),
].sort((a, b) => sections.indexOf(a.section) - sections.indexOf(b.section));

/** The page a catalog entry opens. */
export function pageFor(target: Target): SidePage {
  return target.kind === "tool" ? { kind: "family", group: specOf(target.tool).group } : { kind: "panel", name: target.name };
}

/**
 * How well a query matches some text, higher is better, 0 for no match.
 *
 * The label counts most, then any word of it or of the keywords that the query
 * starts, then the query appearing anywhere. Every word of a query of several
 * has to match somewhere, so "to text" finds Convert and not everything with
 * "to" in it.
 */
export function score(query: string, label: string, keywords: readonly string[], description = ""): number {
  const wanted = query.trim().toLowerCase();
  if (wanted === "") return 1;
  const title = label.toLowerCase();
  if (title === wanted) return 100;
  if (title.startsWith(wanted)) return 80;
  const words = [title, ...keywords.map((keyword) => keyword.toLowerCase())];
  if (words.some((word) => word === wanted)) return 70;
  if (words.some((word) => word.startsWith(wanted) || word.split(/\s+/).some((part) => part.startsWith(wanted)))) return 50;
  if (title.includes(wanted)) return 40;
  if (words.some((word) => word.includes(wanted))) return 30;
  const haystack = [...words, description.toLowerCase()].join(" ");
  const parts = wanted.split(/\s+/).filter(Boolean);
  if (parts.length > 1 && parts.every((part) => haystack.includes(part))) return 20;
  if (description.toLowerCase().includes(wanted)) return 10;
  return 0;
}

/**
 * The catalog entries that match a query, best first: by the words of the
 * language in use, and by the English ones, which the keywords are in.
 */
export function searchCatalog(query: string, entries: readonly CatalogEntry[] = catalog): CatalogEntry[] {
  return entries
    .map((entry, index) => ({
      entry,
      index,
      rank: score(query, t(entry.label), [...entry.keywords, entry.label], `${t(entry.description)} ${entry.description}`),
    }))
    .filter((match) => match.rank > 0)
    .sort((a, b) => b.rank - a.rank || a.index - b.index)
    .map((match) => match.entry);
}
