# Features removed from the app while text editing is rebuilt

The app is text editing and nothing else for now. Everything below was working
UI on `master` at commit `29eac98` and was taken out of the app — not out of
the engine. **No engine capability was deleted.** Each row names the bridge
call that still exists, so putting a feature back is UI work against an API
that is already there and already tested.

Restore a screen with `git show 29eac98:app/lib/src/ui/<file>`.

## Why

Editing text on a page is the thing this app is for, and it was the thing it
did worst. Eighteen tools sat in front of a text editor that could not edit
text: four stacked bars took half the screen, the armed tool was whatever was
tapped last, and the two rows of controls under the page pushed the document
into the top half of a phone screen. Removing them is not a judgement about
the features. It is a judgement about what has to be right first.

## Tools taken off the page

| Tool | What it did | Engine call, still present |
|---|---|---|
| Highlight | Highlight over dragged region | `addPdfCanvasMarkup` (kind `highlight`) |
| Underline | Underline over dragged region | `addPdfCanvasMarkup` (kind `underline`) |
| Strike out | Strike through dragged region | `addPdfCanvasMarkup` (kind `strikeOut`) |
| Squiggly | Squiggly underline | `addPdfCanvasMarkup` (kind `squiggly`) |
| Note | Sticky note at a tap | `addPdfCanvasNote`, `addPdfCanvasReply` |
| Text box | Framed, wrapped text box with optional callout | `addPdfCanvasTextBox` |
| Draw (ink) | Freehand strokes | `addPdfCanvasInk` |
| Rectangle / Ellipse / Line / Arrow | Shapes from a dragged box | `addPdfCanvasShape` |
| Polygon | Tap-by-tap polygon, open or closed | `addPdfCanvasPolygon` |
| Stamp | Text stamp sized to its frame | `addPdfCanvasStamp` |
| Image | Insert a picture into a dragged box | `addPdfCanvasImage` |
| Link | URL or in-document page link | `addPdfCanvasUrlLink`, `addPdfCanvasPageLink` |
| Redact | Mark regions, then apply | `redactPdfDocument` |

The tool rail itself (`ToolGroup`: Comment / Draw / Insert / Protect), the
colour row and the stroke-width and font-size sliders under the page went with
them.

## Panels taken out of the tool centre

| Panel | File | What it did |
|---|---|---|
| Organise pages | `ui/panels/pages_panel.dart` | Rotate, crop, duplicate, delete, reorder, extract, split, merge, import |
| Comment | in `ui/editor_screen.dart` | Every mark in the document as a list |
| Fill & sign | `ui/panels/forms_panel.dart` | AcroForm fields field by field |
| Navigation | `ui/panels/outline_panel.dart` | Bookmarks, outline tree, named destinations |
| Document | `ui/panels/document_panel.dart` | Metadata, optimise, convert |
| Protect | `ui/panels/security_panel.dart` | Passwords, permissions, redaction, flatten |
| Accessibility | `ui/panels/accessibility_panel.dart` | Layers, tags, alt text, reading order |
| Scan & OCR | `ui/panels/ocr_panel.dart` | ML Kit recognition over scanned pages |
| Find & replace | `ui/panels/search_panel.dart` | Search, step through matches, replace |

Those files are all still in the tree, unreferenced. They compile; nothing
imports them.

## Also removed from the editor

- **Properties / inspector** (`ui/inspector.dart`) — geometry, colour, opacity,
  blend, crop, mask, z-order, group, lock for a selected object.
- **Form field shading on the page** — the blue wash over AcroForm widgets and
  tap-to-fill. `pdfFormFields` and the `setPdfForm*` calls are untouched.
- **Pages pane** — the thumbnail rail beside the page.
- **Object outlines for non-text objects** — images, paths and annotations are
  no longer boxed. Text blocks are, because that is the thing being edited.
- **Go Pro** in the editor's overflow menu. Nothing in the app is gated now, so
  there is nothing to sell from here; Settings still reaches the paywall.

`ProFeature`, `Pro`, the paywall, billing, consent and ads are all untouched —
no feature they gate is currently reachable, which is why the editor no longer
asks about them.

## What is left

Open a document, read it, edit its text, save it, share a copy. Undo and redo.
Go to a page. Crash recovery and recent documents, both unchanged.
