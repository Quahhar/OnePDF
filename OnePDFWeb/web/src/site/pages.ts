/**
 * Every page of the public site, and what each says.
 *
 * One table feeds everything a search engine or a visitor sees: the page, its
 * `<title>` and description, its structured data, the links between pages, the
 * sitemap, and the server's redirects from other spellings of each address.
 * A page is typed against the app's own targets, so a page cannot promise a
 * tool the app does not open, and `pages.test.ts` holds every page to the
 * limits search engines show (a title that fits, a description that is not cut).
 *
 * Every claim here is something the engine does. Where a conversion rebuilds
 * a layout rather than copying it, the page says so.
 */

import type { Target } from "../app/catalog";
import { locale, locales, msg, type Locale } from "../i18n";
import type { IconName } from "../app/icons";
import { appPrivacyEffective, appPrivacyHtml } from "./appPrivacy";
import { guides } from "./guides";
import { priced, site } from "./site";

/**
 * The folder the site is served from, without its last slash: `""` at the
 * root of its own host, `"/onepdf"` inside another site. The build's `base`.
 */
export const siteBase = (import.meta.env?.BASE_URL ?? "/").replace(/\/+$/, "");

export type Category = "Edit & sign" | "Organize" | "Convert from PDF" | "Convert to PDF" | "Security & scans";

export const categories: readonly Category[] = ["Convert from PDF", "Convert to PDF", "Edit & sign", "Organize", "Security & scans"];

/** Which files a page's picker takes. */
export type Input = "pdf" | "pdfs" | "images" | "word" | "excel" | "powerpoint" | "text";

export const accepts: Record<Input, { accept: string; multiple: boolean; noun: string }> = {
  pdf: { accept: "application/pdf,.pdf", multiple: false, noun: "PDF" },
  pdfs: { accept: "application/pdf,.pdf", multiple: true, noun: "PDFs" },
  images: { accept: "image/jpeg,image/png,.jpg,.jpeg,.png", multiple: true, noun: "pictures" },
  word: { accept: ".docx,application/vnd.openxmlformats-officedocument.wordprocessingml.document", multiple: false, noun: "Word document" },
  excel: {
    accept:
      ".xlsx,.xlsm,.xlsb,.xls,.ods,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet,application/vnd.ms-excel,application/vnd.oasis.opendocument.spreadsheet",
    multiple: false,
    noun: "spreadsheet",
  },
  powerpoint: { accept: ".pptx,application/vnd.openxmlformats-officedocument.presentationml.presentation", multiple: false, noun: "presentation" },
  text: { accept: ".txt,.md,.markdown,text/plain,text/markdown", multiple: false, noun: "text file" },
};

export interface Step {
  title: string;
  body: string;
}

export interface Feature {
  title: string;
  body: string;
}

export interface Question {
  q: string;
  a: string;
}

/**
 * Questions under one heading on the FAQ page, at `#id`; `path` links the
 * heading to its tool.
 */
export interface QuestionGroup {
  id: string;
  heading: string;
  path?: string;
  items: readonly Question[];
}

export interface ToolPage {
  kind: "tool";
  /** The language the page is in; English when not given. */
  locale?: Locale;
  slug: string;
  /** Other addresses people type for this page; the server sends them here. */
  aliases: readonly string[];
  /** The short name used in menus and links. */
  name: string;
  /**
   * What the tool does, as the end of "How to …": "merge PDF files". Given
   * by each language; in English it is read from the heading ({@link actionOf}).
   */
  action?: string;
  category: Category;
  icon: IconName;
  title: string;
  description: string;
  h1: string;
  lead: string;
  input: Input;
  /** What the app opens on once the file is in; `null` for the page itself. */
  target: Target | null;
  /**
   * A page that starts without a file: "write" opens the writer, where a PDF
   * is made from nothing. Its button starts writing instead of asking for a
   * file, and a file dropped on it still opens as anywhere else.
   */
  start?: "write";
  cta: string;
  steps: readonly [Step, Step, Step];
  /**
   * How the tool works and when to use it, in a paragraph or two: below the
   * steps on the tool's page (site.toolPageExtras). Every claim is one the
   * tool's features and questions already make.
   */
  about: readonly string[];
  /** Named in the page's structured data, and shown below the steps (site.toolPageExtras). */
  features: readonly Feature[];
  /** Asked on the FAQ page, under this tool's name. */
  faq: readonly Question[];
  /** Tools to suggest next, below the questions (site.toolPageExtras). */
  related: readonly string[];
}

export interface HomePage {
  kind: "home";
  locale?: Locale;
  slug: "";
  title: string;
  description: string;
  /**
   * Below the files: what OnePDF is, every tool, and why to use it. The
   * screen above stays the app's own ("What are we opening?"); this is for
   * a visitor arriving from a search, and the words a search engine ranks
   * the home page by.
   */
  h1: string;
  lead: string;
  reasons: readonly Feature[];
}

/**
 * A piece of running text: a paragraph, or a list. In either, `[words](slug)`
 * links the words to the page at that slug (`[FAQ](faq#merge-pdf)` to a part
 * of it), `[words](https://…)` to another site, and `**words**` are strong. A link to a page that
 * does not exist fails the build.
 */
export type Block = string | { list: readonly string[]; ordered?: boolean };

export interface Section {
  heading: string;
  /** A slug the heading links to: on the guides page, each guide. */
  href?: string;
  paragraphs: readonly Block[];
}

/**
 * What makes an article a guide: an answer to one question people search
 * for, dated, marked up as an article, listed on /guides, and linked from
 * the page of every tool it uses.
 */
export interface Guide {
  /** YYYY-MM-DD. */
  published: string;
  /** YYYY-MM-DD, when what it says changed since. */
  updated?: string;
  /** One or two sentences, for the guides page. */
  summary: string;
  /** The tools it uses, by slug, offered at its end. */
  tools: readonly string[];
}

/**
 * A page of words, linked from the footer. One with no sections and no
 * questions is not written yet: it is published so its link works, but kept
 * out of search results and the sitemap until it says something.
 */
export interface ArticlePage {
  kind: "article";
  locale?: Locale;
  slug: string;
  aliases: readonly string[];
  name: string;
  title: string;
  description: string;
  h1: string;
  /** A line under the heading: a legal text's effective date. */
  meta?: string;
  sections: readonly Section[];
  guide?: Guide;
  questions?: readonly QuestionGroup[];
  /**
   * Words kept exactly as written somewhere they are a commitment (a legal
   * text), as HTML, shown after `sections`. Ours, never a visitor's.
   */
  html?: string;
}

export interface NotFoundPage {
  kind: "notFound";
  locale?: Locale;
  slug: "404";
  title: string;
  description: string;
}

export type SitePage = HomePage | ToolPage | ArticlePage | NotFoundPage;

/**
 * "Is my file uploaded?", answered for both ways OnePDF is used. Signed out,
 * never. Signed in with a TensorActivity account, the files opened are saved
 * to the account (src/app/library.ts), and saying "No" would be untrue.
 */
const uploadAnswer =
  "Not unless you sign in. Signed out, your file is opened by OnePDF inside your browser, on your own device, and is not uploaded to any server. Signed in with a TensorActivity account, the files you open are also saved to your account, encrypted, so they are there on every device you sign in to.";

const tool = (page: Omit<ToolPage, "kind">): ToolPage => ({
  kind: "tool",
  ...page,
  title: priced(page.title),
  description: priced(page.description),
});

export const tools: readonly ToolPage[] = [
  // ------------------------------------------------------------ convert from PDF
  tool({
    slug: "pdf-to-word",
    aliases: ["pdftoword", "pdf-to-docx", "pdf-to-doc", "pdf-word"],
    name: "PDF to Word",
    category: "Convert from PDF",
    icon: "word",
    title: "PDF to Word Converter[[ Free]] – Editable DOCX | OnePDF",
    description:
      "Convert PDF to an editable Word document[[ for free]]. Keeps fonts, sizes, colours and layout, puts side-by-side text in tables. No upload, no sign-up.",
    h1: "Convert PDF to Word",
    lead: "Turn a PDF into a .docx you can edit in Word, Google Docs or LibreOffice.",
    about: [
      "A PDF does not remember how it was written. It records where each piece of text was drawn on the page, and little else: no paragraphs, no columns, no styles. To give you a Word document you can work in, OnePDF reads those positions back into paragraphs, finds the font, size and colour of every run of text, and writes each page as a section of a .docx the same size as the page.",
      "The conversion happens inside your browser, so contracts, CVs and statements are converted without being sent anywhere. A scanned page has no text to read until it is recognised: run OCR first and its words convert like any others.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "convert", preset: { kind: "convert", format: "word" } },
    cta: "Choose a PDF",
    steps: [
      { title: "Choose your PDF", body: "Pick it or drop it anywhere on this page. It opens in your browser." },
      { title: "Convert to Word", body: "Word is already selected in the Convert panel. Press Convert." },
      { title: "Save the .docx", body: "The Word file is saved to your device, ready to open and edit." },
    ],
    features: [
      { title: "Formatting kept", body: "Every paragraph keeps its font, size, colour, bold, italic, underline and alignment, and sits where it was on the page." },
      { title: "One section per page", body: "Each page becomes a Word section with the page's own size, so mixed A4, Letter and landscape pages stay as they were." },
      { title: "Columns and tables stay side by side", body: "Text that sat side by side (two columns, table cells, a label beside its value) goes into a borderless table, so it stays editable." },
      { title: "Scans too", body: "Run OCR on a scanned PDF first and its recognised words convert as real, editable text." },
    ],
    faq: [
      { q: "Is the Word file editable?", a: "Yes. Text comes out as real Word paragraphs and runs, not pictures of text, so you can retype, restyle and reflow it." },
      { q: "Will it look exactly like the PDF?", a: "Close to it. A PDF records where each line was drawn, not how the document was built, so the layout is rebuilt from the page. Fonts you do not have are replaced by Word with similar ones, and drawn lines and shapes are left out; the converter tells you when it leaves something out." },
      { q: "Can I convert a scanned PDF to Word?", a: "Yes. Open it, run OCR from the tools list to recognise its words, then convert. Without OCR a scanned page comes across as a picture." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
      { q: "Does it work with Google Docs and LibreOffice?", a: "Yes. The result is a standard .docx file, which Word, Google Docs, Pages and LibreOffice all open." },
    ],
    related: ["pdf-to-excel", "pdf-to-powerpoint", "word-to-pdf", "ocr-pdf"],
  }),
  tool({
    slug: "pdf-to-excel",
    aliases: ["pdftoexcel", "pdf-to-xlsx", "pdf-to-xls", "pdf-excel"],
    name: "PDF to Excel",
    category: "Convert from PDF",
    icon: "sheet",
    title: "PDF to Excel Converter[[ Free]] – Tables to XLSX | OnePDF",
    description:
      "Convert PDF tables to an Excel spreadsheet[[ for free]]. Words land in rows and columns and numbers stay numbers you can sum. Nothing is uploaded.",
    h1: "Convert PDF to Excel",
    lead: "Get the tables out of a PDF and into an .xlsx workbook: every page a sheet, every number a real number.",
    about: [
      "A table in a PDF is only words placed in a grid; the file does not know they form a table. OnePDF looks at where every word sits, turns the gaps running down the page into columns and the lines into rows, and writes each page to its own sheet of an .xlsx workbook.",
      "Amounts such as 1,234.50, (12) and 45% become real numbers with the page's own formatting, so you can sum and sort them straight away, while codes like 007 stay text. Bank statements and invoices stay on your device throughout: nothing is uploaded to convert them.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "convert", preset: { kind: "convert", format: "excel" } },
    cta: "Choose a PDF",
    steps: [
      { title: "Choose your PDF", body: "A statement, an invoice, a report with tables: pick it or drop it here." },
      { title: "Convert to Excel", body: "Excel is selected in the Convert panel. Press Convert." },
      { title: "Open the workbook", body: "Each page is its own sheet, with the words in the rows and columns they sat in." },
    ],
    features: [
      { title: "Rows and columns from the page", body: "Words are put into rows by the line they sit on and into columns by where they sit across the page, so a table reads as a table." },
      { title: "Numbers you can sum", body: "1,234.50, (12) and 45% become the numbers they are, with the page's own formatting, so formulas work straight away." },
      { title: "Bold headers kept", body: "Text set in bold on the page is bold in its cell." },
    ],
    faq: [
      { q: "Does it find tables automatically?", a: "Yes. It looks at where every word sits: the gaps down the page become columns and the lines become rows. Text outside tables comes across too, a line per row." },
      { q: "Are numbers converted to real numbers?", a: "Yes, when they read as numbers. A code with a leading zero, like 007, stays text so it is not changed, and an amount with a currency sign stays as written." },
      { q: "Can it convert a scanned bank statement?", a: "Run OCR first so the words are recognised, then convert to Excel." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["pdf-to-word", "excel-to-pdf", "ocr-pdf", "pdf-to-text"],
  }),
  tool({
    slug: "pdf-to-powerpoint",
    aliases: ["pdftopowerpoint", "pdf-to-ppt", "pdf-to-pptx", "pdf-to-slides"],
    name: "PDF to PowerPoint",
    category: "Convert from PDF",
    icon: "slides",
    title: "PDF to PowerPoint[[ Free]] – Editable PPTX Slides | OnePDF",
    description:
      "Convert PDF to PowerPoint[[ for free]]: every page a slide with editable text boxes, pictures and shapes where they were. Private: nothing is uploaded.",
    h1: "Convert PDF to PowerPoint",
    lead: "Turn each PDF page into a PowerPoint slide whose text, pictures and boxes you can still move and edit.",
    about: [
      "Someone sends a deck as a PDF and you need to change one slide. OnePDF rebuilds each page as a PowerPoint slide: every paragraph becomes a text box in its own font, size and colour, photos and logos are carried across as the original images, and filled boxes and straight lines become shapes you can recolour.",
      "Curves and freehand drawings are left out, and the converter says so, rather than the whole slide being flattened into a picture. Open the .pptx in PowerPoint, Keynote or Google Slides and edit it as usual.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "convert", preset: { kind: "convert", format: "powerpoint" } },
    cta: "Choose a PDF",
    steps: [
      { title: "Choose your PDF", body: "A deck someone sent as a PDF, a handout, a poster: pick it or drop it." },
      { title: "Convert to PowerPoint", body: "PowerPoint is selected in the Convert panel. Press Convert." },
      { title: "Edit your slides", body: "Open the .pptx in PowerPoint, Keynote or Google Slides and change anything." },
    ],
    features: [
      { title: "Text boxes where the text was", body: "Every paragraph becomes a text box at its place on the slide, in its own font, size and colour." },
      { title: "Pictures stay pictures", body: "Photos and logos are carried across as the original images, not screenshots of the page." },
      { title: "Boxes and rules as shapes", body: "Filled rectangles and straight lines become PowerPoint shapes you can recolour and resize." },
    ],
    faq: [
      { q: "Can I edit the slides?", a: "Yes. Text is in real text boxes and pictures are real pictures, so everything can be moved, restyled and retyped." },
      { q: "What happens to pages of different sizes?", a: "A presentation has one slide size, so pages of another size are scaled to fit and centred. The converter says when it does this." },
      { q: "Are curved drawings kept?", a: "Rectangles and straight lines are. Curves and freehand drawings are left out, and the converter tells you when it does." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["powerpoint-to-pdf", "pdf-to-word", "pdf-to-jpg", "edit-pdf"],
  }),
  tool({
    slug: "pdf-to-jpg",
    aliases: ["pdftojpg", "pdf-to-jpeg", "pdf-to-image", "pdf-to-images"],
    name: "PDF to JPG",
    category: "Convert from PDF",
    icon: "image",
    title: "PDF to JPG[[ Free]] – Save PDF Pages as Images | OnePDF",
    description:
      "Convert PDF pages to JPG images[[ for free]], one picture per page at 144 dpi. Works in your browser; your PDF is never uploaded anywhere.",
    h1: "Convert PDF to JPG",
    lead: "Save a PDF's pages as JPG pictures: every page, or just the one you need.",
    about: [
      "Each page is drawn at 144 dots per inch, twice the size it appears on screen at 100%, and saved as a JPG: an A4 page comes out about 1190 × 1684 pixels. That is sharp enough for slides, documents and messages, and small enough to send.",
      "Save every page into a folder, numbered in order, or only the page you are looking at. For text, charts and line drawings that must stay perfectly crisp, choose PNG in the same panel instead.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "convert", preset: { kind: "convert", format: "jpg" } },
    cta: "Choose a PDF",
    steps: [
      { title: "Choose your PDF", body: "Pick the file or drop it on this page." },
      { title: "Pick the pages", body: "Every page, or only the one on screen. JPG is already selected." },
      { title: "Save the pictures", body: "Choose a folder and each page is saved as its own .jpg." },
    ],
    features: [
      { title: "Sharp at 144 dpi", body: "Twice screen resolution: clear on phones and in documents, small enough to send." },
      { title: "All pages or one", body: "Save a whole document into a folder, or just the page you are looking at." },
      { title: "Need transparency or crisper text?", body: "Choose PNG instead in the same panel: lossless, and best for text and diagrams." },
    ],
    faq: [
      { q: "What resolution are the images?", a: "144 dots per inch, so an A4 page comes out about 1190 × 1684 pixels." },
      { q: "JPG or PNG?", a: "JPG makes smaller files and suits photos and scans. PNG is lossless and keeps text and line drawings perfectly sharp. Both are in the Convert panel." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["pdf-to-png", "jpg-to-pdf", "compress-pdf", "split-pdf"],
  }),
  tool({
    slug: "pdf-to-png",
    aliases: ["pdftopng", "pdf-png"],
    name: "PDF to PNG",
    category: "Convert from PDF",
    icon: "image",
    title: "PDF to PNG[[ Free]] – Sharp, Lossless Page Images | OnePDF",
    description:
      "Convert PDF pages to lossless PNG images[[ for free]]. Text and drawings stay crisp. Runs in your browser, so your PDF is never uploaded.",
    h1: "Convert PDF to PNG",
    lead: "Save PDF pages as lossless PNG pictures: the right choice for text, charts and diagrams.",
    about: [
      "PNG is lossless: letters, lines and flat colours come out exactly as drawn, without the smudging JPG compression adds around edges. That makes it the right format for pages of text, charts, diagrams and screenshots you will drop into a presentation, a wiki or a design tool.",
      "Pages are drawn at 144 dots per inch and saved one file per page into the folder you choose. Your PDF is read and drawn by OnePDF in your browser, so it is never uploaded.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "convert", preset: { kind: "convert", format: "png" } },
    cta: "Choose a PDF",
    steps: [
      { title: "Choose your PDF", body: "Pick it or drop it anywhere on this page." },
      { title: "Pick the pages", body: "Every page, or the one on screen. PNG is already selected." },
      { title: "Save the pictures", body: "Each page is saved as its own .png file." },
    ],
    features: [
      { title: "Lossless", body: "No compression artefacts round letters or lines, however closely you zoom in." },
      { title: "Made for slides and docs", body: "Drop a page straight into a presentation, a wiki or a design tool." },
      { title: "Whole document at once", body: "Save every page into a folder you choose, numbered in order." },
    ],
    faq: [
      { q: "Why PNG instead of JPG?", a: "PNG keeps text, charts and line art perfectly sharp. JPG files are smaller and better for photographs." },
      { q: "What size are the images?", a: "Pages are drawn at 144 dots per inch, twice the size they appear on screen at 100%." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["pdf-to-jpg", "png-to-pdf", "split-pdf", "pdf-to-powerpoint"],
  }),
  tool({
    slug: "pdf-to-text",
    aliases: ["pdftotext", "pdf-to-txt", "pdf-to-markdown", "pdf-to-md", "extract-text-from-pdf"],
    name: "PDF to Text",
    category: "Convert from PDF",
    icon: "text",
    title: "PDF to Text[[ Free]] – Extract Text or Markdown | OnePDF",
    description:
      "Extract the text of a PDF as plain text or Markdown[[ for free]], in reading order, columns included. Scans work after OCR. No upload.",
    h1: "Convert PDF to Text or Markdown",
    lead: "Get the words out of a PDF in the order a person reads them: as plain text, or as Markdown with its headings and lists.",
    about: [
      "Copying text out of a PDF often gives you lines from two columns woven together, because a PDF stores text in the order it was drawn, not the order it is read. OnePDF works out the reading order first: columns one at a time, side-by-side blocks kept together.",
      "Save it as plain text, or as Markdown that keeps headings (found from text set larger than the body), bold, italic, lists and simple tables. It is a quick way to move a document into a notes app, a wiki or a prompt.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "convert", preset: { kind: "convert", format: "text" } },
    cta: "Choose a PDF",
    steps: [
      { title: "Choose your PDF", body: "Pick it or drop it on this page." },
      { title: "Text or Markdown", body: "Plain text is selected; switch to Markdown to keep headings, bold, lists and tables." },
      { title: "Save the file", body: "A .txt or .md file is saved to your device." },
    ],
    features: [
      { title: "Reading order, not drawing order", body: "Columns are read one at a time and side-by-side blocks stay together, so paragraphs do not interleave." },
      { title: "Markdown that keeps structure", body: "Headings come from text set larger than the body, and bold, italic, lists and simple tables are kept." },
      { title: "Scanned pages too", body: "Run OCR first and the recognised words are included." },
    ],
    faq: [
      { q: "Does it work on scanned PDFs?", a: "Yes, once the scan has been recognised with OCR. Without OCR a scanned page has no text to extract, and the converter says which pages those are." },
      { q: "What does the Markdown keep?", a: "Headings, bold and italic text, bulleted and numbered lists, and text that sat side by side as tables. Fonts, colours and positions are not part of Markdown." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["ocr-pdf", "pdf-to-word", "text-to-pdf", "pdf-to-excel"],
  }),

  // -------------------------------------------------------------- convert to PDF
  tool({
    slug: "word-to-pdf",
    aliases: ["wordtopdf", "docx-to-pdf", "doc-to-pdf", "word-pdf"],
    name: "Word to PDF",
    category: "Convert to PDF",
    icon: "word",
    title: "Word to PDF Converter[[ Free]] – DOCX to PDF | OnePDF",
    description:
      "Convert Word documents to PDF[[ for free]]: headings, lists, tables, pictures and page sizes kept, any language. In your browser, with no upload.",
    h1: "Convert Word to PDF",
    lead: "Turn a .docx into a PDF that looks the same on every device, with its styles, lists, tables and pictures.",
    about: [
      "OnePDF lays out a .docx page by page in your browser, following the document's own styles: headings, fonts, sizes, colours, bullets and numbering, tables with merged cells and shading, and pictures where they were. Text in every script is shaped properly, Arabic, Hebrew, Hindi and Chinese included.",
      "If a font the document uses is not on your device, the nearest face of the same kind is used and you are told which. Headers and footers are not carried yet, and the converter says when a document has them. The PDF opens in the editor, so you can check it, sign it or merge it with other files before saving.",
    ],
    input: "word",
    target: null,
    cta: "Choose a Word file",
    steps: [
      { title: "Choose your .docx", body: "Pick the Word document or drop it here." },
      { title: "It becomes a PDF", body: "The document is laid out page by page and opens as a PDF you can check." },
      { title: "Save it", body: "Press Save to keep the PDF, or edit it first with any tool." },
    ],
    features: [
      { title: "Styles and lists", body: "Headings, fonts, sizes, colours, bullets and numbered lists follow the document's own styles." },
      { title: "Tables and pictures", body: "Tables keep their columns, merged cells and shading; JPEG and PNG pictures sit where they were." },
      { title: "Every script", body: "Arabic, Hebrew, Hindi, Chinese, Yoruba: text in any language is shaped and drawn correctly." },
    ],
    faq: [
      { q: "Which Word files can I convert?", a: "Any .docx, the format Word has saved since 2007. For an older .doc, open it in Word, save it as .docx, then convert." },
      { q: "Will my fonts be kept?", a: "Your document's fonts are used when this device has them. Otherwise the nearest face of the same kind (serif, sans-serif or monospace) is used, and the converter tells you which fonts were replaced." },
      { q: "Are headers and footers included?", a: "Not yet. Body text, tables, lists and pictures are; the converter tells you when a document has headers or footers it left out." },
      { q: "Is my document uploaded?", a: uploadAnswer },
    ],
    related: ["pdf-to-word", "excel-to-pdf", "powerpoint-to-pdf", "merge-pdf"],
  }),
  tool({
    slug: "excel-to-pdf",
    aliases: ["exceltopdf", "xlsx-to-pdf", "xls-to-pdf", "ods-to-pdf", "spreadsheet-to-pdf"],
    name: "Excel to PDF",
    category: "Convert to PDF",
    icon: "sheet",
    title: "Excel to PDF Converter[[ Free]] – XLSX to PDF | OnePDF",
    description:
      "Convert Excel spreadsheets to PDF[[ for free]]: .xlsx, .xls and .ods. Every sheet printed as a clean grid that fits the page. Nothing is uploaded.",
    h1: "Convert Excel to PDF",
    lead: "Print a workbook to PDF: every sheet as a tidy grid, turned landscape or scaled to fit when it is wide.",
    about: [
      "A spreadsheet rarely fits a page by itself. OnePDF prints each sheet as a clean grid, turns wide sheets landscape or scales them to fit, and carries very wide ones on to the next page. Numbers are right-aligned and text left, and long text spills into the empty cells beside it, as Excel shows it.",
      "It reads .xlsx, .xlsm and .xlsb, the older .xls, and OpenDocument .ods from LibreOffice. Values are shown as Excel's General format shows them, with dates as year-month-day; cell colours, borders and charts are not carried yet, and the converter says so.",
    ],
    input: "excel",
    target: null,
    cta: "Choose a spreadsheet",
    steps: [
      { title: "Choose your spreadsheet", body: "An .xlsx, .xlsm, .xls or OpenDocument .ods file." },
      { title: "It becomes a PDF", body: "Each sheet is printed in turn, with its name at the top when there are several." },
      { title: "Save it", body: "Press Save to keep the PDF." },
    ],
    features: [
      { title: "Fits the page", body: "Wide sheets turn landscape or scale down to fit; very wide ones continue their columns on the next page." },
      { title: "Reads like Excel", body: "Numbers right-aligned, text left, long text spilling into empty cells beside it, as Excel shows it." },
      { title: "Old and open formats", body: "Excel 97–2003 .xls and LibreOffice .ods convert as well as .xlsx." },
    ],
    faq: [
      { q: "Which spreadsheet formats work?", a: ".xlsx, .xlsm, .xlsb, the older .xls, and OpenDocument .ods." },
      { q: "Are cell colours and number formats kept?", a: "Values are shown the way Excel's General format shows them, and dates as year-month-day. Cell colours, borders, fonts and charts are not carried yet, and the converter says so." },
      { q: "Is my spreadsheet uploaded?", a: uploadAnswer },
    ],
    related: ["pdf-to-excel", "word-to-pdf", "powerpoint-to-pdf", "compress-pdf"],
  }),
  tool({
    slug: "powerpoint-to-pdf",
    aliases: ["powerpointtopdf", "pptx-to-pdf", "ppt-to-pdf", "slides-to-pdf"],
    name: "PowerPoint to PDF",
    category: "Convert to PDF",
    icon: "slides",
    title: "PowerPoint to PDF[[ Free]] – PPTX Slides to PDF | OnePDF",
    description:
      "Convert PowerPoint presentations to PDF[[ for free]]: one page per slide with its theme, layout, text and pictures. Private, with no upload.",
    h1: "Convert PowerPoint to PDF",
    lead: "Share a deck as a PDF that anyone can open: one page per slide, with its theme colours, fonts, bullets and pictures.",
    about: [
      "A PDF opens the same on every device, which makes it the safe way to send slides. OnePDF draws each visible slide as a page the size of the slide, with the theme colours, fonts, placeholders, bullets, backgrounds and pictures that come from the slide, its layout and its master, the way PowerPoint draws them.",
      "Rectangles, rounded boxes, ellipses, arrows, lines and tables keep their fills and outlines. Hidden slides are skipped, as when PowerPoint prints. Charts and SmartArt are not drawn yet, and the converter tells you how many were left out.",
    ],
    input: "powerpoint",
    target: null,
    cta: "Choose a presentation",
    steps: [
      { title: "Choose your .pptx", body: "Pick the presentation or drop it on this page." },
      { title: "It becomes a PDF", body: "Every visible slide becomes a page the size of the slide." },
      { title: "Save it", body: "Press Save to keep the PDF, or merge it with other files first." },
    ],
    features: [
      { title: "Themes and layouts", body: "Placeholders, text styles, bullets, background colours and pictures come from the slide, its layout and its master, as PowerPoint draws them." },
      { title: "Shapes and tables", body: "Rectangles, rounded boxes, ellipses, arrows, lines and tables are drawn with their fills and outlines." },
      { title: "Hidden slides skipped", body: "Slides you hid are left out, as PowerPoint does when it prints." },
    ],
    faq: [
      { q: "Are animations or speaker notes included?", a: "No. A PDF has no animations, and speaker notes are not printed on slides." },
      { q: "Are charts converted?", a: "Not yet. Charts and SmartArt diagrams are left out, and the converter tells you how many." },
      { q: "Is my presentation uploaded?", a: uploadAnswer },
    ],
    related: ["pdf-to-powerpoint", "word-to-pdf", "merge-pdf", "compress-pdf"],
  }),
  tool({
    slug: "jpg-to-pdf",
    aliases: ["jpgtopdf", "jpeg-to-pdf", "image-to-pdf", "images-to-pdf", "photo-to-pdf"],
    name: "JPG to PDF",
    category: "Convert to PDF",
    icon: "image",
    title: "JPG to PDF[[ Free]] – Turn Photos Into One PDF | OnePDF",
    description:
      "Convert JPG photos to a PDF[[ for free]]. Several pictures become one PDF, a page each, turned the right way up. Nothing leaves your device.",
    h1: "Convert JPG to PDF",
    lead: "Put photos, scans and screenshots into one PDF: a page per picture, each the right way round.",
    about: [
      "Photograph a receipt, a signed form or a whiteboard and you have a JPG, when what you were asked for is a PDF. Choose one picture or many and each becomes a page of one PDF, sized to the picture and turned the way the camera was held, not the way its sensor stored it.",
      "Before saving you can reorder the pages, add text, compress the file for email, or run OCR so the words in the photos can be searched and copied. Your photos are read by your browser and never uploaded.",
    ],
    input: "images",
    target: null,
    cta: "Choose pictures",
    steps: [
      { title: "Choose your pictures", body: "Select one or many JPG or PNG files, or drop them here." },
      { title: "They become a PDF", body: "Each picture is a page, sized to it and turned the way the camera held it." },
      { title: "Save it", body: "Press Save, or edit, reorder or compress it first." },
    ],
    features: [
      { title: "Right way up", body: "Phone photos taken sideways are turned the way they were taken, not the way the sensor stored them." },
      { title: "Many pictures, one PDF", body: "Choose as many as you like; each becomes its own page, in the order chosen." },
      { title: "Edit before saving", body: "Add text, reorder pages, run OCR on a photographed document, or compress it for email." },
    ],
    faq: [
      { q: "Can I combine several images into one PDF?", a: "Yes. Select all of them at once and each becomes a page of the same PDF." },
      { q: "Can I make the words in a photo searchable?", a: "Yes. After converting, run OCR from the tools list to recognise the text." },
      { q: "Are my photos uploaded?", a: uploadAnswer },
    ],
    related: ["png-to-pdf", "pdf-to-jpg", "ocr-pdf", "compress-pdf"],
  }),
  tool({
    slug: "png-to-pdf",
    aliases: ["pngtopdf", "png-pdf"],
    name: "PNG to PDF",
    category: "Convert to PDF",
    icon: "image",
    title: "PNG to PDF[[ Free]] – Convert Images to PDF | OnePDF",
    description:
      "Convert PNG images to PDF[[ for free]], transparency and all. Combine several into one document. Runs in your browser with no upload.",
    h1: "Convert PNG to PDF",
    lead: "Make a PDF from screenshots, diagrams and other PNG images: one page each, pixel for pixel.",
    about: [
      "PNG images go into the PDF pixel for pixel: nothing is recompressed, so screenshots and diagrams stay exactly as sharp as they were, and transparent areas stay transparent on the page.",
      "Choose several images, PNG and JPG together, and each becomes a page of its own size in one document. If the result is larger than you need, Compress PDF can shrink it afterwards.",
    ],
    input: "images",
    target: null,
    cta: "Choose pictures",
    steps: [
      { title: "Choose your images", body: "Select one or more PNG (or JPG) files." },
      { title: "They become a PDF", body: "Every image is a page of its own size." },
      { title: "Save it", body: "Press Save to keep the PDF." },
    ],
    features: [
      { title: "Lossless", body: "PNG pixels are embedded as they are, with no recompression." },
      { title: "Transparency kept", body: "See-through areas stay see-through on the page." },
      { title: "Screenshots to documents", body: "Turn a set of screenshots into one PDF to send or print." },
    ],
    faq: [
      { q: "Is image quality reduced?", a: "No. PNG images are embedded without recompression. Use Compress afterwards if you want a smaller file." },
      { q: "Can I mix PNG and JPG?", a: "Yes. Choose both kinds together and each becomes a page." },
      { q: "Are my images uploaded?", a: uploadAnswer },
    ],
    related: ["jpg-to-pdf", "pdf-to-png", "merge-pdf", "compress-pdf"],
  }),
  tool({
    slug: "text-to-pdf",
    aliases: ["txt-to-pdf", "markdown-to-pdf", "md-to-pdf", "texttopdf"],
    name: "Text to PDF",
    category: "Convert to PDF",
    icon: "text",
    title: "Text to PDF[[ Free]] – TXT & Markdown to PDF | OnePDF",
    description:
      "Convert a .txt or Markdown file to PDF[[ for free]]. Markdown headings, bold, italics and lists are set as they should be. No upload.",
    h1: "Convert Text or Markdown to PDF",
    lead: "Turn a plain text or Markdown file into a clean, paginated PDF.",
    about: [
      "A .txt file keeps its lines as they are, set on clean pages with even margins that break where they should. A Markdown file is typeset: headings become headings, emphasis becomes bold and italic, and lists become lists, instead of showing the symbols you typed.",
      "Every paragraph of the PDF is real text, so it can still be searched and copied, and retyped or restyled afterwards with Edit PDF.",
    ],
    input: "text",
    target: null,
    cta: "Choose a text file",
    steps: [
      { title: "Choose your file", body: "A .txt, .md or .markdown file." },
      { title: "It becomes a PDF", body: "Markdown headings, emphasis and lists are laid out; plain text keeps its lines." },
      { title: "Save it", body: "Press Save to keep the PDF." },
    ],
    features: [
      { title: "Markdown formatting", body: "Headings, bold, italic and lists are typeset, not shown as symbols." },
      { title: "Pages that flow", body: "Long files break across pages with even margins." },
      { title: "Editable afterwards", body: "Every paragraph of the PDF can then be retyped or restyled with Edit PDF." },
    ],
    faq: [
      { q: "Does it support Markdown?", a: "Yes. Headings, bold, italic and lists in .md and .markdown files are typeset." },
      { q: "Is my file uploaded?", a: uploadAnswer },
    ],
    related: ["pdf-to-text", "word-to-pdf", "edit-pdf", "merge-pdf"],
  }),

  // -------------------------------------------------------------------- edit & sign
  tool({
    slug: "create-pdf",
    aliases: ["pdf-maker", "make-pdf", "write-pdf", "new-pdf", "blank-pdf", "pdf-creator", "create-a-pdf"],
    name: "Create PDF",
    category: "Edit & sign",
    icon: "filePlus",
    title: "Create PDF Online[[ Free]] – Write a New PDF | OnePDF",
    description:
      "Write a new PDF from scratch in your browser[[, free]]: headings, lists, tables, links and pictures on A4 or Letter pages. Or start with blank pages.",
    h1: "Create a PDF from scratch",
    lead: "Write a document and make it a PDF, or start with blank pages and put anything on them.",
    about: [
      "Not every PDF starts as another file. Write one here as you would in a word processor: headings, bold and colours, lists, tables, links and pictures, on A4, Letter, Legal or A5 paper, upright or sideways, with the margins you choose. Press Create PDF and the pages are set in your browser.",
      "The PDF opens in the editor, where every other tool works on it, and what you wrote can also be downloaded as a Word document to keep editing later. Or start with blank pages and place text, pictures, shapes and signatures wherever you like. Your draft is kept in this browser as you write, so a reload does not lose it.",
    ],
    input: "text",
    target: null,
    start: "write",
    cta: "Start writing",
    steps: [
      { title: "Write", body: "Type your document: headings, bold and colours, lists, tables, links and pictures, on the paper size you choose." },
      { title: "Create the PDF", body: "Press Create PDF. The pages are set and the PDF opens in the editor, where every other tool works on it." },
      { title: "Save it", body: "Save the PDF, or download what you wrote as a Word document to keep editing it later." },
    ],
    features: [
      { title: "A real document, not a picture", body: "The text in the PDF is real text: it can be searched, copied and edited again." },
      { title: "Paper and margins", body: "A4, Letter, Legal or A5, upright or sideways, with the margins you want." },
      { title: "Blank pages too", body: "Start with as many empty pages as you need, then add text, pictures, shapes and signatures with the editor's tools." },
      { title: "Also as Word", body: "What you write can be downloaded as a .docx, to open in Word, Google Docs or LibreOffice." },
    ],
    faq: [
      { q: "Can I make a PDF without Word?", a: "Yes. Write it here and press Create PDF: OnePDF sets the pages in your browser. Nothing else is needed." },
      { q: "Can I add pictures and tables?", a: "Yes. Insert a picture from your device, or a table with as many rows and columns as you need. Both are kept in the PDF." },
      { q: "Can I start with a blank PDF?", a: "Yes. Choose Blank pages, how many and what size, and the empty PDF opens in the editor for you to add text, images, shapes or a signature." },
      { q: "Is what I write uploaded?", a: uploadAnswer },
    ],
    related: ["edit-pdf", "add-text-to-pdf", "word-to-pdf", "sign-pdf"],
  }),
  tool({
    slug: "edit-pdf",
    aliases: ["editpdf", "pdf-editor", "edit", "edit-pdf-online", "pdf-edit"],
    name: "Edit PDF",
    category: "Edit & sign",
    icon: "pen",
    title: "Edit PDF Online[[ Free]] – Change Text in Any PDF | OnePDF",
    description:
      "Edit the text of any PDF in your browser[[, free]]. Retype words in the document's own fonts, move paragraphs, add text and images. No upload.",
    h1: "Edit PDF text online",
    lead: "Click any paragraph and retype it.",
    about: [
      "Many PDF editors only let you add text on top of a page, or cover the old words with a white box and type over them. OnePDF changes the words themselves: click a paragraph and retype it in the font the document already uses, with its weight, slant, letter spacing and underline, so the edit does not show. Drag a paragraph to move it.",
      "Font, size, colour, bold, italic, alignment, line spacing and letter spacing can be changed for any stretch of text, and characters the document's font lacks, such as a currency sign or another script, are drawn with a font that has them, embedded for you. Scanned pages become editable after OCR. The PDF is edited on your device.",
    ],
    input: "pdf",
    target: { kind: "tool", tool: "select" },
    cta: "Choose a PDF to edit",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it anywhere on this page." },
      { title: "Click and type", body: "Click a paragraph to retype it; drag it to move it. Change font, size, colour and alignment in the side panel." },
      { title: "Save", body: "Save writes your changes back to the file on your device." },
    ],
    features: [
      { title: "In the document's own fonts", body: "Retyped text is set in the font the PDF already uses, with its weight, slant, letter spacing and underline, so the edit does not show." },
      { title: "Everything a word processor has", body: "Font, size, bold, italic, underline, colour, alignment, line spacing, letter spacing and case, for any stretch of text." },
      { title: "Any language", body: "Type naira signs, Yoruba accents, Arabic or Hindi: a font with those characters is found and embedded for you." },
      { title: "Edit scanned documents", body: "Run OCR on a scan and its words become editable text on the page." },
    ],
    faq: [
      { q: "Can I edit the existing text in a PDF, not just add new text?", a: "Yes. Click any paragraph to retype it where it sits, and drag it to move it." },
      { q: "Will my edits match the rest of the document?", a: "Yes. New words are set in the document's own embedded font, with its size, weight, colour and spacing." },
      { q: "Can I edit a scanned PDF?", a: "Yes. Run OCR from the tools list; the recognised words can then be edited like any other text." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
      { q: "Do I need an account?", a: "No. Open a file and start editing: no tool needs an account. Sign in with a TensorActivity account if you want your files kept for you, on every device you sign in to." },
    ],
    related: ["add-text-to-pdf", "annotate-pdf", "sign-pdf", "ocr-pdf"],
  }),
  tool({
    slug: "add-text-to-pdf",
    aliases: ["add-text", "type-on-pdf", "write-on-pdf", "add-text-pdf"],
    name: "Add text to PDF",
    category: "Edit & sign",
    icon: "text",
    title: "Add Text to PDF[[ Free]] – Type Anywhere on a Page | OnePDF",
    description:
      "Type on a PDF[[ for free]]: add text anywhere on a page in any font, size and colour, then save. Works in your browser; nothing is uploaded.",
    h1: "Add text to a PDF",
    lead: "Type new words anywhere on a page: fill in a gap, label a drawing, add a note to a form.",
    about: [
      "Sometimes you need to write on a PDF rather than change it: fill a gap in a form that has no fields, label a drawing, add a date or a note. Type your words in the side panel, drag a box on the page where they should go, and choose the font, size and colour.",
      "The words are added as real text, so they can be searched and copied, and you can click them later to retype, restyle or move them. It works on scanned pages too, where the text sits on top of the scan.",
    ],
    input: "pdf",
    target: { kind: "tool", tool: "text" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it on this page." },
      { title: "Type your words", body: "Type them in the side panel, then drag a box on the page where they should go." },
      { title: "Save", body: "Save writes the text into the PDF." },
    ],
    features: [
      { title: "Real text, not a picture", body: "Added words can be searched, copied and edited later." },
      { title: "Your choice of style", body: "Pick the font, size and colour, and restyle it any time." },
      { title: "Any character", body: "Currency signs, accents and other scripts are drawn with a font that has them." },
    ],
    faq: [
      { q: "Can I change the text after adding it?", a: "Yes. Click it to retype or restyle it, or drag it somewhere else." },
      { q: "Can I type on a scanned document?", a: "Yes. Added text sits on top of the scan like on any other page." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["edit-pdf", "fill-pdf-form", "sign-pdf", "add-image-to-pdf"],
  }),
  tool({
    slug: "annotate-pdf",
    aliases: ["highlight-pdf", "annotate", "comment-on-pdf", "markup-pdf", "draw-on-pdf"],
    name: "Annotate PDF",
    category: "Edit & sign",
    icon: "highlight",
    title: "Annotate PDF[[ Free]] – Highlight, Comment & Draw | OnePDF",
    description:
      "Highlight, underline and comment on a PDF[[ for free]]. Add notes, shapes, arrows, stamps and drawings that every PDF reader shows. No upload.",
    h1: "Highlight and comment on a PDF",
    lead: "Mark up a PDF the way you would on paper: highlights, notes, arrows and stamps, as standard annotations any reader shows.",
    about: [
      "Highlights, underlines, strike-throughs, notes, text boxes, shapes, arrows, freehand ink and stamps such as APPROVED, PAID and DRAFT are saved as standard PDF annotations. They show in Adobe Reader, browsers, Preview and every other PDF reader, kept apart from the page's own content.",
      "The All comments page lists every comment and mark in the file, so a reviewed document can be worked through one note at a time.",
    ],
    input: "pdf",
    target: { kind: "tool", tool: "highlight" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it here." },
      { title: "Mark it up", body: "Drag across words to highlight them, or choose a note, shape, arrow or pen." },
      { title: "Save", body: "Your marks are saved as standard annotations." },
    ],
    features: [
      { title: "Text marks", body: "Highlight, underline, strike through or squiggle words, in any colour." },
      { title: "Notes and text boxes", body: "Pin a comment to a spot, or write in a box on the page." },
      { title: "Shapes, arrows and ink", body: "Boxes, circles, lines, arrows, polygons and freehand drawing." },
      { title: "Stamps", body: "APPROVED, PAID, DRAFT and more, sized to the box you draw." },
    ],
    faq: [
      { q: "Will others see my highlights and comments?", a: "Yes. They are standard PDF annotations, shown by Adobe Reader, browsers, Preview and every other reader." },
      { q: "Can I see all comments in one place?", a: "Yes. The All comments page lists every comment and mark in the file." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["edit-pdf", "add-text-to-pdf", "redact-pdf", "sign-pdf"],
  }),
  tool({
    slug: "add-image-to-pdf",
    aliases: ["insert-image-into-pdf", "add-picture-to-pdf", "add-logo-to-pdf", "add-image"],
    name: "Add image to PDF",
    category: "Edit & sign",
    icon: "image",
    title: "Add Image to PDF[[ Free]] – Insert JPG or PNG | OnePDF",
    description:
      "Insert a picture into a PDF[[ for free]]: a logo, a photo or a signature image, placed and sized where you draw it. No upload needed.",
    h1: "Add an image to a PDF",
    lead: "Put a logo, a photo or a scanned signature onto any page, at the size and place you choose.",
    about: [
      "Put a logo on a letterhead, a photo in a report or a scanned signature on a contract. Choose a JPG or PNG, drag a box on the page, and the picture fits it without being stretched; a transparent PNG sits on the page with no white square around it.",
      "Pictures you add can still be moved, resized and deleted afterwards. For the same picture on every page, faint and at an angle, use Watermark PDF instead.",
    ],
    input: "pdf",
    target: { kind: "tool", tool: "image" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it on this page." },
      { title: "Place the picture", body: "Choose a JPG or PNG in the side panel and drag a box on the page." },
      { title: "Save", body: "The picture is saved into the PDF." },
    ],
    features: [
      { title: "Keeps its proportions", body: "The picture fits the box you draw without being stretched." },
      { title: "Transparent PNGs", body: "Logos and signatures with see-through backgrounds sit cleanly on the page." },
      { title: "Move and resize later", body: "Pictures you add can be moved, resized and deleted afterwards." },
    ],
    faq: [
      { q: "Which image formats can I add?", a: "JPG and PNG, including PNGs with transparency." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["watermark-pdf", "sign-pdf", "edit-pdf", "jpg-to-pdf"],
  }),
  tool({
    slug: "fill-pdf-form",
    aliases: ["fill-pdf", "pdf-form-filler", "fill-form", "fill-in-pdf"],
    name: "Fill PDF form",
    category: "Edit & sign",
    icon: "form",
    title: "Fill PDF Forms Online[[ Free]] – Type Into Any Form | OnePDF",
    description:
      "Fill in PDF forms[[ for free]]: type into text fields, tick boxes and choose options, then save or flatten the form. Nothing is uploaded.",
    h1: "Fill in a PDF form",
    lead: "Type into a form's own fields, tick its boxes and pick its options.",
    about: [
      "Many PDF forms have fields built in: text boxes, checkboxes, radio buttons and drop-down lists. OnePDF lists every field in the side panel, so a long form can be filled from top to bottom without hunting for the next box, and saves the answers in the form's own fields.",
      "When you are done, flatten the form to make the answers part of the page, so nobody can change them. A form that is only a printed page with lines on it can be filled with Add text, and signed with Sign PDF.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "forms" },
    cta: "Choose a form",
    steps: [
      { title: "Open your form", body: "Pick the PDF form or drop it here." },
      { title: "Fill the fields", body: "Each field is listed in the side panel: type, tick or choose." },
      { title: "Save or flatten", body: "Save the filled form, or flatten it into the page for sending." },
    ],
    features: [
      { title: "The form's own fields", body: "Text fields, checkboxes, radio buttons and drop-down lists are filled as the form defines them." },
      { title: "No fields? Type anyway", body: "For a form that is only a printed page, use Add text to type on the lines." },
      { title: "Flatten when done", body: "Make the answers part of the page so nobody can change them." },
    ],
    faq: [
      { q: "What if my PDF form has no fillable fields?", a: "Use Add text to type anywhere on the page, and Sign to add your signature." },
      { q: "Can I sign the form too?", a: "Yes. Draw your signature, place a signature image, or sign with a certificate from the Sign page." },
      { q: "Is my form uploaded?", a: uploadAnswer },
    ],
    related: ["sign-pdf", "add-text-to-pdf", "edit-pdf", "protect-pdf"],
  }),
  tool({
    slug: "sign-pdf",
    aliases: ["sign", "signpdf", "esign-pdf", "sign-pdf-online", "digital-signature-pdf"],
    name: "Sign PDF",
    category: "Edit & sign",
    icon: "pen",
    title: "Sign PDF[[ Free]] – Draw or Digitally Sign a PDF | OnePDF",
    description:
      "Sign a PDF[[ for free]]: draw your signature, add a signature image, or sign and certify with a digital certificate. Private, with no upload.",
    h1: "Sign a PDF",
    lead: "Draw your signature on the page, or sign with a certificate so anyone can check the document has not changed since.",
    about: [
      "There are two ways to sign a PDF. A drawn signature is a picture of your handwriting on the page: draw it, or place an image of it. A digital signature is cryptographic: it records who signed, with a certificate, and PDF readers can check that nothing has changed since.",
      "Use a certificate issued to you, or create a self-signed one on the Sign page. Your certificate and its password are used on your device and are never uploaded, signed in or not.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "sign" },
    cta: "Choose a PDF to sign",
    steps: [
      { title: "Open your PDF", body: "Pick the document or drop it on this page." },
      { title: "Sign it", body: "Draw with the pen, place a picture of your signature, or choose a certificate." },
      { title: "Save", body: "Save the signed PDF to your device." },
    ],
    features: [
      { title: "Draw it", body: "Sign with your mouse, trackpad or finger, in any colour." },
      { title: "Digital signatures", body: "Sign or certify with your own .p12 or .pfx certificate, or make a new one here." },
      { title: "Check signatures", body: "See whether the signatures already on a document are intact, and who signed it." },
    ],
    faq: [
      { q: "What is the difference between drawing and a digital signature?", a: "A drawn signature is a picture of your handwriting on the page. A digital signature is cryptographic: PDF readers can check who signed and whether anything changed afterwards." },
      { q: "Do I need a certificate to sign?", a: "Only for a digital signature. You can use one issued to you, or create a self-signed one on the Sign page. Drawing a signature needs nothing." },
      { q: "Is my PDF or certificate uploaded?", a: `${uploadAnswer} Your certificate and its password are never uploaded, signed in or not.` },
    ],
    related: ["fill-pdf-form", "protect-pdf", "add-image-to-pdf", "edit-pdf"],
  }),
  tool({
    slug: "redact-pdf",
    aliases: ["redact", "black-out-pdf", "pdf-redaction", "remove-text-from-pdf"],
    name: "Redact PDF",
    category: "Edit & sign",
    icon: "eraser",
    title: "Redact PDF[[ Free]] – Permanently Remove Text | OnePDF",
    description:
      "Redact a PDF[[ for free]]: black out text and images and remove what is underneath for good, so it cannot be copied or searched. No upload.",
    h1: "Redact a PDF",
    lead: "Black out names, numbers and pictures.",
    about: [
      "A black box drawn over text hides it on screen, but the words are usually still in the file, where anyone can select, copy or search for them. Real redaction removes them. OnePDF deletes the text and pictures under each box from the page, then rebuilds the file so no earlier revision still holds them.",
      "Every marked area is listed before you apply, so you can review them and take any off. Redaction happens on your device; for the strictest privacy, redact signed out, so the unredacted original is never saved to an account.",
    ],
    input: "pdf",
    target: { kind: "tool", tool: "redact" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it on this page." },
      { title: "Mark what to remove", body: "Drag boxes over the text and pictures to redact." },
      { title: "Apply and save", body: "Apply removes the content and rewrites the file so no copy of it remains." },
    ],
    features: [
      { title: "Really removed", body: "The words under a redaction are deleted from the page, so they cannot be selected, copied or searched." },
      { title: "No hidden copy", body: "The file is rewritten after redacting, so the original text is not kept in an earlier revision." },
      { title: "Review before applying", body: "Every marked area is listed; remove any before you apply." },
    ],
    faq: [
      { q: "Is redacted text really gone?", a: "Yes. The text and pictures under each box are deleted from the page, and the file is rebuilt so no earlier revision still holds them." },
      { q: "Can I undo a redaction?", a: "Before you apply it, yes. Marks can be removed from the list. After applying and saving, the content is gone for good." },
      { q: "Is my PDF uploaded?", a: `${uploadAnswer} That matters most for a document you are redacting: signed in, the file is saved to your account as you open it, unredacted, and replaced by the redacted file when you save. To keep the original out of your account, redact it signed out, or choose "Keep on this device only" for it.` },
    ],
    related: ["protect-pdf", "annotate-pdf", "edit-pdf", "compress-pdf"],
  }),
  tool({
    slug: "watermark-pdf",
    aliases: ["watermark", "add-watermark-to-pdf", "pdf-watermark"],
    name: "Watermark PDF",
    category: "Edit & sign",
    icon: "stamp",
    title: "Add Watermark to PDF[[ Free]] – Text or Logo | OnePDF",
    description:
      "Watermark a PDF[[ for free]]: put CONFIDENTIAL, DRAFT or your logo across every page, at the angle and opacity you choose. No upload.",
    h1: "Add a watermark to a PDF",
    lead: "Stamp words or a logo across the pages: faint, at an angle, on every page or the ones you choose.",
    about: [
      "Mark a document CONFIDENTIAL or DRAFT, or put your logo on every page. Type the words or choose a PNG or JPG, then set the size, colour, angle and opacity: diagonal and faint, or straight and bold.",
      "Apply it to every page or to a range of pages. A watermark added with OnePDF can be taken off again with OnePDF, before or after saving.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "watermark" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it here." },
      { title: "Set the watermark", body: "Type the words or choose a picture, then set its size, colour, angle and opacity." },
      { title: "Apply and save", body: "The watermark is added to the pages; save to keep it." },
    ],
    features: [
      { title: "Text or picture", body: "Words like CONFIDENTIAL or DRAFT, or your logo as a PNG or JPG." },
      { title: "Your angle and opacity", body: "Diagonal, straight or anything between, as faint or as strong as you like." },
      { title: "Every page or some", body: "Watermark the whole document or a range of pages." },
    ],
    faq: [
      { q: "Can I use my logo as a watermark?", a: "Yes. Choose a PNG or JPG; transparent PNGs work best." },
      { q: "Can I remove a watermark later?", a: "A watermark added here can be removed again with OnePDF before or after saving." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["add-page-numbers-to-pdf", "protect-pdf", "add-image-to-pdf", "sign-pdf"],
  }),
  tool({
    slug: "add-page-numbers-to-pdf",
    aliases: ["page-numbers", "add-page-numbers", "number-pdf-pages", "pdf-page-numbers"],
    name: "Add page numbers",
    category: "Edit & sign",
    icon: "hash",
    title: "Add Page Numbers to PDF[[ Free]] – Number Pages | OnePDF",
    description:
      "Number the pages of a PDF[[ for free]]: choose where, the starting number and a prefix like “Page”. Headers and footers too. No upload.",
    h1: "Add page numbers to a PDF",
    lead: "Number every page: bottom centre, top right or wherever you like, starting from any number.",
    about: [
      "Number the pages at the top or bottom, on the left, in the centre or on the right, starting from any number, padded like 001 if you want, with a word such as “Page” before the number.",
      "Choose which pages to number, so a cover can stay blank, and add a header or footer line to every page at the same time. Numbering after merging gives one sequence across what were separate files.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "pageNumbers" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it on this page." },
      { title: "Choose the style", body: "Position, first number, prefix and size, or a header and footer line." },
      { title: "Apply and save", body: "The numbers are added; save to keep them." },
    ],
    features: [
      { title: "Six positions", body: "Top or bottom; left, centre or right." },
      { title: "Your own format", body: "Start at any number, pad to 001, and add words like “Page” before it." },
      { title: "Headers and footers", body: "Add a line of text at the top or bottom of every page as well." },
    ],
    faq: [
      { q: "Can I start numbering from a number other than 1?", a: "Yes. Set the first number, and choose which pages to number." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["watermark-pdf", "merge-pdf", "organize-pdf", "edit-pdf"],
  }),

  // --------------------------------------------------------------------- organize
  tool({
    slug: "merge-pdf",
    aliases: ["merge", "mergepdf", "combine-pdf", "join-pdf", "combine-pdf-files", "merge-pdf-files"],
    name: "Merge PDF",
    category: "Organize",
    icon: "merge",
    title: "Merge PDF Files[[ Free]] – Combine PDFs in Seconds | OnePDF",
    description:
      "Merge PDF files into one[[ for free]]. Put them in any order and combine in seconds, in your browser, so your files are never uploaded.",
    h1: "Merge PDF files",
    lead: "Combine several PDFs into one document, in the order you choose.",
    about: [
      "Merging happens on your computer, so there is no upload to wait for and no limit on how many files you combine beyond your device's memory. Choose the PDFs together: the first opens, and the rest wait in the Merge list, where you can put them in order before pressing Merge.",
      "The first file is kept exactly as it was and the others' pages are added after it, whatever their page sizes. Before saving you can still reorder, rotate or delete pages of the merged document, number its pages or compress it.",
    ],
    input: "pdfs",
    target: { kind: "panel", name: "merge" },
    cta: "Choose PDF files",
    steps: [
      { title: "Choose your PDFs", body: "Select two or more files at once, or drop them on this page." },
      { title: "Put them in order", body: "The first opens; the rest wait in the Merge list, where you can reorder them." },
      { title: "Merge and save", body: "Press Merge, then Save the combined PDF." },
    ],
    features: [
      { title: "Any number of files", body: "Merge as many PDFs as you like, whatever their page sizes." },
      { title: "The first file untouched", body: "The first PDF is kept exactly as it was, and every other file's pages are added after it." },
      { title: "Edit the result", body: "Reorder, delete or rotate pages of the merged PDF before you save." },
    ],
    faq: [
      { q: "Is there a limit on how many PDFs I can merge?", a: "No fixed limit, only your device's memory. Merging happens on your computer, not a server." },
      { q: "Can I change the order?", a: "Yes. Move files up and down in the Merge list before merging, and pages in the Pages panel afterwards." },
      { q: "Are my files uploaded?", a: uploadAnswer },
    ],
    related: ["split-pdf", "organize-pdf", "compress-pdf", "jpg-to-pdf"],
  }),
  tool({
    slug: "split-pdf",
    aliases: ["split", "splitpdf", "separate-pdf", "split-pdf-pages", "cut-pdf"],
    name: "Split PDF",
    category: "Organize",
    icon: "split",
    title: "Split PDF[[ Free]] – Separate Pages Into New Files | OnePDF",
    description:
      "Split a PDF into separate files[[ for free]]: every page on its own, or ranges like 1-3, 4-9. Runs in your browser with no upload.",
    h1: "Split a PDF",
    lead: "Break a PDF into smaller files: one per page, or the page ranges you type.",
    about: [
      "Split a long PDF into one file per page, or into the ranges you type, such as 1-3, 5, 8-10. Each part is saved as its own PDF into a folder you choose, named in order, and the original is not changed.",
      "It is the quickest way to send one chapter, to separate scanned documents that were fed through together, or to pull out the pages someone needs to sign.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "split" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it on this page." },
      { title: "Choose how to split", body: "Every page as its own file, or ranges such as 1-3, 5, 8-10." },
      { title: "Save the files", body: "Choose a folder and each part is saved as its own PDF." },
    ],
    features: [
      { title: "By page or by range", body: "One file per page, or exactly the ranges you type." },
      { title: "Straight to a folder", body: "All the parts go into a folder you choose, named in order." },
      { title: "Original untouched", body: "Splitting writes new files; your PDF is not changed." },
    ],
    faq: [
      { q: "How do I extract just a few pages?", a: "Type a range like 2-4 and save it, or use Extract pages." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["extract-pdf-pages", "merge-pdf", "delete-pdf-pages", "organize-pdf"],
  }),
  tool({
    slug: "compress-pdf",
    aliases: ["compress", "compresspdf", "reduce-pdf-size", "shrink-pdf", "pdf-compressor", "make-pdf-smaller"],
    name: "Compress PDF",
    category: "Organize",
    icon: "compress",
    title: "Compress PDF[[ Free]] – Reduce PDF File Size | OnePDF",
    description:
      "Compress a PDF[[ for free]] and make it small enough to email. Three levels, text stays sharp. Nothing is uploaded; it runs on your device.",
    h1: "Compress a PDF",
    lead: "Make a PDF smaller for email and the web, choosing how hard pictures are squeezed while text stays sharp.",
    about: [
      "Most of a large PDF's size is usually its pictures: scans, photos, and images pasted in at full camera resolution. OnePDF scales those down and recompresses them, trims embedded fonts to the letters the document uses, and drops repeated pictures and unused objects. Text and vector drawings are never touched, so they stay sharp at every level.",
      "Light keeps pictures at full size, Balanced shrinks them, and Smallest makes a file for email and the web. You see how much smaller it got before saving, and if a level would not make the file smaller, it is left exactly as it was.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "compress" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it on this page. Its current size is shown." },
      { title: "Choose a level", body: "Light keeps pictures full size; Balanced shrinks them; Smallest is for email." },
      { title: "Compress and save", body: "See how much smaller it got, then download or save it." },
    ],
    features: [
      { title: "Text stays sharp", body: "Only pictures are scaled down and recompressed; text and drawings are untouched." },
      { title: "Fonts trimmed", body: "Embedded fonts are cut down to the letters the document uses." },
      { title: "Duplicates dropped", body: "Repeated pictures and unused objects are removed from the file." },
    ],
    faq: [
      { q: "Will compressing lower the quality?", a: "Text and vector drawings keep full quality at every level. Pictures are scaled and recompressed more at Balanced and Smallest." },
      { q: "What if the file doesn't get smaller?", a: "If a level would not make it smaller, the file is left exactly as it was, and you can try a stronger level." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["merge-pdf", "pdf-to-jpg", "split-pdf", "protect-pdf"],
  }),
  tool({
    slug: "rotate-pdf",
    aliases: ["rotate", "rotatepdf", "rotate-pdf-pages", "turn-pdf"],
    name: "Rotate PDF",
    category: "Organize",
    icon: "rotate",
    title: "Rotate PDF Pages[[ Free]] – Turn Pages & Save | OnePDF",
    description:
      "Rotate PDF pages[[ for free]]: turn one page or the whole document by 90° and save it that way. Works in your browser; no upload.",
    h1: "Rotate PDF pages",
    lead: "Turn sideways or upside-down pages the right way round: one page at a time or all at once, and save them that way.",
    about: [
      "Scanned pages often come out sideways or upside down. Turn them in the Pages panel, one page at a time, and the rotation is written into the file, so each page is the right way round in every reader, not only on your screen.",
      "Undo works on rotations too. The same panel reorders, copies and deletes pages, so a scan can be put right in one go.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "pages" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it on this page." },
      { title: "Turn the pages", body: "In the Pages panel, rotate the page on screen left or right." },
      { title: "Save", body: "The pages stay turned wherever the PDF is opened." },
    ],
    features: [
      { title: "Saved in the file", body: "The rotation is written into the PDF, not just your view of it." },
      { title: "Page by page", body: "Turn only the pages that need it." },
      { title: "Undo", body: "Changed your mind? Undo works on rotations too." },
    ],
    faq: [
      { q: "Will the rotation stay when I send the PDF?", a: "Yes. It is saved in the file, so every reader shows the page turned." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["organize-pdf", "delete-pdf-pages", "merge-pdf", "edit-pdf"],
  }),
  tool({
    slug: "delete-pdf-pages",
    aliases: ["delete-pages", "remove-pages-from-pdf", "remove-pdf-pages", "delete-page-from-pdf"],
    name: "Delete PDF pages",
    category: "Organize",
    icon: "trash",
    title: "Delete PDF Pages[[ Free]] – Remove Pages From a PDF | OnePDF",
    description:
      "Delete pages from a PDF[[ for free]]: remove blank, extra or private pages and save the rest. Runs in your browser; nothing is uploaded.",
    h1: "Delete pages from a PDF",
    lead: "Remove the pages you do not need and keep the rest.",
    about: [
      "Remove blank pages from a scan, the cover sheet someone added, or pages with details you do not want to send. Step through the document and delete pages in the Pages panel; Undo brings back the wrong one until you save.",
      "To keep only a few pages of a long document, Extract pages is quicker: type the ranges you want and save them as a new file.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "pages" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it on this page." },
      { title: "Delete pages", body: "Go to a page and delete it in the Pages panel." },
      { title: "Save", body: "Save the PDF without those pages." },
    ],
    features: [
      { title: "Page by page", body: "Step through the document and delete exactly the pages you choose." },
      { title: "Undo", body: "Deleted the wrong page? Undo brings it back." },
      { title: "Or keep only some", body: "To keep just a few pages instead, use Extract pages." },
    ],
    faq: [
      { q: "Can I get a deleted page back?", a: "Yes, with Undo, until you save. After saving, open the original file again." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["extract-pdf-pages", "organize-pdf", "split-pdf", "rotate-pdf"],
  }),
  tool({
    slug: "organize-pdf",
    aliases: ["organize", "rearrange-pdf", "reorder-pdf-pages", "organise-pdf", "sort-pdf-pages"],
    name: "Organize PDF",
    category: "Organize",
    icon: "pages",
    title: "Organize PDF Pages[[ Free]] – Reorder, Add & Copy | OnePDF",
    description:
      "Organize a PDF[[ for free]]: reorder pages, add blank ones, duplicate, rotate and delete them, then save. In your browser, with no upload.",
    h1: "Organize the pages of a PDF",
    lead: "Put pages in the right order, add blank pages, copy, turn and delete them: all in one place.",
    about: [
      "The Pages panel is where a PDF is put in order: move a page earlier or later, insert blank pages, duplicate a page, rotate it or delete it, with undo for every step.",
      "To bring in pages from other PDFs, merge them first, then arrange all the pages here. The result is saved as one PDF on your device.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "pages" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it on this page." },
      { title: "Rearrange", body: "Move the page on screen earlier or later, copy it, add a blank page, rotate or delete." },
      { title: "Save", body: "Save the reorganised PDF." },
    ],
    features: [
      { title: "Reorder", body: "Move any page earlier or later in the document." },
      { title: "Add and duplicate", body: "Insert blank pages and copy existing ones." },
      { title: "All page tools together", body: "Rotate and delete from the same panel, with undo for every step." },
    ],
    faq: [
      { q: "Can I combine pages from other PDFs?", a: "Yes. Use Merge PDF to add other files, then reorder their pages here." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["merge-pdf", "rotate-pdf", "delete-pdf-pages", "split-pdf"],
  }),
  tool({
    slug: "extract-pdf-pages",
    aliases: ["extract-pages", "extract-pages-from-pdf", "save-pdf-pages"],
    name: "Extract PDF pages",
    category: "Organize",
    icon: "split",
    title: "Extract PDF Pages[[ Free]] – Keep the Pages You Need | OnePDF",
    description:
      "Extract pages from a PDF into a new file[[ for free]]: type ranges like 2-5, 9 and save just those. Private: nothing is uploaded.",
    h1: "Extract pages from a PDF",
    lead: "Save just the pages you need as a new PDF, leaving the original as it is.",
    about: [
      "Type the pages you need, as single pages and ranges such as 2-5, 9, and they are saved as a new PDF. Several ranges become several files in one go, and the original keeps all its pages.",
      "Extract and Split are the same tool: Split can also save every page as its own file.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "split" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it on this page." },
      { title: "Type the pages", body: "Enter ranges such as 2-5, 9 in the Split panel." },
      { title: "Save the new PDF", body: "The pages you chose are saved as their own file." },
    ],
    features: [
      { title: "Exact ranges", body: "Single pages and ranges, in any combination." },
      { title: "Original unchanged", body: "A new file is written; your PDF keeps all its pages." },
      { title: "Several at once", body: "Several ranges become several files in one go." },
    ],
    faq: [
      { q: "What is the difference between Extract and Split?", a: "They are the same tool: Extract saves the ranges you type, Split can also save every page as its own file." },
      { q: "Is my PDF uploaded?", a: uploadAnswer },
    ],
    related: ["split-pdf", "delete-pdf-pages", "merge-pdf", "organize-pdf"],
  }),

  // ------------------------------------------------------------- security & scans
  tool({
    slug: "protect-pdf",
    aliases: ["password-protect-pdf", "encrypt-pdf", "lock-pdf", "protect", "add-password-to-pdf"],
    name: "Protect PDF",
    category: "Security & scans",
    icon: "lock",
    title: "Password Protect PDF[[ Free]] – Encrypt a PDF | OnePDF",
    description:
      "Password-protect a PDF[[ for free]]: encrypt it so it only opens with your password. Done on your device, so the file never leaves it.",
    h1: "Password-protect a PDF",
    lead: "Lock a PDF with a password, so only people you give it to can open it.",
    about: [
      "A password set here encrypts the file's contents, so the PDF cannot be opened in any reader without it. It is not a flag that a reader may choose to ignore.",
      "The password and the file stay on your device. Keep the password somewhere safe: it cannot be recovered, which is what makes it secure. To change or remove it later, open the PDF with the password and use the Password panel.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "protect" },
    cta: "Choose a PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it or drop it on this page." },
      { title: "Set a password", body: "Type it twice in the Password panel." },
      { title: "Save", body: "The saved PDF asks for the password before it opens." },
    ],
    features: [
      { title: "Encrypted, not just flagged", body: "The file's contents are encrypted with your password." },
      { title: "Change or remove it later", body: "Open it with the password to set a new one or take it off." },
      { title: "Private by design", body: "The password and the file never leave your device." },
    ],
    faq: [
      { q: "What if I forget the password?", a: "It cannot be recovered; that is what makes it secure. Keep it somewhere safe." },
      { q: "Can I remove the password later?", a: "Yes. Open the PDF with its password and remove it in the Password panel; see Unlock PDF." },
      { q: "Is my PDF or password uploaded?", a: uploadAnswer },
    ],
    related: ["unlock-pdf", "redact-pdf", "sign-pdf", "compress-pdf"],
  }),
  tool({
    slug: "unlock-pdf",
    aliases: ["unlock", "remove-pdf-password", "decrypt-pdf", "remove-password-from-pdf"],
    name: "Unlock PDF",
    category: "Security & scans",
    icon: "unlock",
    title: "Unlock PDF[[ Free]] – Remove a PDF Password | OnePDF",
    description:
      "Remove the password from a PDF you can open[[, free]]: enter it once and save a copy that opens without it. Runs in your browser; no upload.",
    h1: "Remove a password from a PDF",
    lead: "Open the PDF with its password once and save a copy without it.",
    about: [
      "Typing a password every time you open your own statement or payslip gets old. Open the PDF with its password once, remove it in the Password panel, and save a copy that opens without it. Pages, text, forms and bookmarks stay as they were.",
      "OnePDF does not break passwords: you need to know it. The password is used on your device and never sent anywhere.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "protect" },
    cta: "Choose a locked PDF",
    steps: [
      { title: "Open your PDF", body: "Pick it, then enter its password when asked." },
      { title: "Remove the password", body: "In the Password panel, remove it." },
      { title: "Save", body: "The saved copy opens without a password." },
    ],
    features: [
      { title: "For files you can open", body: "You need the password once; OnePDF does not break passwords." },
      { title: "Nothing else changes", body: "Pages, text, forms and bookmarks stay as they were." },
      { title: "On your device", body: "The password is never sent anywhere." },
    ],
    faq: [
      { q: "Can OnePDF unlock a PDF without the password?", a: "No. You need to know the password to open the file; OnePDF then saves a copy without it." },
      { q: "Is my PDF or password uploaded?", a: uploadAnswer },
    ],
    related: ["protect-pdf", "edit-pdf", "compress-pdf", "merge-pdf"],
  }),
  tool({
    slug: "ocr-pdf",
    aliases: ["ocr", "ocrpdf", "scan-to-text", "scanned-pdf-to-text", "searchable-pdf", "pdf-ocr"],
    name: "OCR PDF",
    category: "Security & scans",
    icon: "scan",
    title: "OCR PDF[[ Free]] – Make Scanned PDFs Editable | OnePDF",
    description:
      "OCR a scanned PDF[[ for free]]: recognise its words so you can search, copy and edit them. About 50 languages, run on your own device.",
    h1: "OCR a scanned PDF",
    lead: "Recognise the words on scanned pages and photos of documents.",
    about: [
      "A scanned page is a picture of text: it cannot be searched, copied or edited. OCR, optical character recognition, finds the words in the picture and adds them to the page as text. OnePDF runs PaddleOCR's recognition models in your browser, on your own device, in about 50 languages, among them English, Chinese, Japanese, French, Spanish, German and Portuguese.",
      "Once recognised, the words can be searched and copied, edited like any other text, and converted with PDF to Word, Excel or Text. Photos of documents work too: a picture opens as a PDF first.",
    ],
    input: "pdf",
    target: { kind: "panel", name: "ocr" },
    cta: "Choose a scanned PDF",
    steps: [
      { title: "Open your scan", body: "Pick the PDF, or a photo, which becomes a PDF." },
      { title: "Recognise", body: "Press Recognise; the words are read on your device, using its graphics chip where it can." },
      { title: "Edit or convert", body: "Click any word to edit it, or convert the document to Word, Excel or text." },
    ],
    features: [
      { title: "Modern recognition", body: "PaddleOCR's PP-OCRv6 models, which read English, most European languages, Chinese and Japanese." },
      { title: "Edit the scan itself", body: "Recognised words can be retyped right on the scanned page, keeping the paper behind them." },
      { title: "Private", body: "Recognition runs in your browser; the scan is never uploaded to an OCR service." },
    ],
    faq: [
      { q: "Which languages does OCR support?", a: "About 50: English, Chinese, Japanese and dozens of Latin-script languages such as French, Spanish, German and Portuguese. The models suited to your browser's languages are chosen for you. Letters with dots below them, as in Yoruba, are not recognised yet." },
      { q: "Does OCR run on a server?", a: "No. The recognition models run in your browser, on your own device: text recognition never uses a server, signed in or not." },
      { q: "Can I convert a scan to Word after OCR?", a: "Yes. Once the words are recognised, PDF to Word, Excel and text all use them." },
    ],
    related: ["edit-pdf", "pdf-to-word", "pdf-to-text", "jpg-to-pdf"],
  }),
];

export const home: HomePage = {
  kind: "home",
  slug: "",
  title: priced("OnePDF – [[Free ]]PDF Editor & Converter, No Uploads"),
  description: priced(
    "Edit, convert, merge, compress, sign and OCR PDFs[[ free]] in your browser. PDF to Word, Excel and PowerPoint and back. Files never leave your device.",
  ),
  h1: priced("[[Free ]]PDF editor and converter that works on your device"),
  lead: "Edit the text in a PDF, convert it to and from Word, Excel and PowerPoint, merge, split, compress, sign, redact and recognise scans. Everything runs in your browser, on your own computer or phone, with nothing to install and no sign-up.",
  reasons: [
    {
      title: "Your files stay with you",
      body: "OnePDF's engine runs inside your browser, so a PDF is opened, edited and saved on your own device. Signed out, nothing is uploaded to any server, which makes it safe for contracts, bank statements, medical records and anything else you would rather not hand to a website.",
    },
    {
      title: "Edit the text that is already there",
      body: "Click a paragraph to retype it in the document's own font, size and colour, or drag it somewhere else on the page. The words themselves change: not a white box pasted over the old ones.",
    },
    {
      title: "Conversions that stay editable",
      body: "PDF to Word gives real paragraphs, PDF to Excel gives real numbers in rows and columns, and PDF to PowerPoint gives text boxes you can move. Word, Excel, PowerPoint, pictures and text turn into PDFs just as easily.",
    },
    {
      title: "Scans become text",
      body: "Text recognition in about 50 languages runs on your device as well, so a scanned or photographed page becomes text you can search, copy, edit and convert.",
    },
    {
      title: "Redaction that really removes",
      body: "Redact deletes the words and pictures under each box from the file and rebuilds it, so what you blacked out cannot be copied, searched or recovered from an earlier revision.",
    },
    {
      title: "Works everywhere, adds nothing",
      body: "Any modern browser on Windows, Mac, Linux, ChromeOS, Android or iPhone. No watermark is added to your files, and once OnePDF has loaded it opens again without a connection.",
    },
  ],
};

/** Questions about OnePDF as a whole, asked first on the FAQ page. */
const generalQuestions: readonly Question[] = [
  // Asked only while the site is free: the answer is the promise.
  ...(site.free
    ? [{ q: "Is OnePDF free?", a: "Yes. Every tool on this site works in your browser with no account and no sign-up, and nothing is charged." }]
    : []),
  {
    q: "Are my files uploaded to a server?",
    a: "No. OnePDF runs inside your browser, so your files are opened, edited and converted on your own device. A copy of each file you open is kept in this browser so you can reopen it from Recent; you can remove it at any time.",
  },
  {
    q: "Can I edit the existing text in a PDF?",
    a: "Yes. Click any paragraph to retype it in the document's own font, or drag it to move it. Run OCR first to edit a scanned page.",
  },
  {
    q: "Which formats can OnePDF convert?",
    a: "PDF to Word (.docx), Excel (.xlsx), PowerPoint (.pptx), JPG, PNG, plain text and Markdown, and Word, Excel (.xlsx, .xls, .ods), PowerPoint, JPG, PNG, text and Markdown to PDF.",
  },
];

/**
 * Each tool's questions, under its name. A question every tool answers the
 * same way is about OnePDF as a whole, not the tool, so it is left to the
 * general questions rather than asked again under each name.
 */
function toolQuestions(list: readonly ToolPage[]): QuestionGroup[] {
  const answered = new Map<string, number>();
  for (const page of list) for (const item of page.faq) answered.set(item.a, (answered.get(item.a) ?? 0) + 1);
  return categories
    .flatMap((category) => list.filter((page) => page.category === category))
    .map((page) => ({ id: page.slug, heading: page.name, path: pathOf(page), items: page.faq.filter((item) => answered.get(item.a) === 1) }))
    .filter((group) => group.items.length > 0);
}

export const faq: ArticlePage = {
  kind: "article",
  slug: "faq",
  aliases: ["faqs", "questions", "frequently-asked-questions"],
  name: msg("FAQ"),
  title: "Frequently Asked Questions | OnePDF",
  description:
    "Answers about OnePDF and each of its tools: uploads and privacy, editing the text in a PDF, converting, merging, compressing, signing and OCR.",
  h1: "Frequently asked questions",
  sections: [],
  questions: [{ id: "onepdf", heading: "About OnePDF", items: generalQuestions }, ...toolQuestions(tools)],
};

/**
 * How OnePDF on the web handles files. At /privacy-policy: /privacy is the
 * phone app's policy (`appPrivacy`), which names this page by that address.
 */
export const privacy: ArticlePage = {
  kind: "article",
  slug: "privacy-policy",
  aliases: [],
  name: msg("Privacy"),
  title: "Privacy – How OnePDF Handles Your Files | OnePDF",
  description:
    "OnePDF opens, edits and converts your files inside your browser. They are not uploaded. Here is what is stored on your device, and what is not.",
  h1: "How OnePDF handles your files",
  // Changed on this date: what the browser keeps and for how long, what
  // signing out leaves, and what deleting the account deletes, each made to
  // say what the code does (TensorActivity's 08-implementation-log.md §22);
  // and that files in an account are stored, encrypted, with Backblaze (§23).
  meta: "Effective date: October 8, 2026",
  sections: [
    {
      heading: "Your files stay on your device",
      paragraphs: [
        "OnePDF runs inside your browser. When you open a file, it is read by the OnePDF engine on your own computer or phone. Editing, converting, compressing, merging, signing and text recognition all happen there.",
        "Your documents are not sent to our server or to anyone else's.",
      ],
    },
    {
      heading: "What is kept in your browser",
      paragraphs: [
        "So you can reopen them from the home screen, copies of the files you open are kept in your browser's own storage on this device, up to 24 of them. They are removed the next time you open OnePDF after closing your browser, or a day after you last opened them, whichever comes first. What you are writing in Create PDF is kept the same way, so a reload does not lose it.",
        "OnePDF can only remove them while it is open in this browser. Until then they stay in your browser's storage on this device, and nowhere else. You can remove any file from the list sooner, and clearing your browser's site data removes everything at once. To keep files longer, sign in: they are kept in your account instead.",
      ],
    },
    {
      heading: "What your browser downloads",
      paragraphs: [
        "The site downloads the OnePDF engine and, only when they are needed, fonts for characters your document uses and the text-recognition models. They come from this site and contain nothing about you or your files.",
      ],
    },
    {
      heading: "The language of the pages",
      paragraphs: [
        "The first time you open a page of OnePDF that is also written in your language, you are sent to that version. Your language is guessed from the country your internet address belongs to, looked up on our own server in a copy of [DB-IP's free country database](https://db-ip.com) (IP to Country Lite, CC BY 4.0). Your address is not sent to anyone else for this, and the guess is not stored. Choose a language in the menu at the foot of any page and that choice is kept, in a cookie, instead.",
      ],
    },
    {
      heading: "Passwords and certificates",
      paragraphs: [
        "Passwords you type to open or protect a PDF, and certificates you use to sign one, are used on your device only and are not stored or sent anywhere.",
      ],
    },
    {
      heading: "If you sign in",
      paragraphs: [
        "Signing in is optional, and no tool needs it. It uses your TensorActivity account at accounts.tensoractivity.com, which tells OnePDF your name, email address and account ID.",
        "While you are signed in, the files you open or save in OnePDF are saved to your account: uploaded to TensorActivity's server, so they are there on any device you sign in to. They count towards your account's storage, which your account page shows. You can keep any file on your device only instead, and delete any file from your account; it is then deleted from storage too.",
        "Files in your account are encrypted on TensorActivity's server, each with a key of its own, and then stored, still encrypted, with Backblaze, a storage company, in its US East region. Backblaze holds only the encrypted files and cannot open them: the keys stay on TensorActivity's server. The server uses them to open your files and send them back to you; TensorActivity does not otherwise look at them. They are not used for anything but keeping them for you.",
        "Files kept in your account are only ever shown to your account. On a shared computer, signing out removes your account's files, and what you were writing in Create PDF, from that browser; the files stay in your account. A file that had not finished saving to your account when you signed out stays in that browser, hidden, until you sign in there again and it is sent.",
        "If you delete your TensorActivity account, your files in OnePDF are deleted too, from TensorActivity's server and from Backblaze, within an hour.",
        "While you are signed in, a cookie on tensoractivity.com holds your first name, so TensorActivity's other pages can greet you, and a second cookie, which scripts on the page cannot read, keeps you signed in to OnePDF. Signing out removes both and signs you out of your TensorActivity account in this browser.",
      ],
    },
  ],
};

/** The phone app's privacy policy, which the app stores link to (appPrivacy.ts). */
export const appPrivacy: ArticlePage = {
  kind: "article",
  slug: "privacy",
  aliases: [],
  name: msg("App privacy"),
  title: "OnePDF Privacy Policy",
  description: "OnePDF Privacy Policy",
  h1: "OnePDF Privacy Policy",
  meta: appPrivacyEffective,
  sections: [],
  html: appPrivacyHtml,
};

/** A footer page with nothing written on it yet. */
const unwritten = (page: Pick<ArticlePage, "slug" | "aliases" | "name" | "title" | "description">): ArticlePage => ({
  kind: "article",
  ...page,
  h1: page.name,
  sections: [],
});

export const about: ArticlePage = {
  kind: "article",
  slug: "about",
  aliases: ["about-us"],
  name: msg("About us"),
  title: "About OnePDF – Who Makes It and Why | OnePDF",
  description:
    "OnePDF is a PDF editor that works on your own device, made by TensorActivity. Why it was built to keep your documents off other people's servers.",
  h1: "About OnePDF",
  sections: [
    {
      heading: "What OnePDF is",
      paragraphs: [
        "OnePDF is a PDF editor and converter that works on your own device. On the web it runs in your browser, here; on Android and iPhone it is an app. Both are built on the same engine.",
        "It edits the text already in a PDF, converts PDFs to and from Word, Excel and PowerPoint, merges, splits and compresses them, fills and signs forms, redacts, protects and recognises scans: [every tool](#all-tools) is listed on the home page.",
      ],
    },
    {
      heading: "Why we built it",
      paragraphs: [
        "Most PDF websites work by uploading your document to their servers. For the documents people most often need to change, that is the wrong way round: contracts, statements, IDs, medical letters. We wanted a PDF tool that does everything those sites do without anyone else holding a copy, so we built the engine to run where the file already is. [How OnePDF works](how-onepdf-works) explains how.",
      ],
    },
    {
      heading: "Who makes it",
      paragraphs: [
        "OnePDF is made by [TensorActivity](https://tensoractivity.com), which makes simple apps that keep your data yours: Oblix for collaborative notes, Veltax, a private vault, and Atlaswave, encrypted storage that is in development. A TensorActivity account is the one sign-in for those that need one. OnePDF does not: every tool works without it.",
      ],
    },
    {
      heading: "What we promise on this site",
      paragraphs: [
        "Every claim on these pages is something OnePDF does. Where a conversion rebuilds a layout rather than copying it, or leaves something out, the page says so, and the tool tells you when it happens.",
        "Questions, problems or ideas: [contact us](contact).",
      ],
    },
  ],
};

export const contact: ArticlePage = {
  kind: "article",
  slug: "contact",
  aliases: ["contact-us"],
  name: msg("Contact"),
  title: "Contact OnePDF | OnePDF",
  description:
    "How to reach the people who make OnePDF: questions about the app, your files or your account, and how to report a PDF that does not work as it should.",
  h1: "Contact us",
  sections: [
    {
      heading: "Email",
      paragraphs: [
        "Write to [privacy@tensoractivity.com](mailto:privacy@tensoractivity.com) with questions about OnePDF, about your files or your account, or about this site.",
      ],
    },
    {
      heading: "Reporting a problem",
      paragraphs: [
        "If a PDF does not open, a conversion looks wrong or a tool fails, tell us which tool you used, what you expected and what happened, and which browser and device you were on.",
        "Please do not send the document itself if it is private. Describe it, or send a copy with the private details removed: [Redact PDF](redact-pdf) does that properly.",
      ],
    },
    {
      heading: "Your account",
      paragraphs: [
        "Your TensorActivity account, including deleting it, is managed at [accounts.tensoractivity.com](https://accounts.tensoractivity.com/account/). Deleting it deletes your files in OnePDF too.",
      ],
    },
  ],
};

/** What OnePDF costs: written while the site is free, the promise every other page makes. */
export const pricing: ArticlePage = site.free
  ? {
      kind: "article",
      slug: "pricing",
      aliases: ["prices", "plans"],
      name: msg("Pricing"),
      title: "OnePDF Pricing – Every Tool Free, No Sign-Up | OnePDF",
      description:
        "OnePDF on the web is free: every tool, no account, no watermark. What signing in adds, and what the OnePDF phone app costs.",
      h1: "Pricing",
      sections: [
        {
          heading: "OnePDF on the web: free",
          paragraphs: [
            "Every tool on this site works in your browser with no account and no sign-up, adds no watermark to your files, and costs nothing.",
          ],
        },
        {
          heading: "Signing in",
          paragraphs: [
            "Signing in with a TensorActivity account is optional, and no tool needs it. It keeps the files you open in your account, so they are there on every device you sign in to. Your account page shows the storage they use.",
          ],
        },
        {
          heading: "OnePDF on your phone",
          paragraphs: [
            "The OnePDF app for Android and iPhone is free to use and shows ads. An optional subscription, bought through Google Play or the App Store, removes them.",
          ],
        },
      ],
    }
  : unwritten({
      slug: "pricing",
      aliases: ["prices", "plans"],
      name: msg("Pricing"),
      title: "Pricing | OnePDF",
      description: "What OnePDF costs.",
    });

export const enterprise: ArticlePage = {
  kind: "article",
  slug: "enterprise",
  aliases: ["business", "teams"],
  name: msg("Enterprise"),
  title: "OnePDF for Business – PDF Tools That Keep Files In-House",
  description:
    "OnePDF processes documents on each employee's own device, so files never reach an outside server. Use it as it is, host it yourself, or build on its engine.",
  h1: "OnePDF for business",
  sections: [
    {
      heading: "Documents stay inside your company",
      paragraphs: [
        "Most online PDF tools upload every document your staff open to someone else's servers. OnePDF does the work in the browser, on the employee's own computer or phone: contracts, payroll, client files and medical records are edited, converted, signed and redacted without leaving the device. Signed out, nothing is uploaded at all, which is often what a data-protection policy needs to hear.",
      ],
    },
    {
      heading: "Use it today, with nothing to roll out",
      paragraphs: [
        "Every tool works in any modern browser with no installation, no account and no licence keys to manage, on Windows, Mac, Linux, ChromeOS, Android and iPhone. Teams can start with [the tools](#all-tools) as they are.",
      ],
    },
    {
      heading: "Host it on your own servers",
      paragraphs: [
        "OnePDF on the web is a set of static files: the app, its engine compiled to WebAssembly, and its text-recognition models. It can be served from your own intranet, so even the app comes from inside your network. [Talk to us](contact) about licensing a self-hosted copy.",
      ],
    },
    {
      heading: "Build on the engine",
      paragraphs: [
        "The engine behind OnePDF is a PDF library written in Rust that runs in the browser, on phones and on servers: reading and repairing files, editing text in place, forms, signatures, redaction, conversion to and from Office formats, and text recognition. [How OnePDF works](how-onepdf-works) describes it. If your product needs PDF features, [contact us](contact) about licensing it.",
      ],
    },
  ],
};

export const terms: ArticlePage = {
  kind: "article",
  slug: "terms",
  aliases: ["terms-and-conditions", "terms-of-service", "tos"],
  name: msg("Terms and conditions"),
  title: "Terms and Conditions | OnePDF",
  description:
    "The terms for using OnePDF on the web: your files stay yours, what you may and may not do with the service, and the limits of our responsibility.",
  h1: "Terms and conditions",
  meta: "Effective date: October 8, 2026",
  sections: [
    {
      heading: "Who we are and what these terms cover",
      paragraphs: [
        "OnePDF is provided by [TensorActivity](https://tensoractivity.com) (“we”, “us”). These terms cover OnePDF on the web, at tensoractivity.com/onepdf. By using it you agree to them. The phone app has [its own privacy policy](privacy), and how the web app handles your files is in the [privacy page](privacy-policy).",
      ],
    },
    {
      heading: "Your files are yours",
      paragraphs: [
        "You keep every right to the documents you open, create or change with OnePDF. We claim no ownership of them and no licence to them. Signed out, they are processed on your own device and we never receive them. Signed in, files kept in your account are stored for you, encrypted, only to give them back to you, as the [privacy page](privacy-policy) describes.",
      ],
    },
    {
      heading: "Using OnePDF",
      paragraphs: [
        "You may use OnePDF for any lawful purpose, personal or commercial. You must not:",
        {
          list: [
            "use it to work on material you have no right to, or to break the law;",
            "try to break into, overload or disrupt the service, our servers or other people's accounts;",
            "remove the password or protection from a document you are not entitled to open;",
            "present OnePDF, or a copy of it, as your own product.",
          ],
        },
      ],
    },
    {
      heading: "Accounts",
      paragraphs: [
        "Signing in is optional and uses your TensorActivity account, which has its own terms. You are responsible for keeping your account secure. You can delete your account at any time, and your files in OnePDF are deleted with it.",
      ],
    },
    {
      heading: "The service as it is",
      paragraphs: [
        "OnePDF is provided as it is and as available, free of charge. We work to make it accurate, but conversions rebuild a document's layout, and recognised text can contain mistakes. Check important results yourself, including that a redaction removed what you meant it to, before you rely on them or send them. Keep your own copy of anything that matters: we do not guarantee that the service, or files kept in an account, will always be available.",
      ],
    },
    {
      heading: "Limits of our responsibility",
      paragraphs: [
        "To the extent the law allows, we are not liable for indirect or consequential losses, or for loss of data, profit or business, arising from your use of OnePDF. Nothing in these terms limits a liability that the law does not allow to be limited, or your rights as a consumer.",
      ],
    },
    {
      heading: "Changes",
      paragraphs: [
        "We may change OnePDF and these terms. When the terms change, the effective date above changes with them, and using OnePDF after that means you accept the new terms.",
      ],
    },
    {
      heading: "Contact",
      paragraphs: ["Questions about these terms: [privacy@tensoractivity.com](mailto:privacy@tensoractivity.com)."],
    },
  ],
};

/** Every guide, each a heading linked to it with what it answers. */
export const guidesPage: ArticlePage = {
  kind: "article",
  slug: "guides",
  aliases: ["guide", "how-to", "blog"],
  name: msg("Guides"),
  title: "PDF Guides – Redact, Compress, Convert and More | OnePDF",
  description:
    "How to redact a PDF properly, make one small enough to email, convert a scan to Word, edit PDFs on a Chromebook, and keep your documents private.",
  h1: "Guides",
  sections: guides.map((page) => ({ heading: page.h1, href: page.slug, paragraphs: [page.guide?.summary ?? page.description] })),
};

export const articles: readonly ArticlePage[] = [faq, guidesPage, ...guides, privacy, appPrivacy, about, contact, pricing, enterprise, terms];

/** Whether a page has anything to say yet: nothing is written on a new footer page. */
export function isWritten(page: SitePage): boolean {
  if (page.kind === "notFound") return false;
  return (
    page.kind !== "article" ||
    page.sections.length > 0 ||
    page.html !== undefined ||
    (page.questions ?? []).some((group) => group.items.length > 0)
  );
}

export const notFound: NotFoundPage = {
  kind: "notFound",
  slug: "404",
  title: "Page not found | OnePDF",
  description: "This page does not exist. Every OnePDF tool is listed here.",
};

export const toolBySlug: ReadonlyMap<string, ToolPage> = new Map(tools.map((page) => [page.slug, page]));

/** Every page that is published. The sitemap lists those {@link isWritten}. */
export const publishedPages: readonly SitePage[] = [home, ...tools, ...articles];

/**
 * Every address a page answers to: its slug and its other addresses, which
 * show the same page (its canonical link names the slug). Without them, an
 * address given out as /compress showed "page not found".
 */
const pageBySlug: ReadonlyMap<string, SitePage> = new Map(
  [...tools, ...articles].flatMap((page) => [page.slug, ...page.aliases].map((slug) => [slug, page] as const)),
);

/**
 * The page a path shows: `/merge-pdf`, `/merge-pdf/`, `/merge-pdf.html`
 * alike, and `/es/merge-pdf` in Spanish. A language's pages are found only
 * once its words are loaded ({@link loadSiteText}).
 */
export function pageForPath(path: string): SitePage {
  const decoded = decodeURIComponent(path);
  const inside =
    siteBase !== "" && (decoded === siteBase || decoded.startsWith(`${siteBase}/`)) ? decoded.slice(siteBase.length) : decoded;
  let slug = inside
    .replace(/^\/+|\/+$/g, "")
    .replace(/\.html$/, "")
    .replace(/^index$/, "")
    .toLowerCase();
  const first = slug.split("/")[0]!;
  const language = locales.find((each) => each !== "en" && each === first);
  if (language) {
    const local = siteTexts[language] ? siteIn(language) : null;
    if (!local) return notFound;
    slug = slug.slice(first.length).replace(/^\/+/, "");
    if (slug === "") return local.home;
    if (slug === local.faq.slug) return local.faq;
    return local.toolBySlug.get(slug) ?? notFound;
  }
  if (slug === "") return home;
  return pageBySlug.get(slug) ?? notFound;
}

/** The language a page is in. */
export function localeOfPage(page: SitePage): Locale {
  return page.locale ?? "en";
}

/**
 * The path of a page, with no trailing slash: the canonical form.
 * `/es/merge-pdf` for a page in Spanish, and `/es` for its home page: the
 * server sends a path ending in a slash to the same path without it.
 */
export function pathOf(page: SitePage): string {
  const language = localeOfPage(page);
  if (language !== "en") return page.kind === "home" ? `${siteBase}/${language}` : `${siteBase}/${language}/${page.slug}`;
  return page.kind === "home" ? `${siteBase}/` : `${siteBase}/${page.slug}`;
}

/**
 * Where a link in running text leads (see {@link Block}): a page's slug,
 * with or without a `#part`, or another site's address. Throws for a slug
 * that is no page, so a mistyped link fails the build rather than
 * publishing a link to the missing page.
 */
export function hrefOf(target: string): string {
  if (/^https?:\/\//.test(target) || target.startsWith("mailto:")) return target;
  const [slug = "", part] = target.split("#");
  const page = slug === "" ? home : pageBySlug.get(slug);
  if (!page) throw new Error(`A link in the site's words leads to "${target}", which is no page`);
  return part ? `${pathOf(page)}#${part}` : pathOf(page);
}

/** Every link in a piece of running text, as `[words, target]`. */
export function linksIn(text: string): [string, string][] {
  return [...text.matchAll(/\[([^\]]+)\]\(([^)\s]+)\)/g)].map((match) => [match[1]!, match[2]!]);
}

/** The guides that use a tool, newest first. The guides are in English, so a page in another language has none. */
export function guidesFor(page: ToolPage): ArticlePage[] {
  if (localeOfPage(page) !== "en") return [];
  return guides.filter((guide) => guide.guide?.tools.includes(page.slug));
}

/** Where a tool's questions are on the FAQ page in its language, if it has any of its own. */
export function questionsPathOf(page: ToolPage): string | null {
  const questions = siteIn(localeOfPage(page)).faq;
  return questions.questions?.some((group) => group.id === page.slug) ? `${pathOf(questions)}#${page.slug}` : null;
}

/** The tools of one kind, in the language in use. */
export function toolsIn(category: Category): ToolPage[] {
  return localSite().tools.filter((page) => page.category === category);
}

/** "Merge PDF files" → "merge PDF files": the end of "How to …". An acronym keeps its capitals. */
export function actionOf(page: ToolPage): string {
  if (page.action) return page.action;
  const text = page.h1.replace(/:.*$/, "");
  return /^[A-Z][a-z]/.test(text) ? text[0]!.toLowerCase() + text.slice(1) : text;
}

// ------------------------------------------------------------ other languages

/** What a language says about a tool: everything a reader sees, and nothing the app acts on. */
export type ToolText = Pick<ToolPage, "name" | "title" | "description" | "h1" | "lead" | "cta" | "steps" | "about" | "features" | "faq"> & {
  action: string;
};

/**
 * Everything a language says on its pages: the home page, every tool's page
 * and the FAQ (`locales/<locale>.ts`). The guides, the legal pages and the
 * other footer pages are in English only. `[[…]]` is price wording, as in
 * English ({@link priced}).
 */
export interface SiteText {
  home: Pick<HomePage, "title" | "description" | "h1" | "lead" | "reasons">;
  categories: Record<Category, string>;
  faq: Pick<ArticlePage, "name" | "title" | "description" | "h1"> & {
    /** The heading of the questions about OnePDF as a whole. */
    about: string;
    /** "Is OnePDF free?", asked only while it is. */
    free: Question;
    general: readonly Question[];
  };
  tools: Record<string, ToolText>;
}

const siteTexts: Partial<Record<Locale, SiteText>> = {};

const siteTextLoaders: Record<Exclude<Locale, "en">, () => Promise<{ text: SiteText }>> = {
  es: () => import("./locales/es"),
  pt: () => import("./locales/pt"),
  fr: () => import("./locales/fr"),
  de: () => import("./locales/de"),
};

/** Fetch what a language says on its pages, once. */
export async function loadSiteText(target: Locale): Promise<void> {
  if (target === "en" || siteTexts[target]) return;
  siteTexts[target] = (await siteTextLoaders[target]()).text;
}

/** The pages one language has: its home page, its tools and its FAQ. */
export interface LocalSite {
  locale: Locale;
  home: HomePage;
  tools: readonly ToolPage[];
  toolBySlug: ReadonlyMap<string, ToolPage>;
  faq: ArticlePage;
  categoryName: (category: Category) => string;
}

const builtSites = new Map<Locale, LocalSite>();

/** A language's pages. Its words must be loaded ({@link loadSiteText}). */
export function siteIn(target: Locale): LocalSite {
  const built = builtSites.get(target);
  if (built) return built;
  let made: LocalSite;
  if (target === "en") {
    made = { locale: "en", home, tools, toolBySlug, faq, categoryName: (category) => category };
  } else {
    const text = siteTexts[target];
    if (!text) throw new Error(`The ${target} pages are not loaded`);
    const localTools = tools.map((page): ToolPage => {
      const words = text.tools[page.slug];
      if (!words) throw new Error(`The ${target} pages say nothing about ${page.slug}`);
      return { ...page, ...words, locale: target, aliases: [], title: priced(words.title), description: priced(words.description) };
    });
    const localHome: HomePage = {
      ...home,
      ...text.home,
      locale: target,
      title: priced(text.home.title),
      description: priced(text.home.description),
      h1: priced(text.home.h1),
    };
    const localFaq: ArticlePage = {
      kind: "article",
      locale: target,
      slug: faq.slug,
      aliases: [],
      name: text.faq.name,
      title: priced(text.faq.title),
      description: priced(text.faq.description),
      h1: text.faq.h1,
      sections: [],
      questions: [
        { id: "onepdf", heading: text.faq.about, items: [...(site.free ? [text.faq.free] : []), ...text.faq.general] },
        ...toolQuestions(localTools),
      ],
    };
    made = {
      locale: target,
      home: localHome,
      tools: localTools,
      toolBySlug: new Map(localTools.map((page) => [page.slug, page])),
      faq: localFaq,
      categoryName: (category) => text.categories[category],
    };
  }
  builtSites.set(target, made);
  return made;
}

/** The pages of the language in use. */
export function localSite(): LocalSite {
  return siteIn(locale());
}

/**
 * The same page in every language it is written in, for the language menu and
 * the `hreflang` links: the home page, the tools and the FAQ are in every
 * language; every other page only in English. A version whose language is not
 * loaded is good for its address only.
 */
export function versionsOf(page: SitePage): { locale: Locale; page: SitePage }[] {
  if (page.kind === "notFound") return [];
  const translated = page.kind === "home" || page.kind === "tool" || (page.kind === "article" && page.slug === faq.slug);
  if (!translated) return [{ locale: "en", page }];
  // Every language has every one of these pages, so each version's address
  // is known whether or not its words are loaded: in the browser only the
  // page's own language is, and the language menu must draw the same links
  // there as when the page was published.
  return locales.map((each) => {
    if (each !== "en" && !siteTexts[each]) return { locale: each, page: { ...page, locale: each } as SitePage };
    const local = siteIn(each);
    const version = page.kind === "home" ? local.home : page.kind === "tool" ? local.toolBySlug.get(page.slug)! : local.faq;
    return { locale: each, page: version };
  });
}

/** Every page published in every loaded language: English's, then each other language's. */
export function allPublishedPages(): SitePage[] {
  const others = locales
    .filter((each) => each !== "en" && siteTexts[each])
    .flatMap((each) => {
      const local = siteIn(each);
      return [local.home, ...local.tools, local.faq];
    });
  return [...publishedPages, ...others];
}
