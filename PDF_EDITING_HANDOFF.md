# Titan editable PDF/OCR cold-start handoff

Last synchronized: **2026-08-19 UTC**. The 2026-08-13 header this replaced was
four milestones out of date and said P2 was 50 of 58 with J3 blocked on a Mac;
both had been false for days. If you are reading a status line in this file that
carries no date, distrust it and re-measure — `TASK.md` §10 has the commands.

**P0, P1 and P2 are all closed — 56 of 56 rows.** Groups A through K are
complete and bridged. J3, the iOS Vision path, is done and verified against a
booted simulator by `.github/workflows/ios.yml`; no Apple Developer account was
needed. Cryptographic signatures are out of scope by decision, not omission —
`AGENTS.md` §5 records why, and `TASK.md` `PDF-02`/`PDF-03` carry the one part
of that decision worth revisiting.

Gate at last full run (2026-08-15, re-confirmed on the Rust rows 2026-08-19):
**1185 Rust tests**, 0 failures, 42 suites; clippy with `-D warnings` silent;
fmt clean; `flutter analyze` clean; **44/44** bridge tests; release APK with
`REAL_EXIT=0` carrying the Rust library for all three Android ABIs.

**[`TASK.md`](TASK.md) is the queue — read it first.** It says what to work on
next and why, in order, and carries the 2026-08-19 audit findings against this
subsystem (`AUD-01`, and `PDF-01` on the one place the WPS/PDFGear bar is not
met). This file keeps the detailed PDF rationale and the row-by-row history.

The bar remains parity with **WPS *and* PDFGear**, not WPS alone — where the two
differ, the more capable behaviour wins. A second engine built on `lopdf` was
evaluated against Titan's on every fixture and removed; `AGENTS.md` §4b records
what that established so it need not be repeated.

Read `AGENTS.md` completely before touching the repository. This handoff is
subordinate to it. M8, M9 and M10 are complete. The standing instructions still
hold: do not build UI unless asked, do not add authentication/backend work, and
do not hand-edit generated Flutter Rust Bridge files.

## User intent

The target is a Rust-owned editable PDF canvas matching what **WPS and
PDFGear** can do to a PDF between them. Native OCR is used on
scanned pages to obtain text and geometry; born-digital PDF text must continue
to come from the PDF itself. Users should eventually be able to select, edit,
move, resize, duplicate, reorder, and delete positioned objects while every
save remains residue-safe and append-only. If an operation cannot be expressed
faithfully, refuse it before mutation rather than accepting it and failing or
corrupting at save time.

The user explicitly wants logic only for now. `lib/main.dart` remains a
placeholder. Do not create screens. Do not add decorative emoji to source.
Unicode characters in UTF-16/OCR regression tests are intentional and required.

Status is tracked item by item under P2 below. **P0, P1 and P2 are all
complete.** Rows below that still read as in-progress are history from when they
were written, not live status — where the two disagree, this file's header and
`TASK.md` are right.

## Implemented now

- Rust PDF canvas model with displayed top-left coordinates, page rotation,
  non-zero crop origins, `/UserUnit`, positioned objects, UTF-16 page ranges,
  hit testing, locks, and canvas undo/redo.
- Born-digital text/image/Form/path/annotation discovery. Exact `Tj`/`TJ` source
  locations and the stream that owns them are retained where available.
- Form XObjects are walked recursively (`text.rs`): own or inherited
  `/Resources`, `/Matrix` composed with the invocation CTM, active-path cycle
  guard, depth cap 32, and nested images setting `has_images` so a scan wrapped
  in a Form still routes to OCR. Text in a Form used exactly once in the whole
  document carries its owning stream and is editable; text in a shared Form is
  extracted and searchable but locked because one edit would alter every use.
  Fixture: `titan-forms.pdf`, tests in `pdf.rs` and `pdf_canvas.rs`.
- OCR routing remains restricted to image-only pages with no PDF text layer.
- Android ML Kit and iOS Vision OCR channels return normalized word/line boxes.
  Rust validates dimensions, aspect ratio, bounds, counts, controls, language,
  confidence, rotation, page eligibility, document revision, and exact source
  PDF SHA-256 before applying a result.
- OCR line text is canonical. Exact whitespace separators are retained outside
  visual word boxes so locking a word does not add spaces to CJK or delete
  punctuation. A mismatched word/line representation falls back to one exact
  line object instead of guessing.
- Scanned pages can be converted to an EditableBlank canvas. OCR text becomes
  visible and editable there; original PDF content and annotations are locked.
- Positioned edits include text replacement/addition, image insertion, supported
  transforms/deletes/duplicates, page resize/add/delete/reorder/rotation, z
  ordering for front-layer additions, and undo/redo. Core helpers also extract
  and split pages, but those two do not yet cross the Flutter bridge.
- JPEG and PNG insertion validates structure and limits. PNG alpha is emitted as
  a soft mask. Animated/interlaced/unsupported PNG, relevant colour/orientation
  metadata, non-normalized EXIF orientation, JPEG ICC profiles, malformed scans,
  bad CRCs, excessive dimensions, and truncated data refuse before history.
- PDF saves are incremental updates and begin with the exact original bytes.
  Existing operands are patched; additions get isolated drawing state. Resource
  names are PDF-escaped and collision-free. Existing indirect font/resource
  dictionaries are merged rather than replaced.
- Fallback text uses a matching Helvetica WinAnsi model/resource with real
  Standard-14 widths. Apostrophe/CP1252 mismatches and code-width truncation were
  fixed. Text additions reset graphics/text state and preserve invisibility.
- Changed text advance is compensated so later text-showing operations do not
  move. Multi-string `TJ` arrays are editable by inserting the compensation
  immediately after the changed string; the narrower unsafe `Tj` case in
  `AGENTS.md` §5 still refuses.
- Recovered/damaged/stale-revision PDFs refuse incremental editing. Strict
  content-stream filter decoding now distinguishes tolerant viewing from safe
  replacement: truncated Flate, partial/unknown predictors, and missing text
  filter end markers refuse editing.
- Xref hardening is present in `rust/src/codec/pdf/document.rs` with focused
  tests in `rust/tests/pdf_xref.rs`: hybrid ordering, free tombstones, exact
  generations, stale `startxref`, sparse object recovery, strict xref streams,
  highest object tracking, and two-phase/trusted stream loading. Review this
  code before extending it; an agent reported 8/8 xref tests passing.
- Save acknowledgements carry the exact `u64` encoded revision. Stale completion
  cannot clear dirty state; an older completion after a newer save re-dirties
  the document. Encoding changes also advance the revision.
- Flat PDF text editing and positioned canvas editing cannot be mixed in one
  open session, including hidden undo/redo history. OCR also requires an exact,
  history-free open revision; save and reopen before switching baselines.
- Flutter/native bridge is synchronized with `TitanEncodedDocument`, `BigInt`
  revisions, OCR fingerprints, and stale-save acknowledgement tests. Android
  script detection works on minSdk 23 without `Character.UnicodeScript`.
- Existing PDFs protected with an empty or real user password can be read,
  edited and saved while remaining encrypted; `openDocument` accepts the
  optional password before parsing any objects. A2 is codec/API-declaration
  complete: Standard Handler AES-256 R6 set/change/remove, distinct owner/user
  authentication, all eight `/P` flags, SASLprep, owner-authority enforcement
  and explicit signed-file invalidation consent are covered by 9/9 focused
  tests. Permission flags are reported as advisory policy, not centrally
  enforced by every edit call.
- Annotation group B is complete: markup, notes, shapes, polygon/polyline, text
  boxes and callouts, stamps, replies, appearance streams, adoption/restyling,
  geometry edits and thread deletion. See `AGENTS.md` §4d.
- Links/navigation group D is complete: URL and page links, outline trees and
  named destinations are read, edited, created, deleted, bridged and saved
  append-only. Legacy `/Dests` and modern `/Names/Dests` coexist safely;
  modeled references rename together and opaque references refuse. See
  `AGENTS.md` §4e.
- Whole pages can be rendered as RGBA or PNG, and all pages can be exported as
  images. Tiled rendering and vector paint payloads remain backlog work.
- AcroForm group C is complete: field/widget geometry, values/options, text,
  checkbox/radio/dropdown/list filling, clear, form-specific history, and
  flattening. XFA is deliberately out of scope.
- Page group E is complete: crop, duplicate, extract, split, import and merge
  join the existing page operations. Imports preserve requested order and
  duplicates; merge is append-only from its first input.
- Object group F is complete: image crop/mask/style/replacement, multi-select,
  groups, align/distribute/snap, ink and inline-image copy.
- G1–G4 are complete: persistent text/image watermarks, headers/footers, page
  and Bates numbers, and real underlay page backgrounds. Multi-page commands
  are atomic history entries.
- G5's explicit full rewrite compacts revisions, downsamples eligible images,
  subsets compatible Identity-H/V CID fonts, deduplicates immutable resources,
  drops unreachable objects, and refuses signature invalidation without an
  explicit confirmation. It returns the original bytes if its candidate is not
  smaller. Ordinary saves are still append-only. All five focused optimizer
  integration tests pass. **G5's bindings were generated and are on the bridge**
  as `optimizePdfDocument`; the "remaining step" this line used to name is done.
- G6 is codec/API-declaration complete and 8/8 focused tests pass. It flattens
  AcroForm widgets and visible annotation appearances into isolated page
  content append-only, preserves appearance `/BBox` and `/Matrix`, removes
  interactivity atomically, keeps encryption, and refuses unsafe XFA,
  signature, missing-appearance, layer/tag, `/PieceInfo` and damaged-input
  cases before mutation.
- H is codec-complete with 8/8 focused tests: optional-content layers and
  memberships, tagged-PDF structure nodes, image/figure alt text and reading
  order all round-trip without rebuilding foreign dictionaries. Locked layers,
  stale or incomplete orders and unsafe page rewrites refuse. **H's public
  bridge is generated and covered by bridge tests**; the "only remaining
  integration step" this line used to name is done.

Important implementation files:

- `rust/src/codec/pdf/canvas.rs`
- `rust/src/codec/pdf/edit.rs`
- `rust/src/codec/pdf/document.rs`
- `rust/src/codec/pdf/filter.rs`
- `rust/src/codec/pdf/image.rs`
- `rust/src/codec/pdf/page.rs`
- `rust/src/codec/pdf/font.rs`
- `rust/src/codec/pdf/text.rs`
- `rust/src/codec/pdf/embed.rs`
- `rust/src/codec/pdf/content.rs`
- `rust/src/codec/pdf/writer.rs`
- `rust/src/codec/pdf/annot.rs`
- `rust/src/codec/pdf/navigation.rs`
- `rust/src/codec/pdf/crypt.rs`
- `rust/src/codec/pdf/raster.rs`
- `rust/src/core/document.rs`
- `rust/src/core/convert.rs`
- `rust/src/core/hash.rs`
- `rust/src/api/document.rs`
- `rust/src/api/pdf_canvas.rs`
- `lib/src/pdf_ocr.dart`
- `android/app/src/main/kotlin/com/tensoractivity/titan/PdfOcrChannel.kt`
- `ios/Runner/PdfOcrChannel.swift`
- `test/rust_bridge_test.dart`
- `rust/tests/pdf_canvas.rs`
- `rust/tests/pdf_xref.rs`
- `rust/tests/pdf_font.rs`
- `rust/tests/pdf_annotations.rs`
- `rust/tests/pdf_encryption.rs`
- `rust/tests/pdf_pages.rs`
- `rust/tests/pdf_raster.rs`
- `rust/tests/fixtures/make_fixtures.py` (fonts and PDFs are generated, never
  hand-edited, and never taken from the host's font directory)

## Historical P0 checkpoint

This section records bugs found during the 2026-08-11 P0 work. Its old test
counts and temporary refusals are superseded by the current checkpoint above.

- **Titan could not edit the PDFs it creates.** `PdfWriter::new` sized its xref
  at `6 + page_count * 2 + 1` where its own comment says five fixed objects, so
  every created file declared one extra *in-use* entry at offset 0 — the file
  header. The old lenient loader ignored it; the hardened xref work correctly
  read it as damage, so `Document::blank` → edit → save refused with the
  "opened through object recovery" message. Opening still worked, which is why
  it survived a session. This made `tests/pdf.rs` 42/48, not the 47/48 the
  previous handoff recorded. Guarded by
  `a_created_pdf_declares_exactly_the_objects_it_contains`, which walks every
  entry and asserts it points at a real `N 0 obj` (verified to fail when the
  off-by-one is reintroduced).
- **The old multi-string `TJ` refusal was temporary and is now lifted.**
  `advance_adjustments` is keyed by operation and string, and the compensating
  number is inserted immediately after the edited string. The remaining `Tj`
  refusal is narrower and is recorded in `AGENTS.md` §5.
- Three pre-existing `clippy -D warnings` failures in `edit.rs`/`filter.rs`.

## Verification checkpoints

The old P0 checkpoint was 513 tests. The **current 2026-08-13 checkpoint** is:

- `cargo test`: **584 passed, 0 failed** (rerun during this documentation sync).
- `cargo clippy --all-targets -- -D warnings`: clean.
- `cargo fmt --all --check`: clean.
- `cargo build --manifest-path rust/Cargo.toml`: passed.
- `flutter_rust_bridge_codegen generate`: passed after the navigation API
  changes.
- `flutter analyze`: no issues. `flutter test`: 23/23.
- `flutter build apk --release`: `REAL_EXIT=0`; the APK contains
  `librust_lib_titan.so` for arm64-v8a, armeabi-v7a and x86_64.

**The APK gate earned its keep twice this session.** `9_999_999_999` does not fit
a 32-bit `usize`, and `1usize << 32` panics on one — both compile and pass every
test on the 64-bit host, and both break `armeabi-v7a`. Never conclude from a
green `cargo test` that the phone build works.
- No `PDFREC`/`dbg!`/`eprintln!` diagnostics remain in `src`. The eight non-PDF
  tests that carried conditional early-return skip guards have been converted to
  deterministic assertions and fixtures; no `return;` guard remains in the Rust
  suite. Do not reintroduce the pattern — `AGENTS.md` §6.
- iOS native compilation is still not possible on this Linux host. Swift/Vision
  code needs an Xcode/device build elsewhere.

The generated bridge includes `TitanPdfCanvasTextPatch`, OCR, rendering, page
rotation and the complete annotation surface. Regenerate after any future
public API change; never hand-edit `lib/src/rust/` or
`rust/src/frb_generated.rs`.

## P0 is complete

All four P0 items are implemented, tested, and through the full gate.

- **Form XObject recursion** — see "Implemented now" above.
- **Embedded Unicode font path** — `codec/pdf/embed.rs`. TrueType/OpenType
  parsed from its own tables, `OS/2.fsType` licence checked at registration,
  whole program embedded as Type0/CIDFontType2 with `Identity-H`, `/W` covering
  every drawn glyph, and a `/ToUnicode` CMap including surrogate pairs for
  non-BMP characters. Reachable from Flutter as `registerPdfFont` and
  `pdfCanWriteText`. Fixtures `titan-unicode.ttf` and `titan-restricted.ttf` are
  generated, not borrowed from the machine. Tests in `tests/pdf_font.rs`.
  **Known limit:** characters map to glyphs through `cmap` directly. Correct for
  CJK, Hebrew, Latin, non-BMP, and Devanagari needing no reordering; full
  conjunct shaping needs `harfrust` (already in the dependency tree, unused)
  wired into `EmbeddedFont::map_text`. Do not "fix" this by substituting
  characters.
- **Strict content-program integrity** — `content.rs::parse_content_strict`,
  used by both content-replacement paths. Catches an unterminated `BI`, an
  unclosed array or string, operand-cap overflow, bytes that are not valid
  syntax, and a stream ending mid-operation. `parse_content` stays tolerant for
  viewing. Verified not to false-positive on a correctly terminated inline
  image whose pixel data contains `EI`.
- **Resource, state and writer safety** — inherited-resource seeding (with the
  semantic `dictionary_value_missing` check, not `contains`), classic-xref
  10-digit offset refusal, xref-stream offset width chosen from the file rather
  than truncated through `as u32`, full trailer residue preserved, `/ID` first
  element permanent and second per-revision, and `/SMask` raising the catalog
  `/Version` to 1.4. Fixtures `titan-inherit.pdf` and `titan-legacy13.pdf`.

Two items from the original P0.4 list are deliberately **not** done, because
neither is expressible where it was filed:

- *Relocation graphics state* — capturing fill/stroke colour, ExtGState, render
  mode, clipping and marked-content before relocating source text. The existing
  conservative refusal stands; the full model belongs with the P1 capability
  work below.
- *Serialised platform writes* — Rust cannot own this. Two writers racing on one
  destination is a Flutter/platform concern; revision acknowledgement already
  detects stale state but cannot stop an external write after close.

## Required continuation order

### P2 is now the front of the queue

P0 and P1 are done; every item under those headings below is marked with what
shipped and how it was verified, and is kept as a record of decisions rather
than as work. Start at the unfinished P2 rows below; group C is the next large
coherent block now that D is complete.

### Done: Embedded Unicode font path

Font bytes enter through `registerPdfFont`; structure and `OS/2.fsType`
embedding rights are checked immediately. Saves emit a Type0/CIDFontType2 font,
the whole font program, widths, `CIDToGIDMap`, and `/ToUnicode`, and exact
Unicode survives reopen. Missing glyphs refuse rather than becoming `?` or a
blank. The remaining limit is complex-script shaping: `map_text` uses direct
`cmap` lookup, so scripts needing substitution or reordering still need the
transitive `harfrust` engine wired into this path.

### Done: Strict content-program integrity

`parse_content_strict` is used by every content replacement. It proves valid
inline-image termination, closed arrays/strings/dictionaries where detectable,
no operand-cap overflow, no dangling operands and no lexical stall. Viewing
remains tolerant; malformed programs refuse before additions, deletion or
replacement.

### Done: Resource, state, and writer safety

- `install_image_resources` must always seed from the page's effective
  `Page.resources`, including local `/Resources null` or dangling references.
  The old syntactic checks could create a local dictionary containing only the
  Titan image and hide inherited fonts/XObjects; the current semantic check
  resolves the value before deciding it is missing.
- Relocating/duplicating source text captures or proves the supported graphics
  state. Fill/stroke colour, opacity/blend/ExtGState, render mode, spacing, rise,
  clipping, marked content/MCID and OCG contexts that are not faithfully
  modelled must refuse before mutation.
- Alpha PNG uses `/SMask`, a PDF 1.4 feature. Raise effective catalog `/Version`
  to at least 1.4 in an append-only replacement or refuse on older sources.
- Xref-stream output chooses checked widths without truncating through `u32`.
  Classic xref refuses offsets that exceed its ten-digit field, and object/
  trailer arithmetic is checked.
- Preserve all newest trailer residue. Keep the first `/ID` permanent and update
  the second identifier for the new revision instead of copying both unchanged.
- Platform writes to the same destination must be serialized/atomically ordered;
  revision acknowledgement detects stale state but cannot stop an older external
  write after the document has already closed.

### P1. Capability and page dependency completion

- **Done: text preflight and the canvas/save agreement sweep.** `preflight_text`
  refuses at edit time when neither the standard-14 face nor a registered font
  can draw the characters, so typing is no longer accepted only to fail at save.
  It is deliberately **exact rather than conservative**: an object naming a font
  from the source PDF is skipped, because that font lives in the document rather
  than the canvas and judging its coverage here would refuse text that saves
  perfectly well. `the_preflight_does_not_refuse_text_a_documents_own_font_can_draw`
  pins that.

  The rest was done as a sweep rather
  than as the predicted list of cases. `no_edit_the_canvas_accepts_is_refused_
  by_the_save` drives transform, delete, duplicate, text and z-order against
  every object of every page of every fixture, and fails if any edit is accepted
  and then rejected by `encode()`. It found four gaps nobody had listed: an
  inline image with no resource to copy, a page written directly into the page
  tree, an *unrelated* such page blocking edits elsewhere, and a subset font
  with no glyph for the typed character. What shipped for them:
  `PdfCanvasPage.content_refusal` and `resize_refusal` (both decided once at
  open), `preflight_source_font`, and `preflight_ocr_text_ranges`.

  **The sweep was then widened, and found six more.** It now also drives
  `set_element_quad` and the page-level operations (add, delete, reorder,
  resize), and runs over `titan-pieceinfo.pdf` and `titan-damaged.pdf`, which
  had been left out of a sweep whose entire subject is refusals. Fifty-one
  accepted-then-refused edits came back on the first run. What was missing:

  | Refusal | Now decided at | Guard |
  |---|---|---|
  | Damaged file opened through object recovery | open | `PdfCanvas::document_refusal` |
  | `/PieceInfo` on a page | open | `page_content_refusal` |
  | Direct child in the page tree | open | `restructure_refusal` |
  | Catalogue `/PageLabels` | open | `restructure_refusal` |
  | Catalogue `/Dests` and friends vs. deletion | open | `delete_refusal` |
  | A *surviving* page's `/Annots` vs. deletion | edit | `require_deletable_page` |

  Each rule lives in **one** function in `edit.rs` that the writer and the
  canvas both call (`document_edit_refusal`, `page_content_refusal`,
  `page_restructure_refusal`, `page_delete_refusal`), following
  `page_resize_refusal`: two copies would drift, and a drifted copy is exactly
  the bug being fixed.

  Two things worth keeping from doing it:

  - **The damaged-file guard went in `commit_pdf_canvas`, not in the canvas
    operations.** It refuses every edit equally, and a guard fourteen methods
    must remember to call is one the fifteenth will not.
  - **A resize needs the *content* guard too.** It rewrites the page's drawing
    program to rescale what is on the page, so `/PieceInfo` and a page with no
    object of its own block it for the same reason they block a text edit. This
    was the last pair of gaps left standing after the first fix.

  `/PageLabels` is the one rule the sweep could not reach, because no fixture
  had page labels — a refusal that had never once been exercised.
  `build_page_labels_pdf` in `make_fixtures.py` now produces
  `titan-pagelabels.pdf`, and `a_file_that_cannot_be_saved_refuses_the_first_
  edit_not_the_save` pins the damaged, page-label and `/PieceInfo` cases
  directly. All six guards were verified by disabling each alone.

- **Done: a cached page preview no longer blocks an edit.** `/Thumb` had been
  refused alongside `/PieceInfo`, and that was a fourth over-refusal of the same
  family as the three in the audit below. A `/Thumb` is an *optional cached
  rendering* of the page, shown in a viewer's sidebar and regenerated by any
  viewer that wants one — refusing the user's edit to keep a preview that is
  about to be wrong protects bookkeeping at the document's expense.
  `drop_stale_thumbnail` removes the entry as part of the rewrite instead.

  The image object is left in place: an incremental update only appends, so an
  object nothing references is simply never read again.

  `/PieceInfo` keeps its refusal, and the distinction is the whole point —
  it is not a cache but another application's private working data, the editable
  original a design tool keeps beside the flattened page, which Titan can
  neither update nor regenerate. The three entries now get three different
  treatments in one place: `/LastModified` is updated, `/Thumb` is dropped,
  `/PieceInfo` refuses.

  All three page-rewrite paths go through one `update_page_for_new_content`, so
  the bookkeeping cannot be done by one and forgotten by another. Fixture
  `titan-thumb.pdf` carries a real 2×2 image rather than a dangling reference,
  so a broken implementation cannot look correct;
  `editing_a_previewed_page_drops_the_stale_preview_instead_of_refusing`
  reopens the saved file and checks the winning page object, since the original
  bytes are still present further up the file. Verified against both
  reintroductions: keeping the stale entry, and restoring the old refusal.

  **One reintroduction is worth recording because it was wrong.** Deleting the
  `/Thumb`/`/PieceInfo` check from the shared function left the sweep *green* —
  it makes the canvas and the writer permissive together, and a differential
  test cannot see a change that moves both sides it compares. The honest
  reintroduction restores the old canvas-side construction and leaves the writer
  strict, which turns it red at once.
- **Done: transforms from the quads.** `PdfCanvasElement.source_quad` carries an
  object's four corners in display space, and every placement is now built from
  them (`edit.rs::canvas_quad` → `rect_to_canvas`) rather than from a bounding
  box and an angle, which cannot express shear at all. The corner order is fixed
  and load-bearing — `[0]` is the source rectangle's origin, `[1]` along its x
  axis, `[3]` along its y axis, and since source y points up while display y
  points down, `[0]` is the box's *bottom* left. The quad crosses the bridge, so
  a selection can be drawn on the real shape.

  Three ways to move an object, in increasing generality: `transform_element`
  (the box drag — the box map is an axis-aligned scale and translation, which
  commutes with taking a bounding box, so it carries a sheared object's corners
  faithfully and their box lands exactly where the drag put it);
  `set_element_quad` (the general placement, and the only one that can rotate or
  shear a shape the box does not describe); and `duplicate_element` (a pure
  translation, never refused on geometry). The single surviving refusal is
  *rotating* a non-axis-aligned object by its bounding box, because the box does
  not describe the shape, plus a refusal of any quad that is not a
  parallelogram — `cm` is affine and has no perspective term.

  **This found a shipped bug.** Building the placement from the box's *top*
  corners instead of its bottom ones negates the vertical scale, so every image
  Titan placed — inserted or duplicated — was mirrored vertically. The bounding
  box still landed exactly where it was asked to, the file still reopened, the
  round trip still agreed, and the entire suite passed on both signs. It is
  fixed, and `a_placed_image_is_not_mirrored` /
  `an_inserted_image_is_placed_upright` assert the corner correspondence, which
  is what shows it.

  Those two depend on the PDF specification being read correctly, so there is a
  third that does not:
  `an_unchanged_placement_is_written_back_exactly_as_the_source_drew_it` checks
  that a duplicate reproduces the source file's own matrix with only the
  translation moved, across an upright placement, a rotation and a shear. It
  appeals to nothing outside the file — whatever convention real software used
  to draw the image, Titan reproduces it. Reintroducing the shipped writer makes
  it print the evidence directly: source `300 0 0 200 100 400`, written
  `300 0 0 -200 108 592`.

  Both `visual_element_changed` and the writer's `geometry_changed` had to gain
  a `source_quad` term: two parallelograms can share a bounding box *and* a
  leading edge and still be different shapes (lean the shear the other way), and
  a writer comparing only boxes accepts that edit, reports success, and saves the
  old shape. `a_shear_the_bounding_box_cannot_see_still_reaches_the_file` builds
  the second shape by permuting the first one's own coordinates so the box comes
  out bit-identical — a box differing in the last place would make the test fire
  for the wrong reason and prove nothing.

  Each change was verified by reintroducing it alone: the old corner order, a
  writer that ignores the quad, the box map in place of the quad map, the
  missing `geometry_changed` term, the missing parallelogram check, and each of
  the two canvas-side quad updates. The one term with no reachable failure —
  `source_quad` inside `visual_element_changed` — is marked as such in the code,
  with why it stays.
- **Fixtures and the resize preflight done.** `titan-pagetree.pdf` covers a
  *direct* page-tree leaf written inline in `/Kids`, an intermediate `/Pages`
  node that inheritance has to pass through, and a page carrying
  `/TrimBox`/`/BleedBox`; `titan-inherit.pdf` covers resolved-null inheritance.

  The resize refusal used to fire only at save, so the page visibly resized and
  then would not save. `page_resize_refusal` is now computed once when the file
  opens and stored on `PdfCanvasPage::resize_refusal`; the writer and the canvas
  call the **same function**, so the two cannot drift. A page with no dependent
  geometry still resizes — pinned by
  `a_page_without_dependent_geometry_can_still_be_resized`.

  Still to cover: surviving-page destinations after a page delete, and
  annotation/widget targets.
- **`/LastModified` done; `/Thumb` and `/PieceInfo` stay refused.** The spec
  defines `/LastModified` as when the page's contents last changed, so a rewrite
  now *updates* it (`refresh_last_modified`, on all three content-replacement
  paths) instead of refusing the page. `/Thumb` is a cached rendering of the old
  content and `/PieceInfo` is another application's private working data keyed
  to it — neither can be regenerated here and dropping either would lose
  something the file's owner may rely on, so both keep refusing. Fixtures
  `titan-lastmodified.pdf` and `titan-pieceinfo.pdf`.
- **Done, by the refusal route this item allowed.** `set_element_z_index`
  refuses to move a new object behind original page content on an Original-mode
  page, and refuses reordering an existing PDF object at all. Separate
  background/foreground content streams remain the way to lift it later.

### P1. Transactionality and mobile scale

- **Done.** Canvas edits are atomic. `Document::commit_pdf_canvas` checkpoints
  the canvas and restores it on failure; `undo`/`redo` push the entry back
  rather than destroying it; `apply_change` rolls the page back if the ranges
  cannot be recomputed; `recompute_text_ranges` computes all ranges before
  writing any. Unit tests in `canvas.rs` (verified to fail when the pop-first
  behaviour is restored) and `a_refused_canvas_edit_leaves_no_trace` in
  `tests/pdf_canvas.rs`. The rules are recorded in `AGENTS.md` §7.
- **Bounded, not yet delta-encoded.** `trim_history` now caps the undo stack at
  `MAX_CANVAS_HISTORY_BYTES` (32 MB), evicting oldest first and always keeping
  the newest entry. Verified: 40 structural entries on a large page retained
  335 MB before the cap and 32 MB after. This removes the out-of-memory risk,
  which was the reason the item existed. Compact structural deltas are still
  worth doing — they would keep *more* undo depth within the same budget rather
  than making it safe — but that is now an improvement, not a crash fix.
- **Done: the rope rebuild and the bridge copy are both gone.**
  `commit_pdf_canvas` splices the single page that changed into the existing
  `TextBuffer` instead of rebuilding the rope from the whole document. Building
  a rope is proportional to the text and this runs on the synchronous
  per-keystroke path §2.6 exists to keep fast, so it was the dominant cost.
  `the_incremental_text_splice_matches_a_full_rebuild` checks the buffer against
  the canvas after every step including a non-BMP character, and was verified to
  fail on a one-unit offset error.

  `PdfCanvasEditOutcome.text` — a full `String` of the document, rebuilt and
  copied across the bridge on every edit — is now `text_patch:
  Option<PdfCanvasTextPatch>` (`start`, `end`, `replacement`, UTF-16). No Dart
  code read the old field: the two `.text` uses in `lib/` are on the *OCR*
  outcome (`pdf_ocr.dart:159`), and `fullText(id)` already existed as the
  re-read API, so this needed regenerated bindings and no hand-written Dart.

  The contract is three-way, and the third case is the one that matters:
  `text_change` returns `Splice` for one changed page, `Rebuild` for anything
  structural (`text_patch: None` — a page added, deleted or reordered moves
  every range after it), and **`None` for an edit that changed no text at all**,
  which reports an *empty* splice. That last case is not a nicety. Move, resize,
  lock and restack change no characters, so the first implementation classed
  them as "rebuild" and told the caller to re-read the whole document — on the
  operations that fire continuously during a drag. See the gotcha in
  `AGENTS.md` §6; it was caught by
  `every_kind_of_canvas_edit_leaves_the_text_and_the_pages_agreeing`, which
  drives every operation rather than the ones that looked relevant.

  Four reintroductions were checked, each caught by the test that should catch
  it: always rebuilding, using post-edit offsets instead of pre-edit ones,
  re-reading on a no-text-change edit, and treating a structural change as
  no-change. The first and third pass `the_incremental_text_splice_matches_a_
  full_rebuild` — a buffer rebuilt from scratch is always self-consistent — so
  the older test cannot stand in for the new ones.
- **Done: viewport queries and the spatial index.** `elements_in` /
  `count_elements_in` bound the bridge payload to the region being painted,
  with paging that covers every object exactly once. Exposed as
  `pdfCanvasElementsIn` and `pdfCanvasCountElementsIn`.

  `hit_test` now goes through `ElementIndex`, a uniform grid built on first use
  above `INDEX_THRESHOLD` (512 objects). Objects covering more than
  `MAX_CELLS_PER_ELEMENT` cells go in an `oversized` list rather than into every
  cell they touch, so a full-page background does not cost more memory than the
  scan it replaces.

  The design note in the previous handoff proposed keying the cache on
  (page, `mutation_epoch`) and living on `PdfCanvas`. **That plan was audited
  and rejected**, for two reasons worth keeping: `apply_ocr` does not bump
  `mutation_epoch` — recognition is a derived read, not an edit — so an
  epoch-keyed cache would go stale on precisely the workload the index exists
  for; and `refresh_page_text` is not a usable invalidation point either,
  because `add_image_element` never calls it.

  What shipped instead lives on `PdfCanvasPage` and turns the cloning problem
  into the solution: `ElementIndexCache::clone` yields an **empty** cache. Every
  page-list operation — insert, remove, reorder, undo, checkpoint restore — goes
  through `Clone` and is therefore correct with no invalidation call at all,
  which leaves only mutation *within* a page to mark. There are eight such
  sites.

  **How the invalidation is actually proven**, because the obvious test does
  not prove it: the index yields *candidates*, and `hit_test` filters those
  against live bounds. An object that moves *out* from under the tap is
  rejected by that filter whether or not the index noticed — so the first
  version of this test passed with invalidation completely disabled. The test
  that replaced it drives the real editing calls (`transform_element`,
  `delete_element`, `duplicate_element`, `add_text_element`,
  `add_image_element`, `undo`, `redo`, `apply_ocr`) and after each one compares
  every probe against a brute-force scan, so it catches an object arriving
  under the tap and the element list shifting beneath the stored positions.
  Seven of the eight sites were then verified by disabling each one *alone* and
  confirming the suite goes red at the step that names it. The eighth — the
  rollback inside `apply_change` — is unreachable with a warm cache, because
  the forward invalidation a few lines above it has already emptied the cache
  and nothing in between queries it. It is kept, and the code says exactly that
  and why it stays.
- **Done.** `RwLock<HashMap<id, Arc<Mutex<Document>>>>`: the registry lock is
  held only to look a handle up, and the work happens under that document's own
  lock. `a_slow_operation_on_one_document_does_not_block_another` in
  `tests/operations.rs` holds one document's lock on a worker thread and reads
  another from the main thread; with the old global lock it deadlocks and times
  out. The per-document lock is not reentrant — noted in `AGENTS.md` §7.

### P2. Backend feature parity still missing

**The bar is WPS *and* PDFGear, not WPS alone**, set by the user. Where the two
disagree, the more capable behaviour wins — the target is "a user coming from
either app does not find something missing", not parity with one product's
feature list. Anything either of them does to a PDF belongs in scope here.

Keep every operation residue-safe and append-only. Sizes are rough: **S** is a
day or less, **M** a few days, **L** a week or more, **XL** its own milestone.

**A. Access and security** — password opening and protection management are
implemented at the codec/API-declaration level; redaction and signatures remain.

| # | Item | Size |
|---|---|---|
| A1 | **Done.** Standard-handler revisions 2–6 open, edit and save while staying encrypted. `openDocument(bytes, format, password)` supplies a real user password before object parsing; a wrong one refuses. See `codec/pdf/crypt.rs`, `tests/pdf_encryption.rs`, and `AGENTS.md` §4c. | — |
| A2 | **Done and bridged; focused gate 9/9.** `pdfSecurityInfo` distinguishes user/owner authentication and reports all eight `/P` flags. `setPdfSecurity` sets, changes or removes protection with AES-256 R6; an existing protected file requires owner authentication and a signed rewrite requires explicit consent. Permissions are reported/advisory, not a generic edit capability policy. | — |
| A3 | **Done and bridged; focused gate 8/8.** `redactPdfDocument` deletes the drawing objects under each region before painting an opaque replacement, so the text is unsearchable afterwards rather than merely hidden. A region must cover an object completely; partial coverage, shared Form XObjects, clipping paths, foreign `/PieceInfo` and damaged programs refuse. The save is append-only, so `sourceRevisionRetained` is true and permanence needs a following `optimizePdfDocument`. | — |

**B. Annotation and markup** — **complete**, bar one item declined with a reason.

| # | Item | Size |
|---|---|---|
| B1 | ~~Highlight, underline, strikethrough over selected text~~ — **done**, plus squiggly. `addPdfCanvasMarkup`, one region per line of the selection. | — |
| B2 | ~~Sticky notes and comments, with replies and author/date~~ — **done**. `addPdfCanvasNote` and `addPdfCanvasReply`; `/IRT` threads read back as `replyTo` on each element, and deleting a mark takes its thread in one undoable step. | — |
| B3 | ~~Shapes: rectangle, ellipse, line, arrow, polygon~~ — **done**. `addPdfCanvasShape` and `addPdfCanvasPolygon` (closed or open). | — |
| B4 | ~~Text boxes and callouts~~ — **done**. `addPdfCanvasTextBox`, wrapped and measured, with an optional `/CL` pointer whose meeting point with the box Titan works out. | — |
| B5 | ~~Stamps~~ — **done** for a text stamp, sized to its frame. **A custom *image* stamp is deliberately not offered**: `addPdfCanvasImage` already puts a picture on a page, and a second way to do it would be a second thing to maintain. | — |
| B6 | ~~Move, resize, restyle and delete *existing* annotations~~ — **done**. Moving edits the dictionary in place (`/Rect` plus `/QuadPoints`, `/L`, `/Vertices`, `/InkList`, `/CL`, `/RD`); restyling **adopts and redraws** the mark, keeping every key Titan does not model. Refused only for kinds whose picture cannot be read back — a `/Stamp`, an `/Ink` — and for a `/Widget`; see `AGENTS.md` §4d and §5. | — |
| B7 | ~~Appearance streams for everything above~~ — **done**. Every mark carries `/AP /N`. See `AGENTS.md` §4d. | — |

**C. Forms**

| # | Item | Size |
|---|---|---|
| C1 | **Done.** Read `AcroForm` fields, inheritance, widget geometry, values, options and flags. | — |
| C2 | **Done.** Fill/clear text, checkbox, radio, dropdown and list fields with form-specific undo/redo and regenerated appearances. | — |
| C3 | **Done.** Flatten filled widgets into page content and remove interactivity append-only. | — |
| C4 | **Declined.** XFA is a separate proprietary XML application runtime, not an AcroForm feature; Titan reports it as unsupported. | — |

**D. Links and navigation — complete**

| # | Item | Size |
|---|---|---|
| D1 | ~~Create, edit and delete links: URLs and internal destinations~~ — **done**. `/Link` annotations expose `linkTarget`; add URL/page rectangles, retarget to URL/page/name, and delete through the ordinary canvas call. Foreign opaque actions survive until explicitly replaced. | — |
| D2 | ~~Bookmark/outline tree: create, rename, reorder, delete~~ — **done**. Pre-order bridge rows carry `parentId`/`siblingIndex`; source dictionaries are overlaid rather than rebuilt, subtree deletion is one undo step, and untouched `/XYZ` views survive. | — |
| D3 | ~~Named destinations~~ — **done**. List/add/rename/retarget/delete; modern `/Names/Dests` plus legacy catalogue `/Dests`; page deletion proceeds after the last target is moved/removed. Opaque name references refuse rather than dangle. | — |

**E. Page operations — complete.** All operations below are bridged.

| # | Item | Size |
|---|---|---|
| E1 | ~~Rotate a page~~ — **done**, `rotatePdfCanvasPage`, quarter turns only | — |
| E2 | **Done.** Crop in displayed coordinates through an incremental page dictionary replacement. | — |
| E3 | **Done.** Duplicate a page as an independent object graph. | — |
| E4 | **Done.** Extract selected pages; the public contract is source order with duplicates collapsed, while explicit duplicate/reorder calls provide those semantics. | — |
| E5 | **Done.** Split into one valid PDF per source page. | — |
| E6 | **Done.** Merge password-aware inputs by keeping the first PDF as the exact prefix and importing later page graphs. | — |
| E7 | **Done.** Import selected pages in requested order, retaining duplicates and remapping object/resource references. | — |
| E8 | ~~Export pages as images~~ — **done**, `renderPdfPagePng` and `pdfPagesToImages` | — |

**F. Objects**

| # | Item | Size |
|---|---|---|
| F1 | **Done.** Normalized source crop plus rectangle, rounded-rectangle and ellipse masks persist through reopen. | — |
| F2 | **Done.** Isolated opacity and PDF blend modes persist without leaking graphics state. | — |
| F3 | **Done.** Replace pixels while retaining quad, crop, mask, opacity, blend, group and stacking. | — |
| F4 | **Done.** Rectangle selection and atomic batch transform/delete/duplicate/lock. | — |
| F5 | **Done.** Persistent group/ungroup with whole-group selection and transformation. | — |
| F6 | **Done.** Align, distribute and page/element snapping with reported guides. | — |
| F7 | ~~Freehand ink~~ **done** | — |
| F8 | ~~Copy an inline image~~ **done** | — |

**G. Document-wide**

| # | Item | Size |
|---|---|---|
| G1 | **Done.** Text/image watermarks across a deduplicated page selection, with opacity/rotation and persistent semantic identity. | — |
| G2 | **Done.** Left/centre/right headers and footers with `{page}`/`{pages}` expansion. | — |
| G3 | **Done.** Page and zero-padded Bates sequences with prefix/suffix and nine positions. | — |
| G4 | **Done.** Colour/image page backgrounds emitted as true underlays and atomically replaced/cleared. | — |
| G5 | **Done and bridged; focused gate 5/5.** Explicit full rewrite compacts revisions, downsamples images, subsets compatible CID fonts, deduplicates safe resources, drops orphans, preserves encryption, and preflights signature invalidation. | — |
| G6 | **Done and bridged; focused gate 8/8.** Explicit append-only flattening preflights all pages, installs annotation/widget appearances with `/BBox` and `/Matrix`, removes interactivity atomically and preserves encryption. It refuses XFA, signatures, missing appearances, optional-content/tagged annotations, `/PieceInfo` and damaged inputs. | — |

**H. Structure and accessibility**

| # | Item | Size |
|---|---|---|
| H1 | **Done and bridged.** List layers, report locked state, toggle editable visibility, and edit content membership without rebuilding foreign OCG/OCMD dictionaries. | — |
| H2 | **Done and bridged.** Read/reorder tagged-PDF structure trees while preserving unmodelled dictionary keys. | — |
| H3 | **Done and bridged.** Patch existing figure alt text or tag an untagged image with a new Figure/MCID/ParentTree entry. | — |
| H4 | **Done and bridged.** Read and replace a complete page reading order atomically; missing/duplicate/stale/unsafe inputs refuse. `tests/pdf_structure.rs` is 8/8 green for H1–H4. | — |

**I. Conversion** — Titan already owns DOCX/XLSX/PPTX codecs, which is most of the work already paid for.

| # | Item | Size |
|---|---|---|
| I1 | **Done and bridged; focused gate 5/5.** `convertPdfDocument(bytes, password, to)` infers born-digital text into Word paragraphs, Excel per-page sheets with typed cells, and positioned PowerPoint boxes; image-only pages keep a faithful raster and report the need for OCR. Protected sources convert with their password and a wrong one refuses before any package is produced. Unsupported targets refuse before the source is decoded. | — |
| I2 | ~~PDF to images~~ — **done** | — |
| I3 | **Done.** Every supported editable format exports to PDF, and `convertDocumentToPdf(bytes, from, fontBytes)` embeds a caller-supplied font so CJK, Devanagari, Hebrew and non-BMP text export instead of hitting the WinAnsi ceiling. Western runs still take a standard face, and a glyph neither the standard faces nor the chosen font can draw still refuses rather than emitting a blank box. Image→PDF produces one genuinely image-only page per validated JPEG/PNG. | — |

**J. OCR**

| # | Item | Size |
|---|---|---|
| J1 | **Done and bridged.** `persistPdfOcrLayer` writes recognized words over the scan in text rendering mode 3 — positioned and selectable, never painted — so the page looks identical and is searchable after saving and reopening. The scan is kept; each run is marked as an `OcrLayer` decoration so a later session can find or remove the layer, and a second layer over the first is refused rather than stacked. Non-Latin text needs `registerPdfFont` first or the call refuses. | — |
| J2 | **Done.** `clearPdfOcr` discards results and puts pages back on the plan, so a bad first pass can be redone. A page that **already has text** can now be recognised too: the engine still reads the whole page — teaching both native channels about regions was not worth it — and words landing on existing text are dropped when results are applied, so a mixed page gains searchable words over its pictures without doubling the ones it had. A page with no pictures is refused, which keeps born-digital documents away from the native engine, and a run where every word was a duplicate refuses rather than reporting a silent no-op. | — |
| J3 | **Done and verified on a simulator.** `.github/workflows/ios.yml` compiles `ios/Runner/PdfOcrChannel.swift` on a GitHub macOS runner and then runs `integration_test/pdf_ocr_channel_test.dart` against a booted simulator. Both green: the Swift compiled first time with no Vision API drift, and the bottom-left to top-left coordinate flip — written long before and never once executed — is correct. **No Apple Developer account was needed**; `--no-codesign` and the simulator both run unsigned. The test builds its own scan (writes text, rasterises, re-wraps as an image-only PDF) because a fixture scan drawn by a script holds no glyphs an engine could read. | — |

**K. Render payload for a canvas** — the bridge exposes bounds, labels and a
whole-page raster. Everything remaining here is backend API work and does not
authorize building UI.

| # | Item | Size |
|---|---|---|
| K1 | **Done, with a documented ceiling.** Whole-page RGBA/PNG raster plus `renderPdfPageRegion(bytes, password, pageIndex, scale, region)` for viewport tiles. A tile at the page edge is clamped rather than refused, so tiling needs no special case for the last row and column. **It is not yet cheaper to render than a whole page, only cheaper to carry**: `hayro::render` takes a scale but no origin, so Titan draws the page and cuts the rectangle out. The saving is the bridge payload — a 512x512 tile is a megabyte where the page behind it at 8x is over a hundred — and `MAX_PIXELS` still applies to the whole page. The upstream fix is small: add `x_offset`/`y_offset` to `hayro::RenderSettings` and pre-multiply `Affine::translate`. This signature will not change when it lands. | — |
| K2 | **Done and bridged.** `pdfCanvasImagePreview(id, elementId)` returns the embedded picture's own bytes — a JPEG untouched, a Flate-stored image inflated and re-encoded as PNG — plus its natural pixel size. Deliberately not downscaled in Rust: both platforms decode straight to a requested size, so sampling there beats decoding twice, and a photograph is not re-encoded to show a thumbnail of it. Async, because inflating and PNG-encoding is real work. | — |
| K3 | **Done.** A `VectorPath` element carries `pathPoints` in display order and `pathPaint` (fill, stroke, line width). Colour operators (`g`/`rg`/`k`/`sc`/`scn` and their stroke forms) and `w` live in the graphics state that `q`/`Q` saves and restores; CMYK is converted to RGB. Two documented approximations: curve operators contribute control points as vertices rather than true cubic segments, and `sc`/`scn` in a separation, indexed or pattern space returns nothing rather than guessing. | — |
| K4 | **Done.** `clipPoints` is the innermost clipping path in display coordinates and `clipBounds` is the intersection of every clip in force. Both are needed: PDF intersects nested clips, so reporting only the newest shape would let a canvas paint outside an enclosing window. A zero-sized `clipBounds` means nothing of the element is visible. | — |
| K5 | **Done.** Every element reports the transparency the *file* draws it with: the content walk already tracked `gs`/`/ExtGState`, but applied `ca`/`BM` only to Titan's own decorations, so anything the document itself drew came back opaque and Normal. A canvas rendering that payload drew a tinted watermark as a solid block. Covered by `the_pages_own_transparency_reaches_the_render_payload`. | — |
| K6 | **Done.** The vector paths and images a Form XObject draws now reach the payload; text inside forms already did. Children carry the form's object id as their `sourceStream` and are **locked**: a form's placement comes from its matrix and the operation that invokes it, so an object inside one cannot be moved alone, and duplicating one is refused because its resource name lives in the form's dictionary rather than the page's. Nested forms recurse to a depth of 8. | — |
| K7 | **Done and bridged.** Every element reports `layerIds`, `layerName` and `layerHidden`, taken from the innermost `/OC` marked-content scope enclosing it. The ids are the ones `pdfLayers` reports, so a canvas can join an element straight to the layer a UI lists — the layer *membership* ids cannot be joined that way, because they address structure-editor sessions rather than canvas elements. `layerHidden` is an OR over every enclosing scope: nesting hides content as soon as one level is off, and a renderer that ignores it draws content the file hides. | — |

> **Superseded.** The continuation order below was written while P2 was in
> flight and every item in it is now done — A2, G5, G6, H, I3, J and K are all
> complete and bridged. It is kept because the *sequence* it records is how the
> milestone was actually driven, and that is worth knowing. **For live status
> and the next task, read [`TASK.md`](TASK.md).**
>
> *Current continuation order (2026-08-13): finish H's thin bridge, format,
> regenerate all pending A2/G5/G6/H/I3 bindings and execute bridge tests. In
> parallel, harden I1 and implement A3, then continue with the remaining I3
> font path, J and K.*

Two of the original P2 entries are already done, and both came out of the same
conversation:

- **Freehand ink — done.** `add_ink_element` writes strokes into the page as
  vector paths, so a signature can be *drawn* rather than only pasted as a
  transparent image. See "Drawing a signature" below.
- **Copying an inline image — done.** See "Copying an image with no resource".

The bridge now exposes whole-page raster output, but not enough structured
render payload for a faithful editable canvas: tiles, image previews, vector
path and paint, clipping, opacity/blend, Form drawing, and layer state remain
backend API work.
This is logic/API work; it does not authorize building UI.

### Drawing a signature

`PdfCanvas::add_ink_element(page_index, strokes, width, color)` takes one list
of points per continuous movement of the finger or pen, in displayed page
coordinates, and writes them into the page as vector path operators — sharp at
any zoom, a few hundred bytes, no bitmap. A stroke of one point is a dot, drawn
as one with a round cap, which is what the dot on an "i" is.

The design decision that made everything else free: **the strokes are stored
normalized into the element's own box**, in the same unit-square convention an
image uses. Moving, resizing, duplicating and deleting then go through exactly
the same code as every other object, with no transform rules of its own. The
points are mapped to the page in Rust rather than by emitting a `cm`, so the
line width stays the width the user asked for instead of being scaled by the
size of the box.

`transform_element` and `duplicate_element` refuse a `VectorPath` read from a
PDF, because its drawing state — colour, dash, clipping, blend — is not
modelled. A drawing Titan made is the exception and is allowed through: every
stroke, width and colour is known exactly, because Titan produced them.

The element box holds the **ink**, not the centre line: half a stroke width on
each side, or half the stroke sits outside the selection the user drags. It is
also what stops a dead-straight line having a degenerate box. On reopen the same
drawing measures as its centre line, because the file records a path and not the
pen that drew it.

### Copying an image with no resource

An image written inline in the drawing program (`BI … ID … EI`) has no XObject
to point a second `Do` at, which is why copying one was refused. The element now
carries the original run, and a copy re-emits those bytes verbatim under a new
placement matrix — no resource needed and no decoding step to get wrong, so the
copy is the same picture down to the byte. Held in an `Arc`, because elements
are cloned into undo history on every edit and an inline image is pixels.

The bridge exposes object bounds/labels and whole-page raster output, but not
enough structured payload for a faithful future canvas: tiles, image previews,
vector path and paint, clipping, opacity/blend, Form drawing, and layer state
remain backend API work. This is logic/API work; it does not authorize building
UI.

### Over-refusals found by auditing §5 of `AGENTS.md`

Separate from P0/P1/P2. Three entries in the "deliberate limitations" table
refused more than their own stated reason required — capability gaps written up
as design decisions. All three are now lifted.

- **Done: a created PDF can be written in any script a registered font covers.**
  `writer.rs::write_text_pdf_with` embeds a Type0/CIDFontType2 font and draws
  the whole document through it; `Document::encode` passes the font the caller
  registered. CP1252 text is byte-identical to before, font or no font — an
  ASCII document must never grow a font program. Building this surfaced an xref
  off-by-one of exactly the kind the comment in `PdfWriter::new` warns about:
  the blank PDF came back "damaged" because the table declared one object past
  the end. `highest_object` now computes it in one place.
- **Done: one string of a kerned line can be edited.** The compensating number
  goes *inside* the `TJ` array, immediately after the edited string, which is
  the only position from which it can hold the following strings still. Fixture
  `titan-kerned.pdf` draws `[(Wave) -80 (form) 30 (Editor)] TJ`; the test edits
  the first string and asserts the *untouched* neighbours do not move, which is
  the thing the refusal existed to protect. Verified against three
  reintroductions: the old refusal, the wrong sign, and no compensation at all —
  the last two move a neighbour by 33 and 65 points respectively.
- **Done: text inside a Form XObject drawn once is editable.**
  `text.rs::form_use_counts` counts `Do` references to each form across the
  whole document, telling a form drawn once (safe — its content has no other
  use) from one drawn several times. The count is across the document on
  purpose: "used once on this page" is a different and useless claim, and the
  test catches a per-page implementation.

  Both halves landed together, as they had to: `TextItem.source_stream` and the
  canvas element carry the owning stream's `ObjectId`; the editor's mutations
  are keyed by `(Option<ObjectId>, usize)` instead of by operation alone; and
  `rewrite_form_streams` emits a replacement stream object per edited form
  beside the page's. Unlocking the text first would have patched the page with
  offsets belonging to the form — the corruption the refusal existed to prevent.

  Two things the plan did not anticipate, both caught by driving a real edit
  through to a saved file rather than by unit-testing the pieces:

  - A form carries its **own `/Resources`**. The font lookup was reading the
    page's, so an edit inside a form failed with "the page does not declare the
    font resource /FA". Fixed by `stream_fonts`, which resolves fonts from the
    stream that actually draws the run.
  - The pre-save integrity checks indexed the **page's** operation list even for
    an element sourced from a form, so a perfectly good edit was rejected with
    "that text object points at a PDF string that is no longer there". Fixed by
    `edit_streams` plus per-element operation resolution.

  Tests: `a_form_drawn_once_is_told_apart_from_one_drawn_twice`,
  `text_inside_a_single_use_form_is_editable_and_a_shared_one_is_not`,
  `text_in_a_form_drawn_twice_still_refuses_editing`, and
  `text_inside_a_single_use_form_can_be_edited_and_saved`, which is the one that
  matters — it reopens the written file and reads the new text back.

## Immediate commands for the next agent

Read `HANDOFF.md` first — it says what to work on and why, in order. This
section is only how to confirm the tree before you start.

Use the environment from `AGENTS.md` §4, then:

```bash
cd /var/titan/rust
cargo fmt --all --check
cargo test
cargo clippy --all-targets -- -D warnings
rg -n 'PDFREC|dbg!|eprintln!' src tests
```

**The tree was left green** (676 Rust tests, 37 bridge tests, clippy and fmt
clean, APK `REAL_EXIT=0` on all three ABIs), so any failure here is something
you just did rather than something inherited.

P0, P1 and P2 groups B–I are complete and bridged. A1–A3 are done; signatures were
declined by an explicit decision recorded in their rows above. Continue from the
open rows — K first — not from the historical 2026-08-11 ordering.

Read the exit code **directly**. Do not pipe a command into `tail`/`grep` and
read `$?` from the pipeline: it reports the *last* stage, and that has produced
two false "passing" reports in this project, including one for a failed APK
build in the most recent session.

After any public API change run `flutter_rust_bridge_codegen generate`; never
edit `lib/src/rust/` or `rust/src/frb_generated.rs` by hand. The order is
**fmt → codegen → build**, because `cargo fmt` after codegen breaks the FRB
content hash.

Finish with every command in the `AGENTS.md` §4 gate, including the release APK,
and inspect the fresh log's `REAL_EXIT=` and the embedded Rust libraries:

```bash
unzip -l build/app/outputs/flutter-apk/app-release.apk \
  | rg 'lib/(armeabi-v7a|arm64-v8a|x86_64)/librust_lib_titan.so'
```

The APK is not optional. `cargo test`, clippy and fmt all run on a 64-bit host;
`armeabi-v7a` is 32-bit, and a `usize` literal that does not fit there passed
every host check and broke the phone build in the most recent session.
