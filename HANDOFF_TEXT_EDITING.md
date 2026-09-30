# Handoff: OnePDF text editing

Last updated **2026-09-19**. The work is committed on `master` from 2026-09-17
on; read `git log` and `git status` before touching anything.

## What the user wants

The user tests on a physical phone (TECNO KL5, Android 14, arm64). They rated
text editing **0/10** at the start of this file and **9/10** on 2026-09-19.
Their instructions, most recent first:

0. **Enterprise-level text manipulation.** "Currently a user can only bold,
   italic, underline and strike… boost it massively. Things like change font,
   increase or reduce font size, a lot more text editing tools." Done — see
   the last round in this file.
1. **Make editing work.** "The current UI is fine, it is a prototype UI. I want
   the app to be functioning before changing UI." Do not redesign screens.
2. The previous session's direction — a **stationary page** with no scroll or
   zoom — was **not asked for** ("the previous agent did absolute nonsense, I
   didn't tell it that"). It has been reversed.
3. **OCR is next** and "one of the most important" parts. Scanned pages are text
   the user cannot yet edit; they should feed the same editor.
4. The app is text editing only for now (`app/REMOVED_FEATURES.md`). Do not put
   removed tools back until the user says editing is good.

## Why editing was unusable (diagnosed from code, confirmed on an emulator)

| Problem | Where |
|---|---|
| No finger scroll or zoom: the bottom of a tall page was unreachable and 10pt type was ~6px on a phone | `page_canvas.dart` (`NeverScrollableScrollPhysics`) |
| A paragraph was hit only within 2pt of its box; editing took two taps; the caret always went to the end | `page_canvas.dart` `_blockAt`, `_tap` |
| The inline editor clamped its font to ≥11px but its height to the block's, so text overflowed and scrolled inside a tiny box; it painted `colorScheme.surface`, which is dark in dark mode, under black text | `page_canvas.dart` `_inlineEditor` |
| Done/Cancel never appeared when a paragraph was opened by a tap, because the editor screen was never told | `editor_screen.dart` |
| A refused commit (a glyph the font lacks) closed the editor and **discarded the typed text** | `page_canvas.dart` `commitEdit` |
| Rewritten grey/coloured text came back **black** whenever the text was drawn inside a Form XObject (whole-page forms are common); a Separation tint `1 scn` was read as gray 1.0, i.e. **white** | `canvas.rs` form-text path never set colour; colour-space-blind `operation_color` |
| Rows of a table / receipt labels were grouped into one "paragraph" because their pitch is regular; rewriting one label re-flowed the whole column into a sentence | `blocks.rs` `group_lines` |

## What changed

### App (Flutter)

- `app/lib/src/ui/page_canvas.dart` — rewritten, same look:
  - `InteractiveViewer` (`constrained: false`, 1×–6×): drag scrolls, pinch zooms;
    the page re-renders sharper on rest (`_settleZoom`).
  - **Tap a paragraph → editor opens with the caret where the finger landed**
    (`caretOffsetAt`, from the engine's line boxes, measured and stretched to
    each line's real width). Touch slop is 12 logical px on screen (`blockNear`).
  - **Long-press** selects and drags to move; corner handles (44px reach) re-wrap.
  - The editor sits on the paragraph's first baseline, left edge, width and
    line pitch (`_typesetFor`, strut-forced), in the block's colour (black when
    unstated, not the theme's), with text scaling disabled, over a cover painted
    in the **page's own paper colour** sampled from the render (`paperColor`).
    One-line blocks grow the way the engine grows them (left/centre/right).
  - Small type is zoomed to be legible and the paragraph framed on open
    (`readingScale` + `matrixShowing`); `_followCaret` keeps the caret — or the
    whole editor when it fits — above the keyboard as you type.
  - After Done, the typed text stays drawn (`_pending`) until the engine's
    redraw for that edit arrives (`PdfSession.generation`), so the old text never
    flashes back.
  - A refused commit keeps the editor open with the text.
  - Add text: tap or drag with the tool (still the existing dialog).
- `app/lib/src/ui/editor_screen.dart` — `_replaceBlock` returns success;
  `onEditingChanged` drives the Done/Cancel bar; Back while typing commits
  instead of leaving; save, share, page change and Read/Edit stop if a commit is
  refused (`_finishTyping`).
- `app/lib/src/session.dart` — `generation`, bumped in `invalidate()`.
- `app/test/page_canvas_test.dart` (new) — 20 host tests for the arithmetic above.

### Engine (Rust)

- `src/codec/pdf/text.rs` — the text walk tracks fill colour and colour space
  (`g rg k cs sc scn`; Device*, Cal*, ICCBased by `/N`). Anything else — a
  Separation tint, Indexed, Pattern — is **unknown (`None`), never white**.
  `TextItem.fill` carries it, for text in forms too.
- `src/codec/pdf/canvas.rs` — both text paths take colour from `text_fill(item)`.
- `src/codec/pdf/blocks.rs` — `continues_paragraph`: a step over 1.9em is a line
  break only after running text (double spacing); two lines that each share their
  row with another column and are not running text are cells, never one
  paragraph. `body_pitches` samples only real line breaks.
- `tests/pdf_blocks.rs` — grey text survives rewrite+save; text in a form keeps
  its colour; a spot tint is never white; label/value rows at 26pt and 20pt stay
  eight blocks; a double-spaced paragraph stays one block.

## Verified

- `flutter analyze`: no issues. `flutter test test/page_canvas_test.dart`: 21/21.
  `dart format` clean on the two files written in full.
- `cargo test`: `pdf_blocks` 14/14, `pdf` 66/66, `pdf_canvas` 74/74.
  `rustfmt --check` clean on the four hand-edited Rust files.
- **Each new engine test was proven to guard its fix**
  (`scratchpad/reverse_checks.sh`): removing the form-text colour, restoring the
  colour-space-blind page walk, and letting regular spacing merge rows each turn
  its test red; the sources were restored byte for byte.
- On an Android 14 emulator at the phone's 720×1612 / 320dpi, round 1 (no engine
  fixes, first zoom code):
  - one tap on "Successful" opened the editor in place, caret mid-word where tapped;
  - retyped as "Reversed" → Done → the page redrew centred, same size, in the
    document's face; undo enabled;
  - the grey 11pt footer zoomed legible above the keyboard, but ran off both
    screen edges with its last line hidden.
- Round 2 (colour and table-row fixes, whole-editor framing):
  - label/value rows are separate boxes on the device;
  - the footer opened legible with all four lines visible and the caret on the
    tapped word, but a couple of letters were still cut at each edge → fixed with
    `readingScale`'s `nearly` tolerance and left-edge framing (21st test);
  - Back while typing: the first Back hides the keyboard, the second commits and
    stays on the page; the rewritten grey text is still grey.
- Round 3 tested nothing: after force-stops the app (correctly) showed its
  crash-recovery banner, which moved every home-screen tap target. Round 3b
  (`scratchpad/verify_round3b.sh`) avoids the home screen entirely: `pm clear`,
  copy the PDF into the app's cache with `run-as`, open it with a VIEW intent to
  its `file://` path. Results:
  - long-press selects a paragraph and draws its four corner handles;
  - the "Fee" label opens **alone**, zoomed legible above the keyboard; "incl VAT"
    typed after it widens the one-line cell rightwards; Done commits it as one
    grey line;
  - Save opens the system save-as picker with the file name filled in;
  - **bug found: dragging "Transaction Receipt" down one line re-wrapped it into
    two lines.** A block's box comes from the producer's glyph positions, but
    the rewrite measures with the drawing faces' widths, where a narrow word gap
    counts as a full space — so a line that filled its box measured wider and
    wrapped on a pure move. Concretely (`FaceResolver::advance`): a character
    the document's font maps is measured with that font's own widths, and a
    space the subset lacks or gives under 150/1000 is replaced by the standard
    face's space — wider than the gap the producer actually left. Fixed in `rewrite_text_block` (until a new width is
    asked for, the frame is at least as wide as each existing line measures);
    `moving_a_block_does_not_rewrap_it` reproduces it with a 3.4pt word gap
    placed from the engine's own measurement of the first word. With the fix
    disabled it fails at the after-move line count (not its precondition);
    restored, `pdf_blocks` 15/15, `pdf` 66/66, `pdf_canvas` 74/74 pass.
    **Emulator re-check (round 4: move, corner re-wrap, dark mode) was running
    at the time of writing.**

## Invoice audit (`examples/audit.rs`)

`cargo run --example audit -- <file.pdf> <outdir>` lists every block per page,
rewrites each editable block with exactly its own text, saves, reopens, and
renders `before-pN.png` / `identity-pN.png`. A faithful editor changes nothing
visible, so every difference is a defect. It lives in the main crate because the
old `tools/probe` crate resolves its own duplicate font crates and its debug
link failed (`LNK1140`, PDB too large).

Run on a cluttered invoice printed by Chrome and one exported by Word (both
generated this session in the scratchpad, not the user's files). The receipt
came through clean; the invoices did not:

1. A logo's white "NB" on the baseline of the address beside it joined that line;
   the rewrite set the initials into the address and reflowed it over the logo.
2. The grey italic note under a line item's name merged into the name's block.
3. Unit prices in a right-aligned column read as left-aligned.
4. **Grouping was unstable across edits**: pitch, row-sharing and margin evidence
   came only from unrewritten runs, so each edit shifted it — the Payment column
   collapsed into one block, the totals' amounts merged, a terms paragraph split
   in two, and edits failed with "that text has changed since it was selected".
5. Bank details and a signature block lost their deliberate line breaks.
6. An unchanged rewrite of right-aligned "INVOICE" / totals drifted a few points
   right (the move-rewrap fix widened frames from the left).
7. A rotated "PAID" stamp is four refused one-letter blocks (not fixed yet).

Fixes in `blocks.rs` (`different_type` fragment split, colour/face rule in
`continues_paragraph`, context lines for `body_pitches` / `mark_shared_rows` /
`margin_from`, `deliberate_breaks` + `first_word_width`, `align_columns`, the
right-aligned check in `alignment`, `is_running_text` raised to 20em and five
words) and `canvas.rs` (alignment-aware frame widening), each with a test in
`tests/pdf_blocks.rs`. `word_by_word_paragraph`'s first line was made as full as
its second, as wrapped text is; with room for the next word it would now read
as a deliberate break. **Test results, reversal checks and the re-audit were
running at the time of writing.**

## Editing text on a scan (new, keeps the scan)

Recognised words on a page that still shows its scan are now editable blocks.
Rewriting or moving one:

- `Document::replace_pdf_text_block` / `move_pdf_text_block` first call
  `scan_colors`: `PdfCanvas::scan_under_block` finds the upright image the page
  draws under the words; `embedded_image_rgb` reads it from the original bytes
  (JPEG through the `image` crate, Flate samples through `canvas_image_rgb`,
  sharing one `xobject_picture` reading with the preview);
  `sample_scan_colors` takes the paper as the commonest colour on a ring just
  outside the words and the ink as the most extreme third of the pixels inside
  that stand 60 luma or more apart from it — either side, so light type on a
  dark band works.
- `rewrite_text_block(.., scan)`: the words' runs are replaced by new runs in
  the standard face, at the block's size, in the sampled ink, over a
  `cover_element` — a one-pixel paper-coloured image stretched over the words
  (padded by 0.12em) — all one undo step. Without readable pixels the scan is
  taken as black on white (`ScanColors::PLAIN`).
- `blocks::is_block_text` admits invisible `OcrText`. (`OCR_TYPE_SIZE`, a fixed
  0.8 of the box height, is gone — see "Measured, not assumed" below.)
- **No bridge change**: the app's existing `replacePdfCanvasTextBlock` reaches
  this path, so no codegen. The installed `flutter_rust_bridge_codegen` is
  2.13.0-beta.5 while the bindings and runtime are pinned at 2.12.0; do not
  regenerate with it.
- App side: a "Recognise" banner in Edit mode for scanned pages
  (`editor_screen.dart`), Latin plus the device's script only, and recognisers
  reused across pages in `PdfOcrChannel.kt` (not yet compiled or run).
- Tests: `tests/pdf_scan_edit.rs` builds an image-only page (cream paper, navy
  words), applies recognition, retypes, checks the ink colour, renders the saved
  page to check the old words are covered in paper, and undoes. 3/3 pass, with
  `pdf` 66, `pdf_blocks` 27 and `pdf_canvas` 74 alongside. Writing them found
  two more bugs, both fixed:
  - recognised words ran together ("Invoicetotal"): recognition keeps the space
    between words outside their boxes, in `text_prefix` / `text_suffix`, which
    `Line::styled_text` now reads;
  - the save refused any change to a recognised word ("cannot faithfully erase
    the original letters…"). `edit.rs` now allows a *removed* recognised word
    whose whole width is spanned by opaque, non-underlay `solid-rgb` covers
    across its rows, together with any new recognised word lying inside it (the
    part a retype kept, below); any other change to one still refuses.

### Measured, not assumed (2026-09-14)

The user's own scan (a phone receipt, edited on the phone) showed ₦500.00 →
"N500.000", a retyped name set tiny and wrapping into the line below, and a
sliver of an old letter left beside a cover. The user asked for nothing
hardcoded: anything similar must edit as well. Everything below is read off the
scan's pixels or off the faces the rewrite draws with.

- **Size and baseline** (`recognised_type_box`, `reach.rs`): each character is
  drawn once in the face a rewrite would use and its ink measured (cached per
  face and character); a word's ink rows on the scan divided by its letters'
  reach give the type size, and the baseline sits below the ink bottom by the
  letters' descent. Stored as a type box (`top = baseline − size·ASCENT`).
- **Cover** grows to the ink the recognition box cut through
  (`ScanColors::ink_bounds`): across, to the first clean column (the cut letter
  ends there); up and down, to two clean rows (an i keeps its dot). Its 0.12em
  margin goes into paper only (`InkMask::clear_across` / `clear_down`), so a
  letter beside the words that recognition missed — the ":51" of a time read as
  "20:41" on the user's receipt — keeps every pixel.
- **Read off the page as drawn** (`Document::drawn_page`): paper, ink, size and
  type are read from the original page rendered by hayro (a 3M-pixel budget,
  2–6 px/pt), not from the embedded picture. An exported receipt drew its green
  amount as shapes over a watermark picture; read from the picture it came back
  black with the old digits showing (the user's phone screenshot).
- **Face** (`printed_type`): the block's longest recognised words (up to four)
  are drawn in all twelve standard faces (Helvetica, Times, Courier × regular,
  bold, italic, bold italic) and in the document's and device's default faces
  (`FontSet::default_faces` — on Android the first family, Roboto), with
  `writer::text_sample_pdf`. Each drawing of a word is stretched onto the scan's
  own pixels of it (`InkMask::ink_box`), split into letters at clean columns,
  and each letter laid over its scanned twin box to box and compared once the
  thinner is thickened to the other (`letter_overlaps`, `thickened_overlap`);
  the middle letter score is the face's shape. The family and lean with the
  best shape win; of that family, the heaviest face no thicker than the scan's
  strokes, thickened by the difference (`PdfCanvasElement::embolden`, written as
  a fill-coloured stroke, text rendering mode 2). Plain whole-word overlap had
  set the receipt's heavy sans amount in Times-Bold, which is why shape and
  weight are measured apart. Its width against the scan's gives the horizontal
  stretch, which
  travels in `BlockStyle::stretch` → `StyleFonts` → every advance; the writer
  fits each run to its box with `Tz`. A device face is named `+key`, and a
  style naming one draws what it can in it (`StyleFonts::own`).
  `set_run_stretch` recovers the stretch from runs an earlier rewrite set, so
  editing twice keeps the width. The stroke/size > 0.115 bold rule is only the
  fallback when no word can be drawn.
- **Underline and strikethrough** (`printed_rules`): thin bands under or
  through the first line where one run of ink crosses most of the words' width
  without reaching far past it, with more of the words' ink than the band. They
  are drawn again with each line's new words, in the ink, as solid images
  tagged with the block (`block_index`), removed and carried forward when the
  block is rewritten again.
- **Unchanged characters stay the scan's pixels** (`kept_scan_prefix`): the
  shared start of old and new text keeps its recognised words — whole words as
  they are, and a word cut short at the gap between its letters. The user rated
  this 9/10 on the phone; a word rule that redrew any changed word whole was
  tried (commit 17edc1d) and taken back at their request (9ca5ae6). The rest is
  laid out from where the kept ink ends — spaced by the kept line's own letter
  gaps — or, after a kept line break, as the block sets lines. Covers go only
  over what is removed. RTL text is never kept this way.
- **While typing** (`page_canvas.dart` `_inkAround` / `inkReach`): the editor's
  paper cover grows from the paragraph's box to the ink of letters the box cut
  through, read from the page render, as the engine's cover will.
- **Lone lines grow** along their row before wrapping when every line of the
  block stands alone (lines = paragraphs): right-aligned text to the left as far
  as the text before it (`room_to_the_left`).
- A kept block's separator after the last kept word is dropped when the new text
  follows straight on (else "|8141" read back as "| 8141"), and its frame is set
  where the text stands. Settled (framed) blocks now count as column evidence in
  `blocks::align_columns`, so retyping one cell no longer re-aligns its neighbour.
- Replay tool: `examples/scanedit.rs <pdf> <words.tsv> <outdir> find=>replace…`
  applies recognition from a words file, retypes, lists blocks before and after,
  and renders `before.png`/`after.png`. The user's files stay in the scratchpad,
  never the repo.
- Tests (`tests/pdf_scan_edit.rs`) build scans from real type rendered by hayro
  (`scan_of`) and check: kept pixels unchanged under a misread; a word cut where
  its letters part, with the removed letter covered and the save allowed; a lone
  right-aligned line growing left; bold and 80%-width type recognised; a deleted
  space staying deleted; a cover keeping off letters recognition missed.
  `tests/pdf_blocks.rs` checks the column evidence.
- Verified 2026-09-14: every part above has a reversal check (scratchpad
  `run_keep_reversals.sh`: keep, word_rule, lone_line, printed, paper_pad,
  columns — each undone makes its test fail, sources restored byte for byte;
  undoing `printed` also fails the cover test, since type set at the wrong width
  reaches the unread letters). Shaping's reversal passes too. Full suite 38/38
  binaries, `cargo clippy --all-targets -D warnings` clean, `flutter analyze`
  clean. Replayed edits on the user's scan read back exactly as typed, with the
  scan's unread ":51" intact.

## The phone's OCR failure (fixed; checked on a release build and on the phone)

- **Symptom:** tapping Recognise on the phone showed "PDF OCR failed: Attempt to
  invoke virtual method 'java.lang.Class java.lang.Object.getClass()' on a null
  object reference". Debug builds on the emulator never showed it.
- **Cause:** R8 full mode (the default since AGP 8; this project is on AGP 9.0.1)
  kept ML Kit's registrar class names, because the manifest names them, but
  removed their no-arg constructors, which ML Kit calls reflectively:
  `CommonComponentRegistrar`, `VisionCommonRegistrar`, `TextRegistrar` — read
  from `app/build/app/outputs/mapping/release/usage.txt`. No text component was
  registered, and the null surfaced as that NPE. Same trap as the earlier
  WorkManager launch crash.
- **Fix:** `app/android/app/proguard-rules.pro` keeps `<init>()` on every class
  implementing `com.google.firebase.components.ComponentRegistrar`. The channel's
  catch in `PdfOcrChannel.kt` now logs the whole trace (`Log.e("PdfOcr", …)`);
  before, only the message crossed the channel and a phone failure could not be
  placed.
- **Checked:** a release APK (arm64 + x64) installed on the emulator recognised
  the synthetic scanned invoice (banner gone, word boxes drawn); the same APK
  installed over the phone's old one (`adb install -r`, data kept) recognised it
  in about 15 s with nothing in the crash buffer.
- **Testing a release build:** it is not debuggable, so `run-as` cannot reach its
  cache and a `file://` VIEW intent into its external files folder was ignored.
  Open documents through the app's own "Open a PDF" picker, tapping by visible
  text from `uiautomator dump` — `scratchpad/ocr_release_picker.sh` (emulator)
  and `scratchpad/ocr_phone.sh` (phone: never uninstalls, puts the synthetic
  document in Downloads only for the run and deletes it after).
- The phone's home screen shows "OnePDF closed with unsaved work" for a
  `Scanned.pdf` from before the fix. It is the user's; it was left alone.

## Any character, from the fonts the device already has

**The user's rule:** never special-case the example in front of you. Typing ₦
into an amount was refused; the fix is for any character, not for ₦.

- `src/codec/pdf/fontset.rs` (new):
  - `FontSet` — fonts registered with the document (newest first), then the
    device's. `for_char` (first face with a glyph), `for_text` (first face with
    all of a string), `covers_each`, `by_key`.
  - `SystemFonts` — on Android, read from `/system/etc/font_fallback.xml` or
    `fonts.xml`: the default family, then the unnamed fallback families, in the
    configuration's order, each as its regular face. A face is read the first
    time a character reaches it, once per process; one that will not parse
    (colour bitmap emoji, a restricted licence) is passed over. **Off Android
    there are none**, so tests never depend on the machine;
    `SystemFonts::install` supplies them for a test or a tool.
  - `Hint` — kana or hangul in the text prefers a face tagged `ja`/`ko` for Han
    characters Chinese and Japanese share.
  - `SaveFonts` — one per save: encodes every fallback run through that face's
    subset and writes each used face once.
- `src/codec/pdf/embed.rs`:
  - `EmbeddedFont::parse_face` reads one face of a `.ttc`; `Outlines` records
    TrueType, CFF or CFF2; `key()` names a face (`PostScriptName`, `-N` for a
    collection face).
  - **Subsets, not whole programs** (`FontSubset`, via the `subsetter` crate that
    `optimize.rs` already used). Glyphs are numbered in the order a save first
    draws them and the subset is built from the same numbering. TrueType goes out
    as `CIDFontType2` + `FontFile2` + `CIDToGIDMap /Identity`, CFF as
    `CIDFontType0` + `FontFile3 /OpenType`; CFF2 is converted to TrueType. Names
    carry a six-letter subset tag. Before this, every save embedded the whole
    program — twenty megabytes for a CJK face — and a CFF font was written as
    TrueType, which no reader accepts.
- `canvas.rs`: `FaceResolver` asks the set per character; a run drawn from it is
  named `+<key>` beside the existing `@<StandardFace>`. `edit.rs`: a page records
  `fallback_fonts` (key, resource name `TitanUnicode`, `TitanUnicode1`, …); text
  named `+key` is drawn with that face, other text outside WinAnsi with the first
  face that has all of it. Annotations name their face by key
  (`PlannedAnnotation::fallback_font`). `export.rs` and `writer.rs` encode through
  a `FontSubset`; `write_text_pdf_with_fonts` serves created PDFs.
- **Bug found while checking the pixels, fixed:** `embedded_text_scale` returned a
  fraction where `Tz` takes a percentage, so text in any registered or embedded
  font was written at `1 Tz` — a hundredth of its width — since before this work.
  It extracted perfectly and drew as hairlines; no test looked at pixels. The
  retyped-line test now counts columns of ink.
- The app no longer registers anything on open; its "pick a font" prompts
  (Add text, inspector) now only appear when no font on the phone has the text.
- Tools: `examples/currency.rs <pdf> <outdir> <text> [--font f]…
  [--android-fonts dir]` inserts any text before every amount, saves, reopens
  and draws; `examples/fontdump.rs <pdf>` lists each CID font's descendant,
  `W`, program kind, tables and glyph count, and the `Tf`/`Tz` around its use.
  `scratchpad/android_fonts/` holds the emulator's `/system/fonts` and
  `fonts.xml` (150 faces) for running the engine against Android's real list.
- Tests: `tests/pdf_font_fallback.rs` (choice order, registration, one-face
  strings, the Han hint, collections, the Android configuration's order, a line
  retyped in two extra scripts that saves two small subsets, reads back and draws
  wide, a refusal naming the character) and `tests/pdf_system_fonts.rs` (its own
  binary, because the device's fonts are set once per process). New fixtures
  `titan-hebrew.ttf`, `titan-cjk.ttf`, `titan-collection.ttc`.
- **Fixture trap:** `make_fixtures.py` under Python 3.14 does not reproduce
  `titan-sample.pdf`, `titan-xrefstream.pdf` or `titan-damaged.pdf` byte for
  byte (zlib output differs). After regenerating, `git checkout` those three.
- Colour emoji cannot be embedded as outlines.

## Right-to-left text and shaping (done; guarded by reversal checks)

Checked with the Android font set: Hebrew and Arabic drew left to right, and
Arabic letters unjoined. The spec is `tests/pdf_rtl.rs`: the Hebrew fixture
draws alef tall and bet short, so the rendered page shows draw order; before
the change it measured heights `[34, 14, 14]` (drawn left to right).

- `src/codec/pdf/bidi.rs` (new; `unicode-bidi = "0.3.18"`, already in the lock):
  `has_rtl`, `paragraph_is_rtl`, `line_levels`, `visual` (reorder a
  single-direction run; its own inverse), `mirror_runs` (rule L2 on positions).
- Rewrite (`canvas.rs` `order_for_reading`): after `reflow::lay_out`, each line
  is split where the bidi level changes and every right-to-left stretch is
  mirrored in place. **Drafts stay in typed order**, so the save draws them in
  typed order.
- Save (`edit.rs`): each run's glyphs go down in visual order
  (`bidi::visual`); re-encoding an existing run's text does the same.
  `/TitanTextBlock` gains `/TitanWord` — the run's place in typed order.
- Reading: extraction's `lines()` sorts runs by x, so `word_index` alone is
  visual order. `push_element` turns each run's text back into typed order;
  the `TitanTextBlock` reader restores `/TitanWord` into `word_index`; and
  `blocks.rs` `Line::reading_order` reads a line holding right-to-left text in
  `word_index` order when all its runs come from one saved block line. Other
  lines keep left-to-right order, unchanged.
- Shaping (Arabic joining, Indic reordering, marks, GSUB ligatures) is wired
  in: `src/codec/pdf/shape.rs` — one `cosmic-text` font system per face, shaped
  at size 1000 so lengths are thousandths of an em. `edit.rs` `fallback_text`
  writes the shaped glyphs when every glyph id is real (else the per-character
  map), and `canvas.rs` `shape_fallback_widths` gives drafts their shaped
  widths before `order_for_reading`. Layout glyphs are sorted by x, so a
  right-to-left run still reads back in typed order. Guarded by
  `tests/pdf_shaping.rs` (a GSUB ligature fixture) and `tests/pdf_rtl.rs`.

## Every text modification, kept through an edit (2026-09-17)

**What the user saw.** They opened a Canva CV in the browser build and retyped
five things. Every retyped paragraph came back in Helvetica: the name lost its
weight and its letter spacing, the headings lost theirs, the italic dates and
the bold subheadings went regular. Their words: "some text are not bold, im
sure italic wont work too, underline, middle line and every text modification
— my app should be able to know and work with … make sure it will understand
every word and their modifications", and: improve the engine for the phone too.

**The root cause.** Canva — like Figma, Illustrator and plenty of others —
draws a whole page inside one Form XObject. A run inside a form names its font
in the *form's* resources, and the canvas only ever looked fonts up in the
*page's*, so `font_name` was dropped for every such run (`canvas.rs`
comment: "which the page's font table knows nothing about"). With no font,
a rewrite fell to `StandardFace::Helvetica` — not even
`StandardFace::resembling` — and `text_blocks` reported every block as
regular, upright and sans, whatever it was.

### Fonts are named across the document, not per stream

- `text::font_key` names a font the way the whole document knows it: `"12 0 R"`
  for a font that is an object (almost all), `"7 0 R/F1"` for a dictionary
  written straight into some object's resources. `TextItem::font_key`,
  `PdfTextRunStyle::font_key`, `PdfTextBlock::font_key`.
- `PdfCanvas::source_fonts` is now one map for the document, by key, filled
  from `PageText::fonts` — so a run in a form resolves like any other.
- A rewrite names the font it sets text in `=<key>`; the writer
  (`edit::document_font_use`) installs that very font object in the page's
  resources under `TitanDoc…`, reusing the page's own name for it when it has
  one. `@` is still a standard face and `+` a fallback face.

### What the face is, read from the font's own program

`face.rs` (new) reads what a face says about itself, because names and
descriptors lie: Canva writes `/Flags 4` and no `/FontWeight` for every face it
embeds, and `CenturyGothic-Bd` says nothing that contains "bold".

- sfnt: `OS/2` (weight class, width class, italic and oblique bits, PANOSE,
  family class), `post` (slant, fixed pitch), `head.macStyle`, `name`
  (typographic family first).
- CFF: the Top DICT (`FamilyName`, `Weight`, `ItalicAngle`, `isFixedPitch`).
- Type 1: the cleartext dictionary.
- Then the descriptor, then the name (`face::name_style`, which reads `Bd`,
  `It`, `SemiBold`, `Arial,Bold`, `ArialBold`, and knows "gothic" is a sans —
  the old code read "century" as a serif).
- Parsed once per document, cached in `PdfDocument::face_style` /
  `font_program`.

`Font::weight_class`, `is_bold` (600 and up), `is_italic`, `is_serif`,
`is_fixed_pitch` and `family` all come off that.

### The document's own font draws characters the document never used

Canva embeds nearly whole fonts (Poppins Regular: 1017 glyphs, its own cmap)
and declares widths and `/ToUnicode` only for what it drew. So the `T` of a
typed "TEST" *is* in the file's Poppins SemiBold.

- `Font::program` holds the embedded TrueType program when its codes can be
  followed to glyphs: a composite font through `Identity-H`/`-V` with an
  identity `CIDToGIDMap`, or a simple TrueType font.
- `Font::drawing_map` is what can really be drawn: the encoding's codes less
  any whose glyph the program lacks — **this also fixed an old bug**, where a
  subset with `WinAnsiEncoding` claimed every Western character and wrote text
  that drew as nothing — plus every other character the program has, under its
  glyph number.
- `OS/2.fsType` is respected: a face licensed preview-and-print only is not
  drawn with beyond what the document already used (`EmbeddedFont::allows_editing`).
- The save declares what it drew: `SaveFonts::declare` collects the new codes,
  `edit::declare_font_codes` writes the widths (from the program's `hmtx`) into
  `/W` or `/Widths` and a new `/ToUnicode`, and replaces the font object so
  every page that draws with it agrees. Nothing already declared changes.
- A font with no object of its own cannot be given new codes
  (`declared_drawing_map`).

### Everything else a run carries

`PdfTextRunStyle` on every text element, read in `text.rs` and applied in
`canvas::apply_source_run_style`:

| What | Where it comes from | How a rewrite keeps it |
|---|---|---|
| Letter spacing | `Tc`, or the even gap a producer sets each glyph with (`measured_letter_gaps`, median over letter pairs of one style) | `Tc` written; layout adds it per character; the space after a line's last letter is not measured with the line (`reflow::lay_out_with`) |
| Word spacing | `Tw` | `Tw` written |
| Justification | the full lines' word spaces against the paragraph-ending lines' (`blocks::stretched_to_edge`) | `reflow` stretches every typed space, so a double space opens twice as far |
| Rise | the run's baseline against its line's | the run is set off the line by it |
| Horizontal scale | `Tz`, and any text matrix that scales across more than up | `Tz` written (`set_run_stretch`) |
| Render mode and outline | `Tr`, `RG`, `w` | `Tr`, stroke colour and width written; fill-and-stroke in one colour stays `embolden` |
| Opacity | `ca` through `gs` — including inside a form, which the page's own walk never sees | the element's own graphics state |
| Underline, strikethrough | thin level paths under or through the words (`lines_drawn_with`), a rule across the column excluded | drawn again under the new words that carry them, as filled rectangles (`rule_element`), the old ones removed |
| Repeated spaces | the text itself | two or more spaces are written after the word, so the text reads back with all of them |

### Blocks: what the file says, over what the layout suggests

- **Tagged structure.** A paragraph whose lines share a marked-content id is
  one paragraph (`TextItem::structure`, `blocks::continues_paragraph`), however
  its lines sit beside another column — which is what split the CV's left
  column into four blocks. Only a shared id joins; a different one says nothing.
- **Text boxes say left.** A line that starts at the origin of a space the page
  moved there is left-aligned in its box (`TextItem::anchored`,
  `PdfTextBlock::left_anchored`), so a line that merely sits near the middle of
  the page is not read as centred — which is what grew "me@quahhar.com yo"
  leftwards over its icon.
- **Growing text stops at what is beside it.** `obstacles_beside` and
  `row_limits`: an icon, a picture or a rule on the row, but not a band the
  text sits inside.

### What an editor is told, and what it asks for

- `PdfTextBlock::spans` (`PdfTextSpan`): for every stretch of the text, its
  font key, family, weight, slant, serifs, pitch, size, colour, letter and word
  spacing, horizontal scale, rise, underline, strikethrough, fill, outline and
  opacity. Offsets are UTF-16, as everything crossing the bridge is.
- `replace_pdf_text_block_formatted(ids, text, formats)` with
  `PdfTextFormat { start, end, bold, italic, underline, strikethrough }`:
  `None` leaves a property as the text around it has it. `canvas::apply_formats`
  → `restyled`: the document's own face of that weight and slant in the same
  family (`document_sibling`), else the same face thickened (`embolden`) or
  slanted (`skew`), else a standard face — the only way to take weight or slant
  *off* a face that is drawn with it.
- `pdf_document_font_program(id, key)` hands out the embedded TrueType program,
  so a host can show text in the document's own font.

### The editors

- **Web** (`OnePDFWeb/web/src/app/RichEditor.tsx`): the paragraph is a
  `contenteditable` box filled from its spans — each word in its own face
  (loaded through `documentFonts.ts` and `FontFace`), weight, slant, spacing,
  rise, colour and decoration — with a B/I/U/S bar above it. It reads back what
  it shows (`readEditor`) and sends text plus formats. Enter inserts a line
  break in the paragraph, not a new block; pasted text arrives as plain text.
- **Phone** (`app/lib/src/ui/rich_text.dart`): `RichTextController` keeps, per
  UTF-16 unit, which span it belongs to and what formatting is switched on over
  it, carries that through edits, and builds the field's spans. Its formatting
  buttons sit in the bar that already said Done and Cancel. Document fonts load
  through `document_fonts.dart` and `FontLoader`.
- `app/lib/src/rust` and `src/frb_generated.rs` were regenerated with
  **flutter_rust_bridge_codegen 2.12.0** (the pinned runtime version), installed
  with `cargo install flutter_rust_bridge_codegen --version 2.12.0 --root <dir>`
  rather than over the 2.13.0-beta on the PATH.

### Verified

- `tests/pdf_text_style.rs` (new, 20 tests) builds pages the way the producers
  that break this build theirs — text in a form, one glyph at a time, an
  embedded subset that says nothing about its weight — and checks each of the
  above end to end, through a save and a reopen, with pixels where pixels are
  the question. New fixtures: `titan-text.ttf`, `-bold`, `-italic`, `-preview`
  (`make_fixtures.py build_text_font`; the older fonts regenerate byte for byte).
- **Every one of those tests was proven to guard its fix**: `reversals.py` in
  the scratchpad undoes each fix in turn, runs its test, and restores the file
  byte for byte — all 17 turn red without their fix.
- The CV, rewritten paragraph for paragraph with its own text
  (`examples/audit.rs`) and compared pixel for pixel: **7.1% of pixels differed
  before, 0.205% after**, and every block reads back exactly as before.
  `examples/retype.rs` replays the user's five edits; `examples/runs.rs` prints
  every run's position, spacing and state.
- `cargo test` (all binaries), `flutter analyze` clean, `flutter test` 40/40
  (5 new for the controller), `npm run typecheck`, and `npm run test:browser`
  — which now also sets a paragraph bold and reads it back bold.

### Left undone, deliberately

- **Kerning.** A producer's own kerning is not reproduced, so an unchanged
  rewrite can drift under a point inside a word. The remaining 0.2%.
- **A true subset with no glyph for a typed character** still falls to a
  standard face, so one letter of a word can be in another face. The fix is a
  family source — the device's fonts on the phone, a served catalogue on the
  web — matched by `face::FaceStyle` family, weight and slant. `FontSet` has
  no family lookup yet.
- **CFF programs** are read for their face but not drawn with beyond what the
  document declared (`Font::program` is TrueType only), and no font is handed
  out for preview.
- Nothing above has been run on the phone: the app analyses, its tests pass,
  and no APK has been built or installed since.

## Not yet verified

- Long-press move, corner re-wrap, Add text, Back while typing, a refused commit
  keeping text, dark mode, pinch zoom and re-render sharpness, on the phone.
- A release APK with font fallback, the `Tz` fix, shaping, RTL and the measured
  scan editing, on the phone. The phone was disconnected when this was written;
  the APK installed there has the OCR fix but predates the rest.
- The app's flow changes (view flies back to where it was after an edit closes;
  entering Edit on a scanned page starts recognition) are analyzer-clean but not
  yet run on a device.

## Known limits, deliberately not addressed yet

- A paragraph that grows does not push content below it down (PDF has no flow).
  Decide with the user: clamp, warn, or shift blocks below.
- The editor previews in Roboto/Noto Serif/monospace, not the document's font, so
  line breaks while typing can differ slightly from the engine's result.
- Every edit re-encodes the whole document and redraws the page.

## Environment traps (this machine)

- **D: stopped responding** mid-session (directory listings hang). Keep builds,
  AVDs and caches on C:. Git Bash `df` walks every mount and hangs too — use
  `powershell "(Get-PSDrive C).Free"`.
- **C: is nearly full.** Two builds and a test run died with "no space"
  (`os error 112`). `app/build/rust_lib_one_pdf_editor/build/<triple>` holds
  ~2GB per Android ABI; the i686 and armv7 caches were removed this session
  (the phone is arm64).
- **Background "exit code 0" is the trailing `echo`.** Read the `EXIT=` line the
  command printed, as the last handoff also warned.
- Emulator: AVD `OnePdfPhone` (C:), started with
  `emulator -avd OnePdfPhone -no-window -gpu swiftshader_indirect -memory 2048`.
  It is slow; Android's own "System UI isn't responding" dialog appears — tap Wait.
  Drive it with adb (`input tap`, `screencap`); open files through the app's
  "Open a PDF" picker (Downloads). A stuck `qemu` from an AVD on D: could not be
  killed.
- Several `java.exe` processes on this machine are not builds; do not kill Java
  wholesale.
- **Do not place text in a test PDF from hand-computed font metrics.** A
  standard-14 font with no `/Widths` extracts at half an em per glyph
  (`font.rs`, `MissingWidth` fallback), not at Helvetica's real widths, so a
  second word placed from AFM numbers landed inside the first one's box and the
  two read as one word — which failed the move test's *precondition* and made
  its first reversal check meaningless. Read the first run's bounds from the
  engine and place the next relative to them, and make every reversal check
  report the failing line, so a broken fixture cannot pass for a guarded fix.
- `cargo test --test a --test b` stops at the first failing binary; add
  `--no-fail-fast` or the later suites silently never run.
- The phone's documents are the user's personal receipts. Test with synthetic
  PDFs (e.g. print an HTML receipt with headless Chrome) unless the user points
  you at a file.

## Probe tools (`tools/probe/`)

A standalone crate depending on the engine by path. Build it with
`CARGO_TARGET_DIR` on a drive with room. From `tools/probe/`:

```bash
cargo run --release --bin blocks    -- <file.pdf> [pages]  # detected paragraphs per page
cargo run --release --bin colors    -- <file.pdf>          # colour/font per block and run
cargo run --release --bin blockedit -- <file.pdf> <outdir> # rewrite, narrow, save, reopen; before/after PNGs
```

Look at the pictures yourself; a green test run did not catch the colour bug.

## OCR: what is there today (read, not yet changed)

- **Unreachable.** The only caller of `PdfOcrCoordinator` is
  `ui/panels/ocr_panel.dart`, which the strip-down unhooked. A scanned PDF opens
  and nothing can be done with its text.
- **Wired natively.** `PdfOcrChannel.kt` and `pdf_ocr.dart` share the channel
  name `com.tensoractivity.titan/pdf_ocr` (inherited from Titan); `MainActivity`
  registers it. ML Kit text recognition v2 models for Latin, Chinese,
  Devanagari, Japanese and Korean are **bundled** (`build.gradle.kts`), so it
  works offline.
- **Slow by construction.** `recognizeScannedPages` defaults to all five scripts,
  and the channel runs one full ML Kit pass per script per page, creating and
  closing each recognizer every time (`recognizeScript`). Five recognitions a
  page on a phone. Detect the script once (Latin first) or reuse recognizers.
- **Recognised text is not editable where it lands.** On an Original-mode page it
  is locked ("belongs to pixels"). The engine's only route to editing is
  `convertScannedPdfPageToEditableBlank`, which **drops the scan**. The editing a
  user expects keeps the scan, covers only the retyped words with the paper
  colour, and sets new text over them — the editor already samples paper colour
  (`paperColor`) for exactly this.
- Engine calls available: `pdfOcrPlan`, `applyPdfOcr`, `clearPdfOcr`,
  `persistPdfOcrLayer` (invisible searchable layer, keeps the scan),
  `convertScannedPdfPageToEditableBlank`.
- **Recognition has to run before any edit.** `PdfCanvas::apply_ocr` refuses a
  document with undo/redo history or user edits ("save and reopen the exact PDF
  bytes first"). In the app, offer it as soon as a scanned document opens.
- Recognised words become `OcrText` elements that are **invisible**, carry **no
  colour**, sit on top of everything (`z_index` from `i32::MAX / 4`), and take
  `font_size` = the word box's height — which includes ascenders and
  descenders, so it overstates the type size by roughly a quarter. A retyped
  word sized from that would come out too big.
- **There is no page-content filled-rectangle primitive.** The canvas can add
  text, images, ink strokes, whole-page backgrounds, watermarks and annotations
  (`add_shape_annotation` is an annotation, which floats above the page and
  does not belong in content). Editing text on a scan while keeping the scan
  needs a new engine operation: a paper-coloured cover over the recognised
  words plus the new text at a size and ink colour measured from the scan, as
  one undo step.

## Moving a paragraph (2026-09-17)

The user asked for drag and drop: "moving around block of texts, so we can move
it anywhere". Both front-ends now do it, against the engine call that was
already there (`movePdfCanvasTextBlock` → `Document::move_pdf_text_block` →
`rewrite_text_block` with new bounds, which keeps a scan's paper and ink too).
**No engine or bridge change was needed**, so the phone and the browser share
the behaviour rather than each inventing one.

- **It travels as itself.** A paragraph picked up is drawn from the page's own
  pixels — its type, its colour, a scan's own ink — moved under the finger, with
  the page's paper colour left where it was lifted from. Before, only a thin
  rectangle followed the finger, which on a phone reads as nothing happening.
  The phone grows the lifted area to the ink of letters the box cuts through
  (`_inkPoints`, the editor's own cover rule); the browser pads by the 0.12em
  margin the engine leaves round a cover.
- **It lines up as it passes.** An edge or a centre coming within 8 logical
  pixels of another paragraph's — or of the page's edges and middle — takes its
  place exactly, and the line it took is drawn across the page. The rule is the
  engine's own `snapped_delta` (`canvas.rs`), ported to each front-end, so what
  the finger sees and what the save writes agree: nearest anchor/guide pair
  wins, nothing moves further than the tolerance.
- **It stays on its page.** Text carried over the edge would be unreachable, so
  the frame is kept inside the page; a guide the edge pulled it back off is not
  drawn.
- **The view follows it.** Held near the edge, the page scrolls under it
  (`edgePush`), so a paragraph can be carried from the top of a page to the
  bottom when only part of the page is on screen.

Where it lives:

- `app/lib/src/ui/page_canvas.dart` — `dropPlace` / `DropPlace` and `edgePush`
  are top-level and pure (`@visibleForTesting`); `_pickUp`, `_scrollAtEdge`,
  `_panBy` and `_OverlayPainter._paintCarried` are the moving parts. Long-press
  picks up, as before; the selected frame can also be dragged straight away.
- `OnePDFWeb/web/src/app/drag.ts` — the same two functions in TypeScript, with
  the sign of `edgePush` following `window.scrollBy` rather than a transform.
  `OnePDFWeb/web/src/app/PageView.tsx` carries the paragraph; a **mouse** drags
  it straight away (4px slop, and the click that follows is swallowed), a
  **finger** picks it up after a 450ms press — a finger that moves first was
  scrolling, and the browser keeps that gesture. Once it has been picked up, a
  non-passive `touchmove` listener stops the window scrolling instead.

Checked:

- `flutter analyze` clean; `flutter test` 59/59, of which 25 are new
  (`page_canvas_test.dart`: lining up on each edge and centre, the nearest of
  two, nothing beyond the tolerance, rows and columns apart, the page's middle,
  kept on the page top and right, no guide for an edge the page pushed back, a
  paragraph wider than its page, and seven for `edgePush`).
- `npm run typecheck` clean; `npm test` 35/35, of which 19 are the same cases in
  TypeScript — the two front-ends are checked against one specification.
- `npm run test:browser`: Chrome drags a paragraph 34, 61 across the page, sees
  the paragraph itself drawn under the pointer mid-drag, and the engine reports
  it at exactly 34, 61 afterwards; undo puts it back and redo moves it again.
- **Not yet run on the phone.** Everything above is host tests and Chrome.

## Next steps, in order

1. With the phone connected and unlocked (never bypass a PIN; ask), install the
   release APK with `adb install -r` (never uninstall or clear data), open the
   user's Scanned.pdf through the app's picker, and redo the three edits from
   their screenshots: ₦500.00 → ₦500.000, "Edited : AYOKUNLE ALAYDE", and
   "PalmPay |8141u883522". Compare with `examples/scanedit.rs` output. Leave the
   user's "closed with unsaved work" recovery banner alone.
2. Re-check on the phone: long-press move, re-wrap, Add text, Back while typing,
   a refusal keeping text, the view returning after an edit, and recognition
   starting on entering Edit.
3. Only two weights exist to match a scan against (Helvetica, Helvetica-Bold).
   A medium-weight scan gets the nearer one; matching against the device's own
   families (Roboto's weights on Android) would be closer — the same drawing
   comparison in `printed_type` extends to any face `FontSet` can load.
4. Then image editing (drag, drop, insert, remove), which the user named as the
   next area — in both front-ends, as moving now is.
5. Check moving on the phone: pick a paragraph up, carry it to the edge and let
   the page scroll under it, line it up with its neighbours, drop it, undo.

---

# Round: the tools around the text (2026-09-19)

The user tested the app with the tools back and reported the list below. Every
one of them was in the Flutter app, not the engine: `add_pdf_canvas_shape`
already takes a line's two ends the way round they are given and draws the head
at `to`, `add_pdf_canvas_markup` already takes a colour, and `inspector.dart`
already spoke to about thirty element calls. The app was throwing that away.

| What the user saw | What it was |
|---|---|
| "Highlight should provide many other colors" | `_addMarkup` wrote one of two constants and ignored the colour row entirely (`editor_screen.dart`) |
| "Line will draw rectangle before rendering line after" | `_OverlayPainter` drew every dragged tool as a stroked rectangle in `colorScheme.primary` — which, the app being seeded from `0xFFB4262A`, is the "red rectangle" |
| "The arrow is only facing south east" | The canvas normalised the drag to a `Rect`, whose corners are sorted, then rebuilt `from`/`to` from `left,top`→`right,bottom`. Every arrow pointed the same way whichever way the finger went |
| "The drawn shape will disappear and reappear — 1sec" | The preview was dropped on release and the page takes about a second to redraw. Typed text already had `_pending` for exactly this; marks had nothing |
| "Drawing only provides one color" | Ink and shapes did use the row, but the *preview* was the theme accent, so a pen set to blue drew a red line and turned blue a second later |
| (2e, found while fixing) | A flat line was silently discarded: `_draftEnd` required `width > 8 && height > 8`, and a horizontal line's box is no points tall |
| (2e, found while fixing) | A marked redaction region was drawn by nothing at all — held outside the document, so no page render shows it, and the only sign it existed was a number in a snackbar |
| "I should be able to deselect from those buttons… then read mode" | Nothing put a tool down. `ChoiceChip.onSelected` re-armed the family it was already on, and the tool row had no way back to Select |
| "Image is so unusable… I should be able to select anything" | Nothing on the page answered a touch except its text. `inspector.dart` had been in the tree, compiling, imported by nothing, since the app was written |
| (3b, found while fixing) | `add_pdf_canvas_image` fills exactly the bounds it is given, so a box dragged by hand squashed every photograph put into it |

## What changed

### `ui/tools.dart`

- **`DragBox`** — both ends of a drag, not the rectangle between them. `rect`
  and `bounds` sort the corners for the tools that fill a box; `start`/`end`
  hand the ends to the engine unchanged; `length` measures a line.
- **`ToolGesture.segment`** — Line and Arrow. `isDragged` covers rectangle and
  segment, `isSegment` says which, `isPlaceholder` names the five tools whose
  contents are chosen after the frame is drawn.
- `Tool.markColor` is gone. `defaultColor` (yellow for a highlighter, red for
  the three pen marks, null for everything else) seeds the colour row;
  `markOpacity` keeps a highlighter translucent.

### `ui/common.dart`

- `colorShelf()` — every Material hue at five shades plus a greys row, built
  from the swatches rather than typed out. `showColorPicker` is that as a
  sheet, reached from a palette button at the end of `ColorRow`.
- A colour chosen from the sheet is shown at the front of the row, so the row
  can always show what is armed.

### `ui/page_canvas.dart`

- `_draft` is a `DragBox`. `worthDrawing(tool, box)` decides whether a drag
  says enough: a length for a segment, a box for a box.
- **`_Drawn` and `_keepDrawn`** — the afterglow. The handler is awaited (a
  picture waits for the file picker), and whether the session's `generation`
  moved says whether anything landed. If it did, what was drawn stays on screen
  until `_onPageImage` sees a render for that generation. Six-second timeout so
  a redraw that never lands cannot strand a drawing.
- `_paintTool` draws a line as a line, an arrow with its head at `to`, an
  ellipse as an oval, a redaction as the black box it becomes, and a
  placeholder as a dashed frame labelled with the tool and its size in points.
  All of it in the tool's own colour and width, passed in as `markColor` and
  `strokeWidth`. `_paintStroke` and `_paintMarking` take their colour as an
  argument so the live drag and the afterglow cannot diverge.
- `redactions` — this page's marked regions, drawn.
- **Selecting anything.** `_elementAt` hit-tests and takes the topmost
  non-text, non-form hit (smaller wins a tie). A tap selects it, a long press
  picks it up. `_dragBlock`/`_dragElement`/`_dragFrame` generalise the drag, so
  snapping, edge-scrolling, the carried pixels, the frame and all seven handles
  are the same code for a paragraph and a picture. A paragraph goes to
  `onBlockBounds` (re-wraps), anything else to `onElementBounds`
  (`transformPdfCanvasElement`).
- `fitWithin(box, aspect)` and `imageShape(bytes)` — a picture's own
  proportions, centred in the box that was drawn. `imageShape` reads the
  header through `ui.ImageDescriptor`; the pixels are never decoded.

### `ui/editor_screen.dart`

- `_toolColors` — a colour per tool, so a highlighter and the pen beside it
  keep their own. `_addMarkup` uses it.
- `_onDrawRectangle(Tool, DragBox)`; the shape case passes `box.start`/
  `box.end` straight through.
- `_setElementBounds` keeps the selection, unlike a paragraph's move: the panel
  beside the page is showing that object.
- **The object panel.** `Inspector` beside the page at 840 logical pixels or
  more, the scaffold's end drawer below that, with `_selectionBar` under the
  page naming what is selected and offering replace / duplicate / delete.
  `_afterObjectEdit` prunes the selection to what the engine says still exists.
- `_disarm` (tap the armed tool) and `_putToolsDown` (tap the armed family →
  reading).
- `_placed` arms Select and selects what was just put down, for the five
  placeholder tools — a picture used to land and be unreachable.

### `ui/inspector.dart`

- "Fit to the picture", from `fitWithin`, offered only when the box is not
  already that shape.
- `_AltText` — a picture's description, which is what a PDF has instead of a
  name. Joined to the canvas element by page and resource name, because
  `setPdfContentAltText` is keyed by structured-content id.

## Checked

- `flutter analyze` clean. `flutter test` 102/102 — 21 new, and `dart format`
  clean on every file it was already clean on (`inspector.dart` was not, and
  reformatting it would bury the change; the blocks added to it are).
- **Each new test was proven to guard its fix**: restoring the
  `width > 8 && height > 8` rule turns the flat-line tests red; making
  `fitWithin` return its argument turns the two proportion tests red; putting
  Line and Arrow back on `ToolGesture.rectangle` turns the direction test red.
  The sources were restored from copies each time.
- **Not run on the phone.** Everything above is host tests.

## Next steps

1. On the device: draw a horizontal line and an arrow pointing up-left; check
   the preview matches what lands and that neither blinks out. Highlight in
   three colours. Tap a picture, move it, replace it. Tap the armed family and
   confirm the page goes clean.
2. The same fixes in `OnePDFWeb` — the two front-ends are meant to be checked
   against one specification, and none of this round has reached the browser.
3. Non-text objects still have no standing outline before they are touched, so
   what can be selected is not visible until it is. `REMOVED_FEATURES.md`
   lists it with the rest of what is not reachable yet.

## Building the APK on this machine (2026-09-19)

Two failures that are the machine, not the code:

- **C: at 0 bytes.** The release build dies with "There is not enough space on
  the disk (os error 112)", and `flutter test` then cannot write its harness
  and fails at "Failed to load <test>.dart" inside `error_handling_io.dart`.
  Cargo also reports `STATUS_ACCESS_VIOLATION` from rustc alongside the real
  message, which looks like a compiler crash and is not one. The repo's
  `target/` was 12.3 GB on its own; the user's instruction is **`cargo clean`
  before a big build** rather than asking what to delete.
- **A stale `GeneratedPluginRegistrant.java`.** The release build fails with
  `package dev.flutter.plugins.integration_test does not exist`. The file is
  generated and gitignored, and an earlier debug or integration-test run left
  `integration_test` in it; a release build excludes dev-dependency plugins
  from the Gradle classpath, so the reference will not compile.
  `.flutter-plugins-dependencies` already says `"dev_dependency":true`, so
  deleting `app/android/app/src/main/java/io/flutter/plugins/GeneratedPluginRegistrant.java`
  is enough — the next build writes a correct one. Do not `flutter clean` for
  this: it also throws away the aarch64 Rust build, which is 18 minutes.

## The same round in the browser (2026-09-19)

The user reported the same faults on the WASM build: *"im seeing all these too
on WASM"*. They were the same faults, in the same shape, because `PageView.tsx`
and `page_canvas.dart` were written from one specification — the browser had
every one of them, plus one the phone did not: **no colour control at all**.
Every mark was drawn in a colour written into its tool in `tools.ts`.

### What changed, alongside the phone

- **`web/src/app/tools.ts`** — `ToolGesture` gains `segment`; Line and Arrow
  take it. `DragBox`, `boxRect`, `boxLength`, `isDragged`, `isSegment`,
  `isPlaceholder`, `markOpacity`, `worthDrawing`: the same model the phone's
  `tools.dart` has, so `tools.test.ts` — which reads `tools.dart` and compares
  — keeps passing. It failed the moment the phone changed, which is what it is
  for.
- **`web/src/app/palette.ts`** (new) — the twelve colours the phone offers, and
  a generated shelf of every hue at five lightnesses. Generated, not typed: a
  hand-written palette is one with gaps in it. The shortlist is identical
  across the two front-ends; the shelf offers the same spread rather than
  byte-identical swatches, because Flutter has Material's swatch table and the
  browser does not.
- **`web/src/app/PageView.tsx`** — `markColor`, `strokeWidth` and this page's
  `redactions` come in as props. `Drafting` draws a dragged tool as what it
  will become — a line as a line, an arrow with its head at the end the pointer
  finished on, an ellipse as an oval, a redaction as a black box, a placeholder
  as a dashed frame with its tool and size on it. `Afterglow` and `keepDrawn`
  hold what was drawn until `drawnVersion` passes the version it was drawn
  over. The shape case passes the drag's own ends to `addPdfCanvasShape`.
  `imageShape` + `fitWithin` keep a picture's proportions.
- **`web/src/app/App.tsx`** — a colour per tool, a width slider, the shelf, and
  the two levels of putting a tool down.
- **`web/src/app/styles.css`** — the dashed placeholder frame and its label,
  the redaction box, the colour controls.

### One thing the live run found that no unit test would have

Arming a family armed its first tool. With the armed tool now toggling off,
clicking the tool you actually wanted put it straight back down — tap **Draw**,
it arms Freehand, tap **Freehand** because that is what you came for, and the
pen goes away. Opening a family now shows its tools without arming one, on
**both** front-ends (`App.tsx` and `editor_screen.dart`).

### Checked, in a real browser on this machine

`web/scripts/try-marks.mjs` (`npm run test:marks -- <file.pdf>`) starts the dev
server, drives Chrome, and reads the result back out of the *document* — the
saved `/L` and `/LE`, or `pdfCanvasPage`. It reaches the engine by importing
the module the app imports, so the app carries nothing for its sake. Against
the user's own CV, all fourteen checks pass:

- an arrow dragged up and to the left: `/L [446.6 513.8 208.4 694.3]`,
  `/LE [/None /ClosedArrow]` — head left of and above its tail;
- a dead flat line is stored, y 423.5 at both ends;
- a highlight comes back `#e91e63`, the colour the row was set to;
- the rectangle is drawn in 12 of the 16 frames after the pointer lifts, and in
  none of the frames where the page was redrawing was it missing;
- a 2:1 picture lands 119.1 × 59.6, and the frame comes down after it.

**Each was proven to catch its bug.** Restoring the sorted-corner endpoints
turns the arrow red with its head at (446.6, 513.8) — pointing south-east,
exactly what the user saw. Restoring `colorOf(spec.color)` turns the colour
check red with `#ffeb3b`, the hardcoded yellow. The sources were restored from
copies each time.

`npm run typecheck` clean, `npm test` 70/70 (11 new), `npm run test:browser`
all checks passed — text editing, moving, formatting, saving and OCR are
unaffected.

## The user's own file, through the audit (2026-09-19)

`cargo run --release --example audit -- "<the CV>.pdf" <outdir>` on the
annotated CV they sent: **35 blocks, 35 after save and reopen**, so grouping is
stable across an edit. Rendering before and after an identity rewrite differs
in **0.33% of pixels, in 7 regions**, every one of them a line of text whose
word spacing tightened — "Prof. Olatunji", "Mr Ogunlana", "Project supervisor",
"Machine Learning professor", "Bachelor of Science", "Adekunle Ajasin
University", the last line of the About Me paragraph, and the `/` in the phone
number. Nothing else on the page moved, including every annotation.

That is the known word-gap defect (a gap the producer drew is re-measured with
the drawing face's own space), and it is in the engine, not in this round's
work. It is worth fixing next: it is visible at 100% on a CV, which is exactly
the kind of document this app is for.

## Typed text was smeared across its box (2026-09-19, found on localhost)

The user ran the browser build themselves and reported three things. One was a
real and old defect, one is a gap in the engine's API, and one was not a bug.

### Added text took the shape of the box it was drawn in

Add text, type "Demo Test", and it came out huge and stretched across the
width of the drag. Move it, and it snapped to its own shape. The user:
*"instead of making a nonsense text in the first place, make a good and big or
small sized text depending on the box size and stick with it"*.

**Cause.** `edit.rs` draws every run with a horizontal scale (`Tz`) computed by
`fit_text_scale`, so the glyphs exactly fill `element.bounds.width`. For text
read from a document that is not a hack but the whole point — the box came from
the producer's own glyph positions, so the scale lands on 100% and the original
spacing is reproduced. For text somebody has just typed, the box is whatever
rectangle they dragged, so the letters were stretched to fill it. A move went
through `rewrite_text_block`, which sets each run's box to what it *measures*,
so the text snapped back — the move was the thing that was right.

**Fix**, all inside the existing API (no bridge change):

- `PdfCanvas::drawn_text_width` — the width a string draws at a size, in the
  face this canvas would write it with, using the same width model
  `fit_text_scale` measures against (standard-14 by `Font::drawing_width`, an
  embedded face by `EmbeddedFont::advance`).
- `PdfCanvas::measured_text_bounds` — anchored at the drawn box's top left, as
  wide as the text measures, one line tall. The size shrinks only to keep the
  line on the page.
- `add_text_element` uses it, so a new run's box is a measurement like every
  other run's, `Tz` comes out 100%, and moving it changes nothing.
- The size now comes from the **height** of the drawn box, clamped 6–96pt:
  `newTextSize` in `app/lib/src/ui/tools.dart` and
  `OnePDFWeb/web/src/app/tools.ts`, checked against each other by
  `tools.test.ts`. The box's width cannot say anything about size any more,
  because the text takes its natural width.

Tests: `added_text_takes_its_own_width_rather_than_the_box_it_was_drawn_in` and
`added_text_shrinks_rather_than_running_off_the_page` in `tests/pdf_canvas.rs`,
both proven to go red with the old line restored. `pdf_canvas` 76,
`pdf` 66, `pdf_blocks` 40, `pdf_font` 29, `pdf_annotations` 21 — all pass.

### Colour could not reach added text

Closed — see “Text manipulation, the full set” at the end of this file.

### Navigation was working

The user deleted "ABOUT ME" from the Navigation panel and the heading stayed on
the page. Checked live: the CV carries 30 bookmarks its producer generated from
its headings; deleting that one took the list to 28 (the entry and its child)
and left the text alone, which is correct — a bookmark is a table-of-contents
entry, not the content. Neither panel said so, so both now carry a line that
does (`Panels.tsx`, `outline_panel.dart`).

## Text manipulation, the full set (2026-09-19)

The user rated the app 9/10 and asked for one thing: a paragraph opened for
typing — or a box drawn with Draw → Text — could only be made bold, italic,
underlined or struck through. "Boost it massively, have enterprise level
manipulation… change font, increase or reduce font size, a lot more text
editing tools."

Everything below is one mechanism end to end: `PdfTextFormat` gained a field
per property, every one of them optional, and both front-ends drive the same
list. A control added to the engine is a control both editors can offer
without any new plumbing.

### What a stretch of text can be told to be

`PdfTextFormat` (`blocks.rs`) — a property left `None` is one the rewrite never
touches, so the text keeps the face, size, colour and spacing it had:

| property | what it does |
|---|---|
| `bold`, `italic` | as before: the document's own face of that weight or slant where it has one, the face thickened or slanted where it does not |
| `underline`, `strikethrough` | as before, now drawn at the size and in the colour the text *ends up* rather than the one it started at |
| `font_family` | a family from `PdfCanvas::available_fonts`. Resolved in `face_for_family`: the document's own font of that family in the style wanted, then its nearest style, then a standard face by family (`StandardFace::family_named` — Arial reaches Helvetica, Times New Roman reaches Times), then a registered font (`FontSet::registered_named`). A family nothing answers to is **ignored**, never guessed at |
| `font_size` | points, 0.5–1440 |
| `color` | the ink |
| `letter_spacing` | tracking, in points; negative sets letters tighter |
| `horizontal_scale` | condensed or extended, 0.05–10 (`BlockStyle::stretch`, written as `Tz`) |
| `rise` | points off the line. A superscript is this plus a smaller size, which is how both editors build one |
| `opacity` | 0–1 |
| `outline_width`, `outline_color` | a stroke round the glyphs (render mode 2); width 0 takes it off again |

`PdfTextLayout` carries the paragraph as a whole — `alignment`, `line_height`,
`first_line_indent` — and rides along on the same call, so retyping a
paragraph, recolouring one word and centring the block are **one undo step**.

Two behaviours are deliberate rather than mechanical:

- **The pitch follows the type.** Unless a line height is asked for outright,
  `frame.line_height` is scaled by the ratio of the block's largest size before
  the formats to its largest size after. Type set twice as big needs its lines
  twice as far apart; without this, enlarging a paragraph piled its lines on
  top of each other.
- **Word spacing is not offered.** `Tw` reaches single-byte codes only, and a
  rewrite writes composite fonts, so the value would apply once and be lost at
  the next edit. Letter spacing round-trips (it is recovered from geometry by
  `measured_letter_gaps`) and is the control a word processor actually has.
  Making word gaps durable means measuring them the way letter gaps are
  measured, which touches the frame-width rules this file warns about twice —
  worth doing, not worth bundling into this.

### A bug this found: a word set big swallowed the space beside it

`Line::spaced` asked whether a gap was a word space by measuring it against
`prior.size.max(run.size)`. Set one word of "plain words here" to 24pt and the
12pt space beside it is 0.14 of the *larger* em — under the fifth-of-an-em bar
— so the paragraph read back as "plainwordshere". The yardstick is now the
**smaller** of the two: a space between two runs is drawn in one face or the
other, and the narrower one's space is the narrowest it can be. Every one of
the 40 engine test binaries still passes.

### Colour can reach added text now

The gap this file recorded below ("Colour cannot reach added text at all") is
closed. `add_pdf_canvas_text` takes `color: Option<PdfCanvasColor>`, threaded
to `PdfCanvasElement::color`; unstated is still the PDF default, black. Both
front-ends pass the colour under the page, the way every other tool does.
`new_text_is_written_in_the_colour_it_was_asked_for` guards both halves.

### The phone

- `rich_text.dart` — `Formatting` is now a record of **changes**, every field
  nullable, and null means "as the page draws it". A paragraph opened and
  closed again sends nothing; a word made bold sends bold over that word.
  Sending the whole paragraph's formatting back would hand the engine its own
  reading of the page as if a person had asked for it. `ResolvedFormatting` is
  page + changes, which is what the toolbar shows and what the field draws.
  `uniform` returns null where a selection is not all one way, which every
  control shows as no value.
- `restyled` asks what would actually be sent, not whether a control was
  touched — so switching bold on and off again spends no undo step, and
  `commitEdit` now fires on formatting alone. **Before this, a paragraph made
  bold without a letter being typed closed with the change thrown away**:
  `commitEdit` returned early whenever the text was unchanged.
- `text_toolbar.dart` (new) — the row under the page while a paragraph is
  open: font, size (− 12 +), B I U S, colour, alignment, and ⋯ for the rest in
  a sheet (superscript/subscript, letter spacing, width, solidity, outline,
  case, line spacing, first-line indent, clear formatting). The row scrolls;
  the sheet re-reads its target on every rebuild, so each tap shows.
- `page_canvas.dart` — `changeFormat`, `formattingNow`, `uniformFormat`,
  `blockLayoutNow`. `_styleFor` and `_typesetFor` read the *pending* pitch and
  alignment, so realigning a paragraph moves the text under the caret at once
  rather than only after Done.
- Size steps are a ratio (1.15), not a point: a point is a tenth of 8pt type
  and a seventieth of 72pt type.
- `app/test/rich_text_test.dart` — 21 tests on the change contract, the
  steppers, superscript's size arithmetic, clear formatting, layout and case.

### The browser

- `RichEditor.tsx` — the same controls, read back out of the DOM. Each run
  rendered from the page carries `data-span`, and `read()` compares each text
  node's computed style against the span it came from, emitting only the
  difference. Four properties a browser has no styling for (`--pdf-scale`,
  `--pdf-rise`, `--pdf-outline`, `--pdf-outline-color`) are kept as custom
  properties, because a value recovered from a transform matrix or a `top` in
  pixels comes back a little different every time.
- `applyStyle` wraps the selection in a styled span and strips the same
  properties from spans inside it, so a second use of a control does not fight
  the first. With nothing selected the style waits in an empty span holding a
  zero-width space, which `read()` drops — the browser's own "what I type next
  is bold" behaviour, for the controls `execCommand` has no command for.
- A font can be added from the machine (`registerPdfFont`), which the browser
  could not do at all before.

### A second bug, found by reversing a test rather than by writing one

The browser check "typed text keeps the formatting put on it" was written for
text typed past the end of a paragraph. **Reversing the fix left it green** —
Chrome puts typed characters inside the run they were typed against, so that
path never lacked a reference. The check guarded nothing.

Rewritten to the case that really has none — select all, retype, then italic —
it failed *with* the fix in place. Nothing of the page's own is left, so every
character was compared against `null` and read as "no change": **formatting put
on a wholly retyped paragraph was thrown away.** What such text is compared
against is now the block's own dominant style (`lookOfBlock`), which is exactly
what the engine falls back to when a character has nothing to inherit. The
check now fails when the fallback is removed and passes when it is restored.

The phone never had this: it records what a person changed rather than reading
it back out of a rendered tree, so a change is a change whatever the text
around it did.

### A hanging indent now hangs

`PdfTextLayout::first_line_indent` takes a negative, and `reflow.rs` no longer
clamps the indent at zero in either `break_rows` or `place`: a negative one
starts the first line left of the frame and gives it that much more room, the
way a list item's marker hangs. Nothing about existing documents changes —
`blocks::alignment` only ever reports a positive indent or none, so the clamp
was unreachable for anything read off a page. Guarded by
`a_negative_indent_hangs_the_first_line_out_to_the_left`.

### The Text box tool's own style, on the phone

The user named "Draw → Text box". That tool writes a **FreeText annotation**,
not page content, so the paragraph toolbar does not reach it — its look is
`PdfAnnotationStyle`, which carries colour, fill, opacity, border width and
font size. The inspector offered **only the colour row**, so a text box could
be recoloured and nothing else, though the engine has always done the rest.

It now carries all five: text size (stepped by the same 1.15 ratio), solidity,
border width, and a background colour that a long press clears again.
`_setAnnotationStyle` takes one property and keeps the other four, because the
engine's call replaces the whole style and a control that forgot one would
quietly undo its neighbours.

The browser has no element inspector at all yet, so this half is phone-only.
Its text *editing* toolbar is complete; its annotation styling is not.

### Verified

- Engine: `cargo test` — 43 binaries, 708 tests, 0 failures. Among them
  `pdf_text_style` 32 (11 new), `pdf_canvas` 78 (2 new) and `reflow` 10
  (1 new). `rustfmt --check` clean on every file touched.
- Phone: `flutter analyze` clean, `flutter test` 122/122 (23 in
  `rich_text_test.dart`).
- Browser, in real Chrome (`npm run test:browser`, against a wasm build of
  this engine): a paragraph is set in Courier at 20pt in `#cc0022` with
  tracking, committed, and **reopened** — so what is checked is what the
  engine wrote into the document, not what the browser was told to show. The
  run also proves the font list reaches the standard faces. All checks pass;
  `npm run typecheck`, `npm test` (72) and `npm run codegen:check` are clean.
- APK: `flutter build apk --release --target-platform android-arm64` builds
  clean, 69.3 MB, at `app/build/app/outputs/flutter-apk/app-release.apk`. Not
  run on a device: none was attached.

**A trap worth knowing:** an earlier `flutter build apk` exited 0 and produced
an APK while cargokit’s Rust build had *failed* — Gradle packaged the previous
`.so`, so the APK ran the old engine. Read the build log for `SEVERE`; do not
trust the exit code. The APK above was checked that way (no `SEVERE` lines).

**Also worth knowing:** the link step needs several gigabytes of free space on
C:. Out of room it fails as `LNK1180` or `LNK1140` — which reads like a PDB
size limit rather than a full disk. `cargo test` from a cleared `target/`
wants about 8 GB.

---

# Round: the audit before design (2026-09-23)

The user asked for a thorough audit before the UI goes to a designer for web and
mobile — "try everything; if anything is not looking right, fix it" — tested
**in the browser, on localhost, against the WebAssembly build**, with their own
CV (`me@quahhar.com (4) (2).pdf`, a Canva export: one page, 35 paragraphs, the
whole page inside one form).

How it was tested: the repo's browser suites, plus a scratch probe that starts
its own Vite server, drives Chrome, runs engine calls through the app's own
module, and takes screenshots at each step. **A long-running `npm run dev` that
has hot-reloaded hands a fresh `import("/src/app/services.ts")` a second engine
with no documents** — start a server of your own for a driver.

## What was wrong, and what was done

| Found | Where | Now |
|---|---|---|
| A producer's even tracking of a few thousandths of an em was dropped as "rounding", so every rewritten CV line came back ~1pt wider (0.172% of pixels in an identity rewrite) | `canvas.rs` `measured_letter_gaps` | Kept when above what width tables resolve (1.5‰ em) *and* the pairs agree on it (`tracking_is_real`). The CV rewrites at **0.004%**, one spot left (below) |
| Helvetica's widths were a hand-typed table with ~45 wrong entries: **i j l at 278 not 222**, é ê ë 611, ì í î ï 556, Æ, Í–Ï, Ò–Ö, © ® ° and more. Everything the engine sets in Helvetica had loose spacing; "Akínọlá" had a hole after í | `font.rs` `helvetica_width` | All 12 standard faces regenerated from Adobe's Core14 AFMs (also fixed @ in Helvetica-Bold/Oblique, € in 5 faces, '5' and ø in Helvetica-BoldOblique). `helvetica_advances_are_its_obliques` holds them together |
| One word drawn in three faces ("Olúyẹdé": Poppins, Helvetica for ú é, a fallback for ẹ) | `canvas.rs` `FaceResolver` | `settle_substitutes`: everything a style's own font lacks goes to **one** face that has all of it — the resembling standard face if it can, else the first fallback that can |
| Shaped fallback text lost its GPOS placement: the grave of Ọ̀ sat inside the O, kerning pairs were dropped | `shape.rs` read hitbox `x`/`y` only; `edit.rs` wrote one `Tj` | `shape.rs` adds cosmic-text's `x_offset`/`y_offset`; `edit.rs` `placed_show` writes `TJ` adjustments and `Ts` rises only where a glyph is off the pen |
| Page text and form text were keyed together by operator index, so a page operator could take a form's text (a stray "t" joined the address after a save) or lose its own | `canvas.rs` `text_by_source` | Only the page's own items are keyed; form items are walked separately |
| **Web could not type ₦ or Yoruba at all** ("cannot be drawn by … any font on this device") | no fallback fonts off Android | `web/fonts.json` (14 Noto faces, pinned commit + SHA-256), `npm run fonts`, `engine/src/fonts.rs` `installFallbackFonts`, and `SystemFonts::from_loaders` in the engine. Each face is fetched synchronously by the worker the first time a character needs it |
| Web editor re-wrapped **17 of 35** CV paragraphs the moment they opened (browser adds tracking after the last letter; razor-thin fits) | `RichEditor.tsx` box = page box | `widestLine` sizes the box to the widest page line as the browser draws it (measured on an invisible clone), grown on the free side |
| Web editor text sat 1.6–7.3pt below the page's and drifted 0.66pt a line | CSS line boxes, app font as strut, kerning on | `firstBaseline` shifts the text onto the page's baseline; the editor takes the paragraph's dominant face; `font-kerning: none`, no ligatures (the engine applies neither) |
| Opening a paragraph and clicking away **rewrote it**, dirtied the document and spent an undo step (it sent `fontFamily: "OnePDF Document 2"`) | `lookOf` read the browser's internal family name | `familiesOf` maps it back; a commit with nothing changed cancels. The font menu now names the real face |
| Web caret always started at the beginning of the paragraph | — | Placed where the click landed (`caretAt`) |
| Switching app or tab mid-edit committed/closed the paragraph; typing on return went nowhere or into a fresh editor | `onBlur` | Ignored while `document.hasFocus()` is false |
| Changing the title/author rewrote the file and reopened it: **undo history, unsaved mark and save location lost**, drawings became page content | both apps' properties panels | `set_pdf_canvas_metadata`: a canvas edit (`CanvasState.metadata`, merged, undoable, written as an update after the pages' by `write_pdf_info`). Both apps. The phone also gained `refreshAfterEdit`, so Undo is right after bookmark edits too |
| A paragraph that grows draws over what is below it, silently | PDF has no flow | Both apps now say which paragraphs it ran into (`collisions.ts` / `collisions.dart`, same cases in each). Nothing is moved: dots, rules and bullets beside text would be left behind |
| Web hint said "drag across words to mark them" for every tool | `App.tsx` | Follows the armed tool's gesture |
| Phone editor measured a one-line paragraph's growth in the plain style, not its document face and tracking; no widest-line measure | `page_canvas.dart` | `RichTextController.spansOver` + `_widestLine`, the same rule as the web |
| `audit.mjs` could not run (re-clicked open groups; `pagesAtSave` undefined; counted rather than named marks; fixed waits) | harness | Fixed; it now also checks the title is an ordinary edit, and reports the one drawing gap as `GAP` |

## Verified

- Engine: `cargo test --release`: **43 binaries, 716 tests, 0 failures**;
  `cargo clippy --all-targets` clean; `rustfmt --check` clean on every file
  touched. New tests: tracking (2), Helvetica widths (1), fallback loaders (1),
  one substitute face, raised marks, page-vs-form keys, metadata in an open
  document. **Every one was proven to guard its fix** by undoing the fix and
  watching it fail (scratchpad `reversals.sh`, sources restored byte for byte).
- New fixture `tests/fixtures/noto-sans-marks.ttf` (20 KB Noto Sans subset with
  its GSUB/GPOS; OFL text beside it; how it was cut is in `make_fixtures.py`).
- CV identity rewrite (`examples/audit.rs` + pixel diff): **0.004%** (was 0.172%).
  `examples/retype.rs` takes `--fonts <dir>` to give the engine a directory of
  fallback faces (the web app's `public/fonts`), as a browser or phone has them.
- Web: `npm run typecheck` clean, `npm test` **78/78**, `codegen:check` clean,
  `npm run test:browser` all pass (now also types `Olúyẹdé paid ₦500 at Ọ̀dà`
  and requires it back exactly), `npm run audit -- --pdf <CV>` all pass,
  `npm run test:marks -- <CV>` all pass. The CV editing session (retitle,
  lengthen, rename, date, Yoruba address, delete) passes 3 of 3 runs.
- Phone: `flutter analyze` clean, `flutter test` **131/131**. Bindings
  regenerated with flutter_rust_bridge_codegen **2.12.0**.
- **Not run on the phone**: no device was attached.

## Left undone

1. **A designed gap after a space closes up on rewrite.** The CV draws
   "5423", a space, then jumps 4.8pt to "/". The text reads one space, so a
   rewrite sets one. The only remaining identity-rewrite difference (85 px).
   Fix direction: carry such a gap as the space run's own spacing — but not on
   justified lines, whose gaps are the justification.
2. **A drawing is page content after a save**: still on the page, selectable
   and deletable, but the Comments panel no longer lists it. Needs a tag the
   writer puts round user drawings and the reader restores — not `origin`,
   which the writer uses in five places to decide how to emit an object.
3. **Live preview can differ from the engine by one word at a line end** when a
   line is within ~0.3pt of its box: the PDF's declared widths and the font
   program the browser draws differ by that much. The committed result is the
   engine's.
4. **A refresh after an edit costs ~0.5 s on the CV** (page model 130 ms,
   paragraphs 34, encode 109, render 193): every draw re-encodes and re-parses.
5. CJK faces are not in `fonts.json` (several MB each; a serving decision).
6. Everything phone-side is host-tested only.

# Round: every PDF the user sent, edited every way (2026-09-24)

The user asked: test with every PDF they have sent, make sure no error message
is ever shown and the engine handles everything; and, about their certificate
("the Diploma", `Documents\Blue and White Modern Traditional Completion
Certificate.pdf`): the name's font was recognised but a retype did not come out
in it — is that because the engine lacks the font?

**The certificate is a picture.** OnePDF made the PDF from a 2000×1414 image
(Producer `Titan`, one image, no text, no fonts). The name is found by OCR and
retyped words are drawn in a face the engine has: for a scan, the twelve
standard faces and the device's default (`printed_type` in `canvas.rs`). The
name is **UnifrakturMaguntia** (free, OFL, 88 KB; compared letter by letter
against the scan): no blackletter face exists to pick, so the retype came out
in Helvetica. See "Left undone" 1.

## How it was tested

- `examples/sweep.rs` (new): per file, every paragraph gets every edit an
  editor sends (retype, lengthen, ₦ + Yoruba, shorten, bold, italic,
  underline+strike, size/colour/tracking, rise/outline/opacity/scale, layout,
  every offered font, move, delete; bullets get marker edits), each undone and
  checked; then everything at once, save, reopen, read back, add a paragraph.
  `--fonts <dir>` installs fallback faces (use the web's `public/fonts`, as the
  apps have fonts); `--ocr <words.tsv>` replays a recognition result on the next
  file and writes the layer at save as the web app does. A run without
  `--fonts` reports refusals no app shows.
- Live in Chrome on localhost (scratchpad `cert-live.mjs`, `web-sweep.mjs`):
  the certificate opened, recognised with PP-OCRv6, the name clicked and
  retyped; both CVs with every paragraph clicked, typed into and committed.
- Files: the certificate, the Canva CV, both Okoh CVs (LibreOffice, Word), the
  research proposal (Word, 12 pages), Rizqua Brand Identity (Figma, Type3
  fonts), the W-9, `Desktop\mail.pdf` and the mail-tester report (mPDF).

## What was wrong, and what was done

| Found | Where | Now |
|---|---|---|
| **The engine aborted** drawing mail.pdf page 1: a tiling pattern with `/XStep 99999` made hayro allocate a 65535² tile (17 GB) | hayro 0.7.1 `renderer.rs` (same on hayro `main`) | Vendored at `vendor/hayro` with one marked fix (cell no bigger than the canvas's farthest corner plus a tile, never past 4096 px); `[patch.crates-io]` in the root and `OnePDFWeb` manifests. `vendor/hayro/PATCHED.md` says when to drop it. Page draws in 276 ms |
| mail.pdf took 15–30 s to open | `font.rs`: every font on every page and form re-parsed its `/ToUnicode`; mPDF's is one range over 65,536 codes | Parsed once per document (`PdfDocument::to_unicode`, shared `Arc`). Page model 18 s → 0.37 s; a page's text 500 ms → 5 ms |
| Figma text read scrambled: "- 48, 55, 0, 0CMYK", "stvwxyz⏎deofpgq…" | `font.rs` read Type3 widths as thousandths; Figma's `/FontMatrix` is identity (widths 0.53) | Scaled by `/FontMatrix` a × 1000 |
| After any retype, a narrow space vanished on reading back: "RoyalFuchsia", W-9 "*Note:" | a single space is left as a gap; the reader needs more than 0.2 em (`blocks::WORD_GAP`), Manrope's is exactly 0.2, the W-9 draws one at `Tz 50` | The rewrite writes the space (as `text_suffix`, outside the fitted box) when the gap to the next word is within 1.1 × `WORD_GAP` |
| "Director", "President" on the certificate refused as "rotated text" | OCR angles 1.5° and 0.6°; `blocks::is_horizontal` allowed 0.5° | A recognised word is level when its baseline climbs under a quarter of its height across it (under 45°) |
| Retyped scan text came out **black** on the web (navy certificate) | `RichEditor.tsx` compared the black it shows for a colourless span against `null` and sent black | Unstated colour is compared as black (`UNSTATED_INK`); the phone records only button changes and never had it |
| Recognised words carried no colour, and were sized by their box whenever OCR reported any tilt (PP-OCR reports one for almost every word) | `recognised_type_box` returned early above 0.01° | Words carry their sampled ink as `color` (editors show it), and are measured off their ink up to a quarter-height tilt, the drift split top and bottom |

## Verified

- New tests, **each proven to fail with its fix undone** (scratchpad
  `reversals.py` swaps only the fix's own lines, since another agent edits the
  same files; nothing left behind): `words_recognition_reads_a_little_tilted_are_edited_in_their_line`,
  `recognised_words_carry_their_ink_and_are_sized_off_it_when_read_a_little_tipped`
  (colour and size each failed alone), `a_type3_font_is_read_in_its_own_glyph_space`
  ("48CMYK -"), `a_space_no_wider_than_a_letter_gap_is_written_so_it_reads_back`,
  `a_space_drawn_squeezed_is_still_a_space_after_a_retype` ("*Note:"),
  `a_pattern_meant_to_be_painted_once_is_drawn_once_without_a_giant_tile`
  (aborts with the 17 GB allocation). The `/ToUnicode` cache has no test: it
  changes speed only.
- Sweep after the fixes: Canva CV 736 edits, Okoh CVs 963 and 1059, **0
  problems**; Rizqua 270 edits, only its turned lettering left; certificate 129
  edits, only the reopen gap below; mail PDFs, W-9 and proposal: only the
  overlap and turned-text cases below.
- Live web: 90 paragraph edits on the two CVs, no refusals, no console errors;
  the certificate recognised (17 words, 40–66 s on the GPU), "Alayande Quahhar
  Jr" retyped in the scan's navy.
- `npm run typecheck` clean, `npm test` 105/105.

## Left undone

1. **No font library.** New letters can only be set in the 12 standard faces,
   the device default, the document's own fonts and (web) the Noto fallbacks.
   Proposal to the user: a served catalogue of the most-used open-licence
   families (Google Fonts, incl. blackletter/script/display), fetched on
   demand on both apps; scans matched against small precomputed letter-shape
   fingerprints so only the winning face is downloaded; subsets completed by
   family name; the families in both font menus. Commercial faces (Helvetica
   Neue, Futura, Canva's licensed ones) cannot ship; metric look-alikes can.
2. **Turned text cannot be edited** (Rizqua's 90° weight labels, the W-9's
   side note): each run is its own block refused as "rotated text…". Needs
   blocks detected and rewritten in the text's own frame, and both editors'
   boxes turned; a new block field means regenerating both bridges.
3. **A scan saved and reopened loses its editable words.** The web app writes
   recognised words as an invisible `OcrLayer` decoration at save; decorations
   are never blocks, and "Recognise text" is not offered once the page has
   text. Needs the layer read back as recognised words (cover the scan, drop
   the old invisible words on rewrite). The phone writes the layer only from
   its OCR panel.
4. **Growing text runs into what is below**: the apps warn ("… now runs into
   …"), by the earlier decision. A heading beside a decorative rule ("ABOUT
   ME" on the CV) wraps rather than growing over the rule.
5. **Figma packs every weight into one Type3 font**; `reverse_map` picks any
   code for a character, so a retyped letter may use another weight's glyph
   (the writer then fits it with `Tz`: "Royal" at 94%). Not visible on the
   brand sheet; fix is to prefer the codes the replaced run used.
6. **Where this round stopped (the user's PC was shutting down):**
   - The full `cargo test --release` run was cut off inside `office`'s Word
     corpus test. Every suite before it passed, and so did the text-related
     suites run on their own (`pdf_blocks` 32, `pdf_scan_edit` 17,
     `pdf_raster` 10, `pdf_text_style` 77, `pdf_canvas` 37, `pdf_font`,
     `pdf_font_fallback`, `pdf_system_fonts`, `pdf`, `roundtrip`,
     `render_advanced`, `pdf_rtl`, `pdf_shaping`). The run later finished:
     cargo stopped at `office` (one failure, below), so the binaries after
     it never ran. Use `cargo test --release --no-fail-fast`.
   - **`office::a_pdf_becomes_slides_that_read_back` fails**: the slide reads
     "Launch Ship the beta in March. plan …". The Office typesetter does not use
     the block rewrite; this round's only changes on its path are the shared
     `/ToUnicode` cache and Type3 widths. Not yet attributed: run it with
     those undone (scratchpad `reversals.py undo RC R3`, rebuild, run
     `cargo test --release --test office a_pdf_becomes`, then `redo`). The
     slide code (`src/office/`) belongs to the other agent's round.
   - The web engine (`npm run wasm -- --only engine`) was **not rebuilt**
     with these engine fixes; only the `RichEditor.tsx` colour fix is live on
     the web. Rebuild, then re-run the certificate live (Director/President
     should open; the retype navy).
   - Clippy and rustfmt were not run on this round's files.
   - Scratchpad of this session (may be gone after a restart):
     `…ad88cfb-4b14-4c01-b319-b238b38b7956\scratchpad` holds `web-sweep.mjs`,
     `cert-live.mjs`, `reversals.py`; the certificate's
     PP-OCRv6 words for `sweep --ocr` are kept at `OnePDFWeb/test-files/certificate-ocr.tsv`.
   - Phone untested on a device.

# Round: fonts from a library, text at an angle, scans after a save (2026-09-25)

Continues "Left undone" 1–3 of the round above. The user asked for the web app
first ("focus on web for now"); the phone has the engine and part of the UI.

## A. The open font library

- **What the engine carries:** `src/codec/pdf/library/catalogue.tsv` (490 faces
  of 185 families: 403 KB) and `shapes.bin` (16×16 letter pictures of 283
  regular/italic faces and the 12 standard ones: 466 KB). No font files.
  Chosen by rules over Google Fonts' data (`tools/fontlibrary/rules.json`,
  `build.py`); written by `examples/fontlibrary.rs`. The wasm grew 12.9 → 13.9 MB.
- **Regenerate:** `py tools/fontlibrary/build.py <cache>` then
  `cargo run --release --example fontlibrary -- <cache>/faces.tsv` (about a
  minute). The downloaded faces of this round are in the 277273fc session's
  scratchpad `fontlib/` (may be gone).
- **Flow:** before committing an edit an app asks `pdfFontsWanted(id,
  elementIds, text, formats)`, fetches each face's `url` (fonts.gstatic.com
  sends CORS), hands it over with `installLibraryFont(faceId, bytes)` (SHA-256
  checked), then commits as before. A face that cannot be fetched is skipped:
  the edit is set as it was before the library.
- **Web:** `src/app/libraryFonts.ts` (`prepareLibraryFonts` before
  `replacePdfCanvasTextBlockFormatted` in `PageView.commit`;
  `showLibraryFamily` loads a `FontFace` so the editor shows a picked family).
  The font menu lists the library by kind ("Font library: Display", …), ↓ on
  families not fetched yet.
- **Phone:** `font_library.dart` keeps fetched faces by SHA-256 in the app
  support dir. `_replaceBlock` hands over kept faces at once; others are
  fetched with the paragraph left open, which then commits itself. The font
  menu has a "Font library" group with a download icon. `pdfFontsWanted` is a
  sync call on the phone for this. No preview of a picked family yet.

### Found and fixed in the live run
| Found | Where | Now |
|---|---|---|
| The certificate's name still retyped in Helvetica on the web; nothing was fetched | `scanned_words` skipped any recognised word tilted over 0.01°; PP-OCR reads almost every word a fraction of a degree off (the name at 0.22°), so no word was ever compared with a face, standard or library | Words whose tilt moves the baseline under a tenth of their height are compared. Test `a_scan_printed_in_a_blackletter…` now reads its words at 0.3° |
| Small type on the certificate retyped in Titan One, Changa One, Anton | Family chosen by letter shape with either side thickened by `reach`; weight never counted against a family, and a one-weight heavy face was kept "as it is" | `HEAVIER_THAN_PRINTED`: a family counts less like the scan by 0.25 for each time its lightest face's strokes are heavier than the scan's, in the final choice and in the download shortlist. New test `light_type_on_a_scan_is_not_retyped_in_a_face_heavier_than_it` (box-glyph fixture face) |
| The name's shortlist took 3 s (native) | Compared at the scan's full resolution (180 px a line) | Shrunk to three times the letter pictures' grain: 0.2 s; the retype 3.5 s → 0.7 s |
| Retyping the name whole on the web still set it in Helvetica | `RichEditor.tsx` compared text that replaced a whole paragraph with the block's own family, which recognised words do not state (`null`), and sent the "Helvetica" it shows them in as a change, overriding the face matched to the scan | `lookOfBlock` falls back to the runs' family, as the ink colour did last round (`UNSTATED_INK`); verified live: nothing sent, name set in UnifrakturMaguntia |

## B. Text set at an angle

- `blocks.rs`: `Turn` (the page turned back by the text's angle about its
  origin, shifted to start at zero, so a frame depends only on the angle and
  the page size), `turned_text(page)` (one level view of the page per angle:
  its turned runs level, thin rules, frames with that `turn`),
  `detect_text_blocks` = level blocks + each view's blocks `place`d back.
  Recognised words at an angle are still refused.
- `PdfTextFrame.turn`, written as `/TitanTurn` in `TitanTextBlock`.
- `canvas.rs`: `rewrite_text_block` swaps the page for the level view,
  rewrites there (`rewrite_block_here`, the old body, which now returns its
  ids and the undo snapshot instead of recording), and sets what changed back
  turned (`Turn::page_run`, rules by their points), one undo step.
  `text_blocks` measures a turned block's spans on its view. Moving a turned
  block takes its new `frame`.
- Web: a turned paragraph's box is its `frame` turned by `rotationDegrees`
  (CSS `rotate`), the editor is turned the same way about the frame's centre
  and lays out in the frame, no side handles; a drag moves the frame.
- Phone: **not done** (hit-test and `Transform.rotate` for the editor).

## C. A scan saved and opened again

- Reading (`read_recognised_layer`): text marked `OcrLayer`, and invisible
  text over a picture from any other recogniser, becomes recognised words
  (`OcrText`, origin `Ocr`, marked `OcrLayer`) that keep their place in the
  file; a trailing space becomes the separator.
- `persistPdfOcrLayer` now marks the recognised words themselves (no copies).
  The writer writes a marked word that has no place in the file yet; takes a
  read-back word out of the file when it is removed; takes it out and writes
  it again when it changes (moved into a rewritten paragraph: it carries the
  paragraph's `TitanTextBlock`). A kept part of a word is a new word.
- **Bug fixed with it:** with copies, a word retyped after the layer was
  written in the same session stayed in the file's text (searchable, copied).
- Phone: `PdfSession.encode()` writes the layer first, as the web's save does.

## Verified

- New tests: `pdf_font_library` 6, `pdf_turned_text` 4, `pdf_scan_edit` +2
  (19 in all). **Each fails with its own fix undone** (scratchpad
  `reversals.py` + `round.sh` swap only the fix's snippet, build, run, swap
  back): A1 shortlist → blackletter test; A2 subset completion → the
  missing-letters test; A3 library family by name → the font-list test; A4
  SHA check and A5 catalogue → their tests; A6 tilt → blackletter; A7 weight
  rule → the new weight test; B detection → 3 of 4 turned tests (the 4th,
  level text beside turned text, is a guard that passes either way); C1
  reading the layer → both scan tests; C2 blanking a removed word → both; C3
  rewriting a kept word → the reopen test.
- `cargo test --release --no-fail-fast -- --skip every_document_in_the_word_corpus_converts`:
  47 binaries, 761 passed, 1 failed (`office::a_pdf_becomes_slides_that_read_back`,
  failing before this round too, the Office work's).
- rustfmt clean on every file this round wrote (hunks only in shared files;
  `edit.rs` still has another agent's unformatted hunks at ~522, 1337–1392, 5999).
  `cargo clippy --release --all-targets`: no warning in this round's files
  (two fixed: a range check in `pdf_turned_text.rs`, a `clone` in `sweep.rs`);
  the rest are in `compose.rs`, `src/office/` and `docx_body.rs`.
- `examples/zz_corpus_watch.rs` (temporary, the corpus hang hunt) deleted.
- Web: `npm run typecheck` clean, `npm test` 105/105, `npm run test:browser`
  all checks passed. Wasm rebuilt with all of it (`engine_bg.wasm` 13.9 MB).
- Live in Chrome on the user's files (scratchpad `web-abc.mjs`), 0 problems:
  certificate recognised, "Alayande Quahhar" retyped whole to "… Jr" and the
  "Jr" set in UnifrakturMaguntia in the scan's navy (Anton, UnifrakturMaguntia,
  Lilita One fetched); saved, reopened: 8 paragraphs, none refused, the name
  one paragraph, "Director" retyped; Rizqua: 4 turned labels open, "Medium"
  retyped and still at 270°; Okoh CV heading set in Lobster (fetched).
- Sweep (`--fonts OnePDFWeb/web/public/fonts`, one process per file; one
  library family per kind): certificate 169 edits **0 problems** (was 8, all
  "lost through save": C); Canva CV 911/0; Okoh CVs 1238/0 and 1384/0;
  Rizqua 4219 edits, turned labels all open (was 35 refusals), 190 problems
  all the specimen line below; proposal 2173/8, W-9 7460/8, mail PDFs 20, 21
  and 11: grown text running into its neighbour (the warned-about case), plus
  the save failure and the W-9's two lost dashes below.
## Left undone

- **Saving fails on the mail PDFs** after retyping their title ("Mail Tester
  Report"): "PDF object 77 0 was written twice" (a 21 pt icon Form XObject);
  same with last session's binary, so older than this round. Forms are
  appended in two places in `edit.rs` (normal path ~5385, structural path ~380).
- W-9: three "–" boxes on page 1 and "THEN the payment is exempt for . . ." on
  page 4 are lost through a save after a retype (level text; not this round's).

- Phone: turned paragraphs, a preview of a picked library family, the Dart
  tests (font cache, turned hit-test, OCR layer at save), `flutter test`.
- The shortlist still sends for faces that are then not chosen (a pixel face
  for the certificate's small type): a few hundred KB fetched for nothing.
  Its prefilter compares 16×16 letter pictures; a finer prefilter would fetch less.
- A retyped name on the certificate continues the scan's rule under it as a
  thinner piece with a small gap (seen in the live run's page image).
- Rizqua's specimen line "0123456789!”#$%&/()@=?,- aaaaa" loses the space
  before "aaaaa" after any rewrite (also in the 9/24 sweep: not this round's).
- `office::every_document_in_the_word_corpus_converts` hangs on
  `tdf108682.docx` (negative line spacing); `a_pdf_becomes_slides_that_read_back`
  fails. Both are the Office work's.

# Round: the sweep's leftovers (2026-09-25, evening)

The five "Left undone" engine bugs of the round above, all older than it.

| # | Found | Cause | Now | Test (fails with only its fix undone) |
|---|---|---|---|---|
| 1 | Mail PDFs: save fails, "PDF object 77 0 was written twice", after retyping the title | Planning opens an empty mutation for every object that came from the file; `split_off_form_mutations` passed the empty ones on, so every form holding a path was rewritten on every page, every page counted as changed, and a form drawn on three pages was written three times | `CanvasOperationMutation::changes_nothing`; such entries are dropped (`edit.rs`). Untouched pages are no longer rewritten either (the mail update is 3 objects, was 26) | `pdf_canvas::a_form_drawn_on_several_pages_does_not_stop_an_edit_elsewhere_saving` |
| 2a | W-9 "–" boxes: after a retype the dash read as a list marker and the last word joined the label below | A word wider than its frame overflows it; the stored frame then failed `frame_fits` and the block was read loose | The rewrite widens the stored frame to the furthest a laid line reaches (less trailing letter spacing, so justified lines do not creep) (`canvas.rs`, after `hard_breaks`) | `pdf_blocks::a_word_wider_than_its_box_keeps_the_retyped_block_together` |
| 2b | W-9 "THEN the payment is exempt for . . ." read "for...✓edited"; dot leaders on page 1 lost their spaces after "bigger, red, spaced" and Courier | `letter_gap` took a line whose runs are mostly one letter long for one drawn a glyph at a time, and its word spaces for letters set apart | `letter_gap_of` (`blocks.rs`): the gap counts only when the line also says so: every run a letter, spaces drawn as runs, or some words further apart than its letters | `pdf_blocks::a_line_of_short_words_drawn_a_word_at_a_time_keeps_its_spaces` |
| 2c | (same family) a retyped line of nothing but one-letter words, ". . . . x" | Geometrically the same as a letter-spaced line | The rewrite's space rule asks the reader's `letter_gap_of` for the line and writes the space where the gap would not read as one | `pdf_blocks::a_retyped_line_of_one_letter_words_keeps_its_spaces` |
| 3 | Rizqua specimen line loses the space before "aaaaa" | Already fixed before this round: only appeared when other PDFs were swept first in the same process. The previous round's `sweep-round.exe`, run on cert, Canva CV, both Okoh CVs, proposal, Rizqua in one process, loses it (5 edits); today's engine, same chain, 0; each file alone before Rizqua, 0 | nothing changed | none possible (no failing case left). Process-wide caches still keyed by PostScript name alone: `shape.rs` shapers, `reach.rs`; worth keying by program if it comes back |
| 4 | Font-library shortlist fetched faces then not chosen (Press Start 2P, Oswald, Archivo Black for the certificate's small sans) | The prefilter let a face's strokes be a whole picture cell heavier than the scan (2.4 scan pixels there), the choice one pixel; its bar was the standard faces' regular pictures only, the choice also draws the bold standards and the device's/document's faces | `library_shortlist` judges pictures by `printed_type`'s rule: family by its best face, less the weight its lightest face (the pictured one) is over the scan by more than a pixel; its bar holds all 12 standard faces and `defaults` (pictured at runtime, `FontLibrary::embedded_shapes`, cached by name and length). Certificate: 15 unused families (2.2 MB) → 6 (0.6 MB); name still UnifrakturMaguntia, "Olatude Dada" Fredoka, "President" now Jost Bold (the choice's own pick once it can see it) | `pdf_font_library::a_face_already_to_hand_is_not_sent_for_again` (the "faces to hand" part). The slack part has no test of its own: the user stopped the font work; measured on the certificate only |
| 5 | Certificate: the rule under a retyped name went on thinner, after a gap | `printed_rules` searched to 0.4 em under the baseline and the rule sits across that edge: measured one row (0.41 pt); the drawn rule began at the new words, not where the scan's ends | A band the searched rows cut is followed to its end; `Rule.right` records where the scan's rule ends and the drawn one starts there on the kept line | `pdf_scan_edit::a_rule_under_scanned_words_goes_on_under_new_ones_as_thick_and_unbroken` (fails both ways: 3 px against 7; 0 px at the gap) |

## How it was done

- **Builds**: iteration used a second target dir so the shared `target/release`
  stayed untouched: `CARGO_TARGET_DIR=target/iter CARGO_PROFILE_RELEASE_OPT_LEVEL=1
  CARGO_PROFILE_RELEASE_INCREMENTAL=true CARGO_PROFILE_RELEASE_CODEGEN_UNITS=256`.
  First build 21 min, then about 20 s per change (a release build of the lib is
  4½ min). Delete `target/iter` when done with it.
- **Reversals**: this session's scratchpad `reversals.py` (+ `round.sh`) swaps
  only a fix's snippet (`if false && …`), builds, runs its test, swaps back.
- The W-9 cases were found with a throwaway example that retypes every
  paragraph at once and reports what the reopened page has where a text went
  missing: both were wrong before the save, not lost by it.

# Round: the web build brought up to date, and everything committed (2026-09-30)

The user asked what was left and whether the WebAssembly build was complete,
then to rebuild it with the last round's fixes, run every check, commit, push,
and leave it running on localhost.

## What was out of date

- **The web engine predated the last edits.** `engine_bg.wasm` was built at
  00:26 on 09-26; `canvas.rs`, `edit.rs` and `blocks.rs` were edited until
  01:04, and the OCR crate's sources were newer than `ocr_bg.wasm` (09-19).
  Both were rebuilt from clean (`npm run wasm`, 27 min on this machine): engine
  13.6 MB (4.2 MB brotli), OCR 250 KB. The engine came out the same size to the
  byte as the 09-26 build, so the later edits were probably not code.
- **Nothing had been committed since 09-14**, and `OnePDFWeb/` had never been.
  Now `a69983e` (engine and phone app) and `1ee198d` (the web app), then the
  handoffs. Kept out: `OnePDFWeb/test-files/*` except its README (two CVs with
  personal details; `test:tools` needs the folder, so copy it by hand to a new
  machine), audit's `round-trip.pdf`, `__pycache__/`. Left untracked:
  `examples/zz_rizqua_probe.rs` (marked temporary) and `.diskcheck_marker`.
- `OnePDFWeb/README.md`: counts (187 functions, 107 types), and its known gaps:
  JPEGs with a colour profile are no longer refused (`test:tools` adds
  `photo.jpg`, which carries one), a missing letter now comes from its own
  family when the font library has it, invisible web signatures and the
  centred-line finding below added.

## Verified

- Engine, full suite from clean (`CARGO_PROFILE_RELEASE_OPT_LEVEL=1`,
  `cargo test --release --no-fail-fast -- --skip every_document_in_the_word_corpus_converts`):
  **47 binaries, 767 passed, 1 failed**, the failure being
  `office::a_pdf_becomes_slides_that_read_back` as before. All six tests of the
  evening round pass.
- Web: `npm run typecheck` clean, `npm test` 105/105, `codegen:check` clean,
  and in Chrome `test:browser`, `test:tools` (every tool), `test:flows` and
  `test:marks` (Canva CV) all pass.
- The evening round's fixes, live in Chrome on the rebuilt WebAssembly
  (scratchpad `lastround.mjs`; may be gone):
  - mail.pdf: title retyped, saved (an update of 1835 bytes), reopened with the
    new title.
  - W-9 pages 1 and 4: every paragraph retyped (60 and 64, none refused), each
    reads whole before the save and after reopening, the three "–" boxes and
    "THEN the payment is exempt for . . ." among them.
  - W-9 dot leaders set bigger, red and spaced, then Courier: spaces kept.
  - The certificate: recognised (17 words, 28 s on the GPU), "Director" and
    "President" open, the name retyped "Alayande Quahhar Jr" in
    UnifrakturMaguntia and the scan's navy, three library faces fetched
    (UnifrakturMaguntia, Archivo Black, Anton), and the rule goes on under
    "Jr" as thick as the scan's and without a gap.

## Found, not fixed

1. **A centred line on a scan grows to the right.** Recognised text is read as
   left-aligned, so "Alayande Quahhar Jr" runs over the certificate's right
   border, and the rule is drawn on with it. A single line's alignment should
   be read from where it sits (the page's middle; the rule under it).
2. **Breaks in the certificate's border** at the same two x positions top and
   bottom, before any edit: in the page as drawn, not caused by editing. Not
   looked into; possibly a seam where the picture is drawn in pieces.
3. The Office failure above, and the Word corpus hang on `tdf108682.docx`.

## Housekeeping

- `target/iter` deleted and `cargo clean` run (C: had 1.7 GB free; 7.7 GB after
  both builds).
- The local branch is `master` with no upstream; it is pushed as
  `git push origin master:main` (a fast-forward: `origin/main` was its
  ancestor).
