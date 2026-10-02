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
import type { IconName } from "../app/icons";
import { priced, site } from "./site";

/**
 * The folder the site is served from, without its last slash: `""` at the
 * root of its own host, `"/OnePdf"` inside another site. The build's `base`.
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
  slug: string;
  /** Other addresses people type for this page; the server sends them here. */
  aliases: readonly string[];
  /** The short name used in menus and links. */
  name: string;
  category: Category;
  icon: IconName;
  title: string;
  description: string;
  h1: string;
  lead: string;
  input: Input;
  /** What the app opens on once the file is in; `null` for the page itself. */
  target: Target | null;
  cta: string;
  steps: readonly [Step, Step, Step];
  /** Named in the page's structured data. Tool pages stay short, so not shown on them. */
  features: readonly Feature[];
  /** Asked on the FAQ page, under this tool's name. */
  faq: readonly Question[];
  /** Tools to suggest next. Not shown while tool pages stay short. */
  related: readonly string[];
}

export interface HomePage {
  kind: "home";
  slug: "";
  title: string;
  description: string;
}

/**
 * A page of words, linked from the footer. One with no sections and no
 * questions is not written yet: it is published so its link works, but kept
 * out of search results and the sitemap until it says something.
 */
export interface ArticlePage {
  kind: "article";
  slug: string;
  aliases: readonly string[];
  name: string;
  title: string;
  description: string;
  h1: string;
  sections: readonly { heading: string; paragraphs: readonly string[] }[];
  questions?: readonly QuestionGroup[];
}

export interface NotFoundPage {
  kind: "notFound";
  slug: "404";
  title: string;
  description: string;
}

export type SitePage = HomePage | ToolPage | ArticlePage | NotFoundPage;

const privacyPromise = "Your file is opened by OnePDF inside your browser, on your own device. It is not uploaded to any server.";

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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my document uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my spreadsheet uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my presentation uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Are my photos uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Are my images uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my file uploaded?", a: `No. ${privacyPromise}` },
    ],
    related: ["pdf-to-text", "word-to-pdf", "edit-pdf", "merge-pdf"],
  }),

  // -------------------------------------------------------------------- edit & sign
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
      { q: "Do I need an account?", a: "No. Open a file and start editing. There is nothing to sign up for." },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my form uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF or certificate uploaded?", a: `No. ${privacyPromise} Your certificate and its password stay on your device too.` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise} That matters most for a document you are redacting.` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Are my files uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF or password uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Is my PDF or password uploaded?", a: `No. ${privacyPromise}` },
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
      { q: "Does OCR run on a server?", a: `No. The recognition models run in your browser. ${privacyPromise}` },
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
function toolQuestions(): QuestionGroup[] {
  const answered = new Map<string, number>();
  for (const page of tools) for (const item of page.faq) answered.set(item.a, (answered.get(item.a) ?? 0) + 1);
  return categories
    .flatMap((category) => toolsIn(category))
    .map((page) => ({ id: page.slug, heading: page.name, path: pathOf(page), items: page.faq.filter((item) => answered.get(item.a) === 1) }))
    .filter((group) => group.items.length > 0);
}

export const faq: ArticlePage = {
  kind: "article",
  slug: "faq",
  aliases: ["faqs", "questions", "frequently-asked-questions"],
  name: "FAQ",
  title: "Frequently Asked Questions | OnePDF",
  description:
    "Answers about OnePDF and each of its tools: uploads and privacy, editing the text in a PDF, converting, merging, compressing, signing and OCR.",
  h1: "Frequently asked questions",
  sections: [],
  questions: [{ id: "onepdf", heading: "About OnePDF", items: generalQuestions }, ...toolQuestions()],
};

export const privacy: ArticlePage = {
  kind: "article",
  slug: "privacy",
  aliases: ["privacy-policy"],
  name: "Privacy",
  title: "Privacy – How OnePDF Handles Your Files | OnePDF",
  description:
    "OnePDF opens, edits and converts your files inside your browser. They are not uploaded. Here is what is stored on your device, and what is not.",
  h1: "How OnePDF handles your files",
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
        "So you can reopen them from the home screen, copies of the files you open are kept in your browser's own storage on this device, up to 24 of them. You can remove any of them from the list at any time, and clearing your browser's site data removes them all.",
      ],
    },
    {
      heading: "What your browser downloads",
      paragraphs: [
        "The site downloads the OnePDF engine and, only when they are needed, fonts for characters your document uses and the text-recognition models. They come from this site and contain nothing about you or your files.",
      ],
    },
    {
      heading: "Passwords and certificates",
      paragraphs: [
        "Passwords you type to open or protect a PDF, and certificates you use to sign one, are used on your device only and are not stored or sent anywhere.",
      ],
    },
  ],
};

/** A footer page with nothing written on it yet. */
const unwritten = (page: Pick<ArticlePage, "slug" | "aliases" | "name" | "title" | "description">): ArticlePage => ({
  kind: "article",
  ...page,
  h1: page.name,
  sections: [],
});

export const about = unwritten({
  slug: "about",
  aliases: ["about-us"],
  name: "About us",
  title: "About Us | OnePDF",
  description: "Who makes OnePDF, and why.",
});

export const contact = unwritten({
  slug: "contact",
  aliases: ["contact-us"],
  name: "Contact",
  title: "Contact | OnePDF",
  description: "How to reach the people who make OnePDF.",
});

export const pricing = unwritten({
  slug: "pricing",
  aliases: ["prices", "plans"],
  name: "Pricing",
  title: "Pricing | OnePDF",
  description: "What OnePDF costs.",
});

export const enterprise = unwritten({
  slug: "enterprise",
  aliases: ["business", "teams"],
  name: "Enterprise",
  title: "OnePDF for Enterprise | OnePDF",
  description: "OnePDF for companies and teams.",
});

export const terms = unwritten({
  slug: "terms",
  aliases: ["terms-and-conditions", "terms-of-service", "tos"],
  name: "Terms and conditions",
  title: "Terms and Conditions | OnePDF",
  description: "The terms for using OnePDF.",
});

export const articles: readonly ArticlePage[] = [faq, privacy, about, contact, pricing, enterprise, terms];

/** Whether a page has anything to say yet: nothing is written on a new footer page. */
export function isWritten(page: SitePage): boolean {
  if (page.kind === "notFound") return false;
  return page.kind !== "article" || page.sections.length > 0 || (page.questions ?? []).some((group) => group.items.length > 0);
}

export const notFound: NotFoundPage = {
  kind: "notFound",
  slug: "404",
  title: "Page not found | OnePDF",
  description: "This page does not exist. Every OnePDF tool is listed here.",
};

export const toolBySlug: ReadonlyMap<string, ToolPage> = new Map(tools.map((page) => [page.slug, page]));

const articleBySlug: ReadonlyMap<string, ArticlePage> = new Map(articles.map((page) => [page.slug, page]));

/** Every page that is published. The sitemap lists those {@link isWritten}. */
export const publishedPages: readonly SitePage[] = [home, ...tools, ...articles];

/** The page a path shows: `/merge-pdf`, `/merge-pdf/`, `/merge-pdf.html` alike. */
export function pageForPath(path: string): SitePage {
  const decoded = decodeURIComponent(path);
  const inside =
    siteBase !== "" && (decoded === siteBase || decoded.startsWith(`${siteBase}/`)) ? decoded.slice(siteBase.length) : decoded;
  const slug = inside
    .replace(/^\/+|\/+$/g, "")
    .replace(/\.html$/, "")
    .replace(/^index$/, "")
    .toLowerCase();
  if (slug === "") return home;
  return toolBySlug.get(slug) ?? articleBySlug.get(slug) ?? notFound;
}

/** The path of a page, with no trailing slash: the canonical form. */
export function pathOf(page: SitePage): string {
  return page.kind === "home" ? `${siteBase}/` : `${siteBase}/${page.slug}`;
}

/** Where a tool's questions are on the FAQ page, if it has any of its own. */
export function questionsPathOf(page: ToolPage): string | null {
  return faq.questions?.some((group) => group.id === page.slug) ? `${pathOf(faq)}#${page.slug}` : null;
}

export function toolsIn(category: Category): ToolPage[] {
  return tools.filter((page) => page.category === category);
}
