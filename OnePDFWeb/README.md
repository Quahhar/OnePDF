# OnePDF Web

OnePDF in the browser. The engine is the same Rust crate the phone app uses
(one directory up), compiled to WebAssembly. Nothing here re-implements it.
Text recognition uses PaddleOCR's PP-OCRv6 networks, which run in ONNX Runtime
Web. Documents never leave the machine.

Status (2026-09-30): the engine bridge, text recognition, the editing page and
every tool run in Chrome and pass the checks listed under Tests, against a
WebAssembly build of the engine as it is in this repository. A paragraph is
edited in the document's own fonts, keeping its weight, slant, spacing,
underlines and the rest, and everything about how it is drawn — face, size,
colour, tracking, case, alignment, line spacing and more — can be changed as
it is typed — see "Editing a paragraph". A paragraph can also be dragged to
anywhere else on the page — see "Moving a paragraph". The screen follows the
"OnePDF Web" design (command bar home, tools in a side panel) — see "The
screen". See "Known gaps" before relying on it.

## Layout

```
OnePDFWeb/
  Cargo.toml        workspace (shares ../target)
  engine/           one_pdf_web: the engine's `api`, exported with wasm-bindgen
    src/generated.rs  written by codegen — never edit by hand
    src/transport.rs  values and errors across the boundary
    src/fonts.rs      the one export written by hand: the fonts text falls back on
  ocr/              one_pdf_ocr: everything around the PP-OCR networks (pure Rust)
  codegen/          reads the engine's `api`, writes engine/src/generated.rs and
                    web/src/engine/generated/api.ts
  web/              the app: Vite + React + TypeScript
    models.json       the recognition model catalog
    fonts.json        the fallback font catalog
    scripts/          setup, wasm build, model download, browser test, OCR evaluation
    src/engine/       engine worker and typed client
    src/ocr/          recognition worker, client, model loading, language routing
    src/workers/      the request/reply layer both workers use
    src/app/          the page
```

## Getting started

Requirements: Rust (stable) with the `wasm32-unknown-unknown` target, the
`cargo-expand` tool (the phone bridge's code generator needs it too), and
Node 24.

```sh
rustup target add wasm32-unknown-unknown
cd OnePDFWeb/web
npm install
npm run setup     # wasm-bindgen (the version in Cargo.lock) and wasm-opt, checksum-verified, into ../.tools
npm run wasm      # release build of both modules (slow: full LTO); `npm run wasm:fast` for day-to-day work
npm run models    # the default recognition models into public/models (checksum-verified)
npm run fonts     # the fallback fonts into public/fonts (checksum-verified)
npm run dev       # http://localhost:5173
```

When the engine's `src/api` changes, run `npm run codegen`, then rebuild the
WebAssembly. `npm run codegen:check` fails if the generated files are out of
date.

### Running it day to day

Once the five setup steps above have been done once, looking at the app is one
command:

```sh
cd OnePDFWeb/web
npm run dev        # http://localhost:5173 — leave it running
```

Open <http://localhost:5173> and drop a PDF anywhere on the window. Edits are
saved with **Save** (or Ctrl+S), which writes a file; nothing is uploaded
anywhere.

The server watches the files, so **anything under `web/src` takes effect the
moment it is saved** — the page updates itself, usually without losing the
open document. Stop it with Ctrl+C.

What does *not* reload that way:

| changed | what to run |
|---|---|
| anything in `web/src` (the screen, the tools, the styles) | nothing — it reloads itself |
| `engine/`, `ocr/`, or the engine's `src/api` one directory up | `npm run codegen` if `src/api` changed, then `npm run wasm:fast`, then reload the tab |
| `models.json` or the recognition models | `npm run models` |
| `fonts.json` | `npm run fonts`, then reload the tab |

`npm run wasm` is the release build with full link-time optimisation and takes
about 26 minutes; `npm run wasm:fast` is for working, and is what to use unless
measuring speed. Neither is needed to change the screen.

If port 5173 is busy, Vite picks the next free one and prints it — read the
address it prints rather than assuming. It listens on 127.0.0.1 (this machine
only), so the page opens as http://127.0.0.1:5173 and as http://localhost:5173
alike; left to its default it bound only IPv6 `::1`, and the IPv4 address was
refused. The page exists only while `npm run dev` is running: closing that
terminal takes it down.

### Checking it without watching it

```sh
npm run typecheck                          # types only, seconds
npm test                                   # the engine bindings and the pure logic
npm run test:browser                       # the whole app in real Chrome
npm run test:marks -- path/to/file.pdf     # the marks, in real Chrome
npm run test:flows                         # the screen's own flows, in real Chrome
```

The last three start their own dev server on a spare port, drive the Chrome that
is installed on the machine (nothing is downloaded), and close both afterwards
— so they can run while `npm run dev` is up. Add `--headed` to either to watch
it happen, and `--keep <dir>` to keep the screenshots and saved PDFs.

Typecheck and `npm test` passing is not the same as the app working: both
passed on 2026-09-19 while a pen drew in the wrong colour and every arrow
pointed south-east. The browser runs are what caught those.

## How the app calls the engine

`codegen` reads the engine's `api` module the same way flutter_rust_bridge's
generator does: macro-expanded, with the `#[frb]` markers kept. The browser
therefore gets exactly the functions the phone gets (187 today), and the same
value types (107).

- `engine/src/generated.rs` has one export per function. Arguments are read
  with serde; byte buffers cross as `Uint8Array`, never as arrays of numbers.
  An engine refusal becomes an `Error` named `EngineError` with the engine's
  own message.
- `web/src/engine/generated/api.ts` holds every type, with the engine's doc
  comments. `None` becomes `null`. A 64-bit integer that JavaScript cannot
  hold exactly is an error, never rounded.
- Anything the generator does not fully understand stops generation: a serde
  attribute that changes the wire shape, an enum variant carrying data, or an
  unmarked `Vec<u8>` field.

The engine runs in its own worker (`createEngine()`), so rendering and saving
never block the page. Every call returns a promise. A panic ends the worker;
calls in flight fail with `WorkerCrashedError`, `onCrash` listeners are told,
and the next call starts a fresh engine. Two calls exist only on the worker
side: `drawPage` and `renderPage`. They draw an open document without sending
its bytes across threads.

```ts
const engine = createEngine();
const id = await engine.openDocument(bytes, "pdf", null);
const blocks = await engine.pdfCanvasTextBlocks(id, 0);
await engine.replacePdfCanvasTextBlock(id, blocks[0].elementIds, "New text");
const bitmap = await engine.renderPage(id, 0, 2);
```

## Text recognition

### Why PP-OCRv6

Options considered in September 2026:

- **ML Kit** only runs on Android and iOS.
- **Tesseract.js** gives good word boxes, but reads photos and receipts
  clearly worse than current neural pipelines.
- **Vision-language OCR models** (PaddleOCR-VL, olmOCR and others) lead
  document benchmarks, but need a GPU and gigabytes of weights.
- **PP-OCRv6** (June 2026) is PaddleOCR's newest lightweight pipeline. Its
  published results:
  - it beats PP-OCRv5 server on detection (+4.6 points) and recognition
    (+5.1 points);
  - it reads 50 languages with one model: Chinese, English, Japanese and 46
    Latin-script languages;
  - PaddlePaddle publishes it as official Apache-2.0 ONNX files.

  PaddleOCR's own browser package (`@paddleocr/paddleocr-js`) returns whole
  lines only and bundles OpenCV. The engine needs word boxes, so the pipeline
  here is our own.

On a synthetic receipt, `scripts/evaluate-ocr.mjs` measured the four models
below. Every model read everything except the naira sign correctly
(1.3% character error rate). CPU times are single-threaded, in Node:

| recognizer | download | CPU time | ₦ read as |
|---|---|---|---|
| PP-OCRv6 tiny | 4.3 MiB | 4 s | `#` |
| **PP-OCRv6 small** (default) | 20 MiB | 14 s | `N` |
| PP-OCRv6 medium | 73 MiB | 24 s | `#` or dropped |
| latin PP-OCRv5 mobile | 7.7 MiB | 3 s | `#` |

In Chrome with WebGPU, the whole receipt took about 25 s, including the first
model download and shader compilation.

### The pipeline

The Rust crate `ocr` does everything except run the networks:

1. Sizing, normalisation and box finding follow PaddleOCR's own steps
   (`DetResizeForTest`, `DBPostProcess`, `get_rotate_crop_image`, batching,
   greedy CTC).
2. Word boxes are made from each character's CTC position, then moved onto the
   ink. A word ends where its ink ends, words split at the widest clean gap,
   and dots and accents stay with their letters. The engine sizes, covers and
   keeps scanned words by these boxes.
3. Chinese and Japanese characters each become a word of their own, found
   through the Unicode line-break classes.
4. Right-to-left lines are put in typed order: the Unicode bidi rules decide
   the runs, and brackets are mirrored.
5. The page result is exactly the engine's `TitanPdfOcrPageResult`; a test
   deserialises it with the engine's own type.

Each model's settings are read from its own `inference.yml` (`npm run models`
writes `public/models/manifest.json`). `models.json` fills only what a model
leaves open.

### Choosing recognizers and where they run

- **Which recognizers:** the manifest's default first. For each script the
  reader's languages use (`navigator.languages`, through `Intl.Locale`) that
  the default lacks, the served model knowing most characters of that script
  is added. Scripts are counted from each model's own character list.
- **Where they run:** `auto` uses WebGPU where it works, otherwise the CPU,
  with multithreading. `?ocr-backend=wasm` or `?ocr-backend=webgpu` in the
  address forces one.
- **Model files:** downloaded once, checked against their SHA-256, then served
  from the browser's cache.

## The screen

Built to the "OnePDF Web" design: the command-bar home (its option 1a), with
the side-panel tools of its option 1c moved to the **left**. The page carries
nothing but the document; everything about the tool in hand is on a page of
the left panel, the way a page builder's side panel works.

- **Home** (`Home.tsx`) — "What are we opening?", one box that finds a file or
  a tool (Ctrl/⌘+K anywhere), and the files opened before as cards with a
  picture of their first page. The library down the side filters them: Recent,
  Starred, Scans, Signed. Choosing a tool before a file asks for the file,
  then opens straight onto that tool. Nothing else is on it: every tool is in
  the side panel's Tools list (`/#tools` opens it) and Ctrl+K.
- **Public pages** (`src/site/`) stay as short. A tool's page is its button
  and three steps, then a link to its questions; every question lives on
  `/faq`, general ones first, then each tool's under its name
  (`/faq#merge-pdf`). One question every tool answers alike ("Is my PDF
  uploaded?") is asked once, among the general ones.
- **The footer** (`SiteChrome.tsx`), on every page: the brand ("A
  TensorActivity product"), then Product (Pricing, Enterprise, FAQ), Company
  (About us, Contact, LinkedIn) and Legal (Privacy, Terms and conditions). The
  company's name and links are in `site.ts`. A footer page with nothing
  written on it (`unwritten` in `pages.ts`) says so, is `noindex`, and is left
  out of the sitemap until it has sections.
- **Drop anywhere** (`App.tsx`) — a file carried over any part of the window
  is taken; there is no target to find. A PDF opens as it is; PNG and JPEG
  pictures become a PDF of one page each (the largest sized so its long side
  is an A4 page's, each keeping its own orientation); a `.txt` or `.md` file
  is set as a PDF. The engine makes the PDF in every case. With unsaved work
  open, it asks first.
- **The library** (`library.ts`) — a copy of each file opened is kept in this
  browser's IndexedDB (never uploaded), up to 24, oldest unstarred first out;
  Save replaces the copy with what was saved. Every card can be starred or
  removed from the list. A private window or blocked storage just means an
  empty list.
- **Workspace** (`Workspace.tsx`) — a top bar (close, name with an unsaved
  dot, pages, "Do something with this file…", undo, redo, dark reader, Save),
  the left panel, and the page. The **dark reader** inverts the page's pixels
  and the paragraph being typed, not the controls or the marks' colours.
  **A file opens to be read**: nothing on the page answers the pointer until
  a tool is chosen (`tool` is `null`, `.page[data-gesture="read"]`). Edit text
  (or arriving through Edit PDF) is what makes paragraphs editable; a
  whole-file page such as Password or Compress leaves the page as it is.
- **The left panel** (`SidePanel.tsx`) has four kinds of page (`SidePage` in
  `catalog.ts`): the **tools list**, grouped by intent; a **family** page for
  the tools used on the page (Edit, Comment, Draw, Insert, Protect) with the
  armed tool, its colour and width, what it needs typed, and what the pointer
  will do; a **whole-file** page (Pages, Compress, Merge, Split, Convert,
  Watermark, Page numbers, Fill form, Sign, Password, OCR, Find, Bookmarks,
  Document info — in `Panels.tsx`, `FilePanels.tsx` and
  `DecorationPanels.tsx`); and the **text** page, which is the
  paragraph editor's own formatting while a paragraph is open. "← All tools"
  goes back; Escape does too. A tool's page on the site opens its panel
  already set up (`Preset`): Convert with that format chosen, Merge with the
  other files chosen already in its list.
  Every page is built the same way (redesigned 2026-10-01): "← All tools" in
  a bar that stays at the top while the page scrolls, the title, then
  sections divided by a rule, each with a small heading (`Section` in
  `panelKit.tsx`). Tools are **tiles with an icon** (each catalog entry names
  its `icon`, so a tool cannot be added without one); the tools list has a
  "Find a tool" field that narrows it in place. A `Choice` is a row with a
  radio mark, or a tile in an `options-tiles` group (page-number positions
  are drawn as little pages). The button a page exists for sits in a bar at
  the panel's foot (`.side-actions`), and a page opens scrolled to its top.
  **Words are kept to labels** (2026-10-01, at the user's request): no
  sentence under a page's title, a `Choice` shows its label and keeps its
  `detail` as a tooltip, and a note stays only where it prevents a mistake
  (redaction cannot be undone; a lost password cannot be recovered), in one
  line. The site's tool pages show a one-sentence lead and the steps' titles;
  the steps' paragraphs stay in the page data for its structured data.
- **Convert** makes Word, Excel, PowerPoint, text and Markdown from the open
  document (`exportPdfDocument`, unsaved edits and recognised scans
  included), and JPG or PNG pictures of the pages. Word, Excel and PowerPoint
  files opened or dropped become PDFs (`officeToPdfDocument`).
- **Password** asks for one password, typed twice. It opens the file and is
  what takes the protection off again: the engine allows one password when
  nothing is withheld from readers. A file locked elsewhere with a separate
  owner password, opened with the other one, asks for the owner password
  before changing anything.
- **The catalog** (`catalog.ts`) is the one list the tools list and the
  command bar are both built from. It is typed `Record<Tool, …>` and
  `Record<PanelName, …>`, so a tool or page cannot be added without a way to
  reach it; `catalog.test.ts` checks every one is reachable under a name no
  other chip shares.
- **No prompts.** The words a tool puts down — Add text, Note, Text box, Link,
  Stamp — are typed in its panel page. Typed first, a drag places them at
  once; drawn first, the box waits on the page, labelled, while the panel asks
  for the words ("Place it" or Ctrl+Enter). A picture can be chosen in the
  panel before the drag, or after it as before. Password, certificate,
  bookmark and document-info fields are inline too.
- **Redaction is applied from the panel.** Marked regions are listed on the
  Protect page; "Apply" calls `redactPdfDocument` and, by default, rewrites
  the file with `optimizePdfDocument` so the removed content is not left in
  the earlier revision.
- **Rewrites are unsaved work.** Compress, merge, redact, sign, password and
  flatten return a new file; it replaces the open one, keeps its save
  location and library entry, and shows as unsaved until it is written (the
  engine counts none of them as an edit, so `OpenDocument.rewritten` does).
- **Shortcuts:** Ctrl/⌘+K command bar (a number goes to that page), Ctrl/⌘+S
  save, Ctrl/⌘+Z and Shift+Z / Y undo and redo, PageUp/PageDown, Escape back
  to the tools list; Ctrl/⌘+O opens a file from the home screen. None of them
  fire while typing in a field or a paragraph.
- **Narrow windows** get the panel as a sheet under the page, with a button
  to put it away. It is a stopgap until the phone design.

The design system the design names ("organic") was not available, so its
tokens — the warm neutrals, the clay accent, sage for "done", the radii and
shadows — are recreated from the design at the top of `styles.css`, in one
place, to be replaced by the real ones.

## Editing a paragraph

Clicking a paragraph opens it where it sits, drawn as the page draws it:
every word in its own face, weight, slant, size, colour, letter spacing and
rise, underlined or struck through as the page has it. The faces are the
document's own — `pdfDocumentFontProgram` hands out the embedded program and
`documentFonts.ts` loads it as a `FontFace`, so what is typed is shown in the
font it will be saved in; a font the browser will not load falls back to the
nearest family.

The left panel turns into the paragraph's formatting — everything a word
processor has — and nothing is laid over the page but the paragraph itself.
`RichEditor` renders its controls into a slot in the panel through a portal,
so they still belong to the editor. The **font** (the document's own faces
first, then the standard ones, then anything added — plus "Add a font…",
which registers a file from the machine), the **size** (− and + step by a
ratio, so one tap means the same on 8pt and 72pt, and the menu offers the
usual sizes), **bold, italic, underline and strikethrough**, the **colour**,
and the **alignment**, grouped under Type and Paragraph. Under **Spacing,
case and effects** (a heading that opens and closes): superscript and
subscript, letter spacing, width (condensed or extended), solidity, outline,
UPPER/lower/Title case, line spacing and first-line indent, each a row with
its control and a way back to normal. The keys the paragraph answers to are
listed under them, and **Done** and **Cancel** stay at the foot of the panel.

The browser's own shortcuts still work for the four toggles (Ctrl+B, Ctrl+I,
Ctrl+U; Alt+Shift+5 for strikethrough). Ctrl+Enter, Done or clicking away
commits — focus moving between the paragraph and its controls in the panel is
not clicking away — Escape leaves the paragraph as it was, and Enter puts a
line break inside the paragraph rather than starting another.

**Only what changed is sent.** Each run the page drew carries a `data-span`,
and `RichEditor` compares every text node's computed style against the span it
came from; `replacePdfCanvasTextBlockFormatted` is called with the text, the
differences, and — if the paragraph itself was realigned or respaced — its
layout, all as one undo step. Everything nobody touched keeps the style of the
text it replaced or follows: sending the whole paragraph's formatting back
would hand the engine the browser's reading of the page (a size rounded to the
nearest pixel, a family it named but cannot resolve) as if a person had asked
for it.

Four properties a browser has no styling of its own for — horizontal scale,
rise, outline width and outline colour — are kept as CSS custom properties
(`--pdf-scale` and friends), because a value recovered from a transform matrix
or a `top` in pixels comes back a little different every time. With nothing
selected, a control's style waits in an empty span holding a zero-width space
and is taken by whatever is typed next, which is what `execCommand` does for
the four it knows and what nothing does for the rest.

## Letters a document's fonts do not have

A PDF's fonts usually hold only the characters its producer used, so a ₦, a
Yoruba ẹ or an accented name typed into a paragraph often has no glyph in
them. The engine then falls back on other fonts, in order, and the first with
a glyph draws it. On the phone those are the operating system's own. A browser
has none the engine can read, so the site serves open ones: `fonts.json` lists
Google's Noto faces (SIL Open Font License) in fallback order, `npm run fonts`
fetches them into `public/fonts` and writes `public/fonts/manifest.json`, and
the engine's worker hands the list to the engine before it answers any call
(`engine/src/fonts.rs`, `installFallbackFonts`).

- **Fetched when needed.** A face is downloaded the first time a character
  reaches it, and once — the worker fetches it synchronously, which only a
  worker may do — so a font listed costs a visitor nothing until they type
  something only it can draw. A site that serves no fonts still works; it just
  refuses what no font it has can draw, and says which characters.
- **One face for what the document's font lacks.** Every letter a paragraph's
  own font cannot draw is set in the one face that has them all — the standard
  face resembling the document's font if it has them, else the first fallback
  that does — so a word is never split across three faces.
- **Marks where the face puts them.** A fallback run is shaped with the face's
  own rules and drawn with its positioning: the grave of Ọ̀ is raised over a
  capital, a pair the face kerns sits closer.

CJK faces are not in the catalog yet: each is several megabytes, and a fallback
fetched once per visitor at that size wants a decision about serving them.

## Moving a paragraph

Dragging a paragraph picks it up and puts it down somewhere else on the page.
The engine call is the one the phone uses — `movePdfCanvasTextBlock`, which
rewrites the block into its new frame and keeps a scan's paper and ink — so
nothing here is web-only except the handling.

- **It travels as itself**: the paragraph is drawn from the page canvas's own
  pixels and moved under the pointer, with the page's paper colour left where it
  was lifted from (`paperColor`, the same reading the editor uses).
- **It lines up as it passes.** An edge or centre coming within 8 pixels of
  another paragraph's — or of the page's edges and middle — takes its place
  exactly, and the line it took is drawn across the page. `src/app/drag.ts`
  `dropPlace` is the engine's own rule (`canvas.rs` `snapped_delta`): the
  nearest anchor and guide win, and nothing moves further than the tolerance.
  The paragraph is then kept on its page.
- **The view follows it** when it is carried to the edge of the canvas the
  page scrolls in (`edgePush`).
- **Mouse and finger differ, deliberately.** A mouse drags a paragraph straight
  away, after 4 pixels of travel, and the click that follows is swallowed so the
  editor does not open. A finger has to rest on it for 450 ms first: a finger
  that moves before then was scrolling, and the browser keeps that gesture.
  Once a paragraph has been picked up, a non-passive `touchmove` listener stops
  the window scrolling under it.

## Hosting

- **Cross-origin isolation:** serve with
  `Cross-Origin-Opener-Policy: same-origin` and
  `Cross-Origin-Embedder-Policy: require-corp`. Without these, recognition
  runs on one thread. The dev and preview servers already send them.
- **Model and font files:** serve them from the same origin as the app.
- **In a folder of another site:** build with its path as the base, and
  every link, asset and page address follows it. At tensoractivity.com it is
  `/OnePdf/`, served by nginx from `/var/www/onepdf-web/OnePdf` (the block is
  in `/etc/nginx/sites-available/tensoractivity.com`):

  ```
  npm run wasm && npm run models && npm run fonts
  ONEPDF_BASE=/OnePdf/ npx vite build
  rsync -a --delete dist/ /var/www/onepdf-web/OnePdf.new/
  find /var/www/onepdf-web/OnePdf.new -type f -size +1k \
    \( -name '*.wasm' -o -name '*.js' -o -name '*.css' -o -name '*.json' -o -name '*.html' -o -name '*.ttf' -o -name '*.onnx' -o -name '*.txt' \) \
    -exec gzip -9 -k {} \;
  mv /var/www/onepdf-web/OnePdf /var/www/onepdf-web/OnePdf.old
  mv /var/www/onepdf-web/OnePdf.new /var/www/onepdf-web/OnePdf
  ```

  The `.gz` files are for nginx's `gzip_static`, so the 40 MB of
  WebAssembly is compressed once and not for every visitor.

## Tests

| command | what it checks |
|---|---|
| `cargo test -p one_pdf_web_codegen -p one_pdf_ocr` (in OnePDFWeb) | generator (serde naming, refusals), OCR pipeline (31 tests, incl. wire compatibility with the engine) |
| `npm test` | the WebAssembly engine directly: exports, value shapes, refusals, the browser clock on save; OCR module bindings; recognizer routing; worker transfers; the catalog (every tool and page reachable, one name each, command-bar ranking, Convert found by every format it makes); the site's pages (footer pages reachable, unwritten ones noindex, the FAQ's questions and their markup); page ranges for Split; Find's matching |
| `npm run test:browser` | Chrome, driven end to end: open, retype, undo, drag a paragraph across the page and check the engine puts it where it was dropped (and undo puts it back), save (incremental), set a paragraph bold and read it back bold, then OCR a scanned receipt (character error rate ≤ 5%) and retype a recognised word. Prints `GAP` lines for known shortfalls |
| `npm run test:marks -- <file.pdf>` | Chrome, driven end to end, for the marks: an arrow dragged up and to the left keeps its head where the pointer finished (read back from the saved `/L` and `/LE`), a dead flat line is drawn at all, a highlight is written in the colour the row is set to, a shape stays on screen for every frame the page takes to redraw, and a picture keeps its own proportions in a hand-drawn box |
| `npm run test:tools` | Chrome, driven end to end, for every tool on the site except Edit PDF: each starts on its own page (`/merge-pdf`) with a real file from `OnePDFWeb/test-files`, and each result is read back out of the file the app wrote (a .docx's words, a merged file's 14 pages in order, a signature that verifies, a password that is needed, recognised words). Whole-file tools must open the page read-only. `--origin` drives a running `npm run dev` |
| `npm run test:flows` | Chrome, driven end to end, for the screen's own flows: a tool chosen before a file opens on it, Add text's waiting box, a redaction applied from the panel (the words are gone from the page's text), Convert into a chosen folder, Split's page ranges, Merge, closing unsaved work, and a PDF or a picture dropped anywhere |
| `node scripts/evaluate-ocr.mjs <pdf> --truth "…" --rec <id>…` | per-model accuracy and each uncertain character's runner-up reads |

## Known gaps, most important first

1. **₦ is read as N or #** by every PP-OCR model. Retyping a recognised line
   then replaces the scan's ₦ with the misread letter. The general fix belongs
   in the engine: verify low-confidence characters against rendered lookalikes
   from the recognizer's own character set, and let the scan's pixels decide.
2. **Yoruba dot-below letters (ẹ ọ ṣ) and combining accents** appear in no
   PaddleOCR character set. (Typing them works: see "Letters a document's fonts
   do not have".)
3. **A family the font library does not have.** A letter the document's font
   lacks is set in the same family when the open font library carries it
   (fetched from Google Fonts when an edit needs it). A commercial family —
   Helvetica Neue, Futura, a design tool's licensed faces — cannot be served,
   so its missing letters come from a fallback face. The browser's Local Font
   Access API could reach the copy on the reader's own machine.
4. **A longer line on a scan grows to the right.** Recognised text is read as
   left-aligned, so a centred name retyped longer is no longer centred, and
   on the certificate "Alayande Quahhar Jr" runs over the border, the rule
   under it drawn on with it. A single centred line needs its alignment read
   from where it sits (the page's middle, the rule under it).
5. **Every draw re-parses the document.** `renderPdfPage` takes bytes, which
   is the same known limit as on the phone.
6. **The engine is built twice for every consumer.** The root crate declares
   `cdylib` and `staticlib` for the phone, so Cargo also builds those for the
   web crate and the OCR tests. That costs link time (the release WebAssembly
   build takes about 26 minutes) and hundreds of megabytes. Fix: move the
   phone's crate types into a thin wrapper crate. That changes the Android
   build, so it needs a device check.
7. **The screen still lacks** a strip of page thumbnails, zoom, and keyboard
   navigation between paragraphs. The engine's page-background calls have no
   page in the panel yet. The phone-width layout is a stopgap. A signature
   cannot be given a place on the page: the engine draws one in a rectangle
   (`SignatureAppearance`), but the Sign panel sends none, so every signature
   made here is invisible.
   Moving a paragraph carries the page's own pixels, which is exact for the
   drawing but coarse at its edges: the picture is the paragraph's box plus the
   0.12em margin the engine leaves round a cover, where the phone reads the
   actual ink. A letter reaching further than that is clipped while it travels;
   where it lands is unaffected.
8. **A producer's own kerning is not reproduced**, so an unchanged rewrite can
   drift under a point inside a word.
