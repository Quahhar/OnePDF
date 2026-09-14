# Handoff: OnePDF text editing

Last updated **2026-09-14**. The work is committed on `master` from this date
on; read `git log` and `git status` before touching anything.

## What the user wants

The user tests on a physical phone (TECNO KL5, Android 14, arm64) and rated
text editing **0/10**. Their instructions, most recent first:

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
- **Weight and width** (`printed_type`): the block's recognised words are drawn
  in Helvetica and Helvetica-Bold at the block's size, on the scan's own pixel
  grid (`writer::text_sample_pdf`, rendered by hayro), and compared with the
  scan's ink (`InkMask`): width gives a horizontal stretch per face, and the
  face whose median stroke, times that stretch, is nearest the scan's wins. The
  stretch travels in `BlockStyle::stretch` → `StyleFonts` → every advance, so
  line breaks and growth see the narrower type; the writer already fits each
  run to its box with `Tz`. `set_run_stretch` recovers it from runs an earlier
  rewrite set, so editing twice keeps the width. The old stroke/size > 0.115
  rule is only the fallback when no word can be drawn (e.g. only non-WinAnsi).
- **Unchanged words stay the scan's pixels** (`kept_scan_prefix`): the words
  old and new text begin with unchanged keep their recognised words. The shared
  start backs off to a word break both texts share, so **any word the user
  changed is redrawn whole** — an amount given another digit is new type from
  its first character, never printed digits with a typed one after them. The
  user tried a mid-word cut (keeping "₦500.00" and typing only the extra "0")
  on the phone and preferred the whole amount replaced; the word rule is the
  general form of that, and names keep their unchanged words and lines. The
  rest is laid out from where the kept ink ends — spaced by the kept line's own
  letter gaps — or, after a kept line break, as the block sets lines. Covers go
  only over what is removed. RTL text is never kept this way.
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
   next area.
