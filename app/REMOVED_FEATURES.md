# What the app reaches, and how it got there

**Status, 2026-09-18: nothing on this page is removed any more.** Every tool and
every panel listed below is reachable from the editor again. The file is kept
because the *reason* they were removed is worth remembering, and because the
table of tool-to-engine-call is still the quickest map of what the app can do.

## The history, in two paragraphs

The app was stripped to text editing on `29eac98`. Eighteen tools sat in front
of a text editor that could not edit text: four stacked bars took half the
screen, the armed tool was whatever was tapped last, and two rows of controls
under the page pushed the document into the top half of a phone screen. The
panels were taken out with them. **No engine capability was ever deleted** —
only the controls that reached them.

They came back on 2026-09-18, once editing worked. What came back with them is
the rule that stops it happening again: the tool row is built from
`ToolGroup.values` and the tool centre from `_Panel.values`, and
`ToolGroup.check()` — which a test calls — proves every tool in the enum is in
exactly one group. A tool or a panel that exists but cannot be reached now fails
the build or fails a test.

## Tools on the page

Armed from the row under the page, which is grouped: Edit, Comment, Draw,
Insert, Protect.

| Tool | What it does | Engine call |
|---|---|---|
| Select | Tap a paragraph to retype, drag to move, handles to re-wrap; the toolbar over it changes face, size, colour, weight, slant, lines, case, tracking, width, solidity, outline, superscript, alignment, line spacing and indent | `replacePdfCanvasTextBlockFormatted`, `movePdfCanvasTextBlock` |
| Add text | A new paragraph in a box you draw, in the colour under the page | `addPdfCanvasText` |
| Highlight | Highlight over dragged words | `addPdfCanvasMarkup` (`highlight`) |
| Underline | Underline over dragged words | `addPdfCanvasMarkup` (`underline`) |
| Strike out | Strike through dragged words | `addPdfCanvasMarkup` (`strikeOut`) |
| Squiggly | Squiggly underline | `addPdfCanvasMarkup` (`squiggly`) |
| Note | Sticky note at a tap | `addPdfCanvasNote` |
| Text box | Framed, wrapped text box | `addPdfCanvasTextBox` |
| Draw | Freehand strokes | `addPdfCanvasInk` |
| Rectangle / Ellipse | Shapes from a dragged box | `addPdfCanvasShape` |
| Line / Arrow | Both ends of a drag, the way round it went — the head is at the end the finger finished on | `addPdfCanvasShape` |
| Polygon | A closed shape from a freehand stroke | `addPdfCanvasPolygon` |
| Stamp | Text stamp sized to its frame | `addPdfCanvasStamp` |
| Image | A picture into a dragged box, at its own proportions | `addPdfCanvasImage` |
| Link | URL or in-document page link | `addPdfCanvasUrlLink`, `addPdfCanvasPageLink` |
| Redact | Mark regions; apply them from Protect | `redactPdfDocument` |

Every tool draws in the colour under the page, including the four marks and
new text, both of which used to ignore it. The colour is remembered per tool, so a highlighter and the
pen beside it keep their own. The row offers twelve; the palette button beside
them offers every hue at five shades.

A drag is previewed as the thing it will become — a line as a line, an arrow
with its head, a redaction as a black box, a picture as a labelled frame with
its size — and what was drawn stays on the page until the engine's own drawing
of it arrives, so nothing blinks out for the second a redraw takes.

Tapping the armed tool disarms it, back to Select. Tapping the armed family
puts every tool down and goes back to reading.

## Panels

Opened from the Tools button, which builds its list from `_Panel.values`.

| Panel | File | What it does |
|---|---|---|
| Organise pages | `ui/panels/pages_panel.dart` | Rotate, crop, duplicate, delete, reorder, extract, split, merge, import |
| Comments | in `ui/editor_screen.dart` | Every mark in the document as a list |
| Fill & sign | `ui/panels/forms_panel.dart` | AcroForm fields field by field |
| Navigation | `ui/panels/outline_panel.dart` | Bookmarks, outline tree, named destinations |
| Document | `ui/panels/document_panel.dart` | Title, author, subject, keywords, dates; watermarks, headers and footers, page numbers, backgrounds, optimise |
| Protect | `ui/panels/security_panel.dart` | Passwords, permissions, redaction, flatten |
| Sign | `ui/panels/signature_panel.dart` | Check the signatures on a document; sign or certify it |
| Accessibility | `ui/panels/accessibility_panel.dart` | Layers, tags, alt text, reading order |
| Scan & OCR | `ui/panels/ocr_panel.dart` | ML Kit recognition over scanned pages |
| Find & replace | `ui/panels/search_panel.dart` | Search, step through matches, replace |

A search run from Find & replace leaves a strip over the page with the match
count and next/previous, so stepping through results does not mean reopening
the panel for every one.

## The object panel

Selecting anything that is not a paragraph — a picture, a shape, a stamp, a
mark someone left — opens `ui/inspector.dart` beside the page: replace the
picture, fit it to its own proportions, describe it, set its box to the point,
recolour a mark, repoint a link, restack it, lock it, duplicate it, delete it.
About thirty engine calls.

It is a side panel on a screen wide enough for one (840 logical pixels or more)
and the end drawer everywhere else, with a bar under the page naming what is
selected and offering replace, duplicate and delete without opening anything.

Selecting is a tap with Select armed; a long press picks the object up, and it
moves, snaps and resizes by the same frame and handles a paragraph does. Until
2026-09-19 nothing on the page answered a touch except its text, and this file
listed the inspector under "still not reachable" — it had been in the tree,
compiling, imported by nothing, since the app was written.

## Still not reachable from the editor

- **Form field shading on the page** — the blue wash over AcroForm widgets and
  tap-to-fill. The fields themselves are reachable through Fill & sign.
- **Pages pane** — the thumbnail rail beside the page.
- **Object outlines for non-text objects** — images, paths and annotations are
  not boxed on the page before they are touched. They can be selected and
  moved; what is missing is the standing outline that says so. Text blocks have
  one, because that is the thing being edited.

Each of those is UI work against an engine call that exists and is tested.
