# Remaining: make Redact work on real files

Last updated 2026-10-02. Start here.

## What the user asked

1. "The redact feature is not working": pressing **Apply** in the web app shows
   `could not encode this document: page 1 redaction touches only part of a text object; expand the region…`.
   Fix it, test it on PDFs on this machine, and start it on localhost so the
   user can try it themselves.
2. "I have been working on the PDF engine and only checking WASM. Will the
   engine be as good on mobile and other platforms?" This still needs an
   answer, backed by a check (see step 7).

## Why it failed

The engine (`src/codec/pdf/redact.rs`) removes whole objects and **refused**
any box that covered only part of one. On real files that is almost every box.
A native probe over the user's PDFs, before the fix, found:

| File | What the box hit | Refused |
|---|---|---|
| Gmail receipt, `mail.pdf`, mail-tester report (browser-printed) | page-sized background rectangles | 111–145 of 150 boxes |
| Canva CV `Documents\me@quahhar.com (4) (2).pdf`, Figma `Downloads\Rizqua Brand Identity.pdf` | whole-page Form XObjects, often nested and shared | every box |
| Certificate `Documents\Blue and White … Certificate.pdf` (a picture only) | the page-sized image | every box |
| Word CV and proposal | neighbouring runs kerned 0.05 pt into the box | about 1 box in 5 |
| W-9 `OnePDFWeb/test-files/fillable-form-w9.pdf` | "would append a change after N signature(s)" | every box |

## What is done (pushed, commit `e568af3`; compiles, NOT yet verified)

The new pre-pass `cut_partly_covered` (`src/codec/pdf/redact_cut.rs`) runs before
the old pass and cuts everything a box covers only part of:

- **Unshare walk:** a partly covered form drawn in several places gets its own
  copy for this use (new object, new `/RedactedFormN` name, inline Resources).
- **Cut walk:** goes through the page stream and, recursively, through partly
  covered forms, tracking the CTM and the dash state:
  - **Text** (`redact_text.rs`): a letter goes if the box covers at least 30%
    of its width and 40% of its height. Covered letters become a `TJ` gap of
    their width, so nothing else moves. A sliver (Word kerning) stays.
  - **Paths** (`redact_path.rs`):
    - Fills: clipped to the 4 convex pieces of the box's outside, written as
      one path, so there are no seams. Exact Bézier splitting.
    - Strokes: cut at the box's edges; dashed pieces get their own phase.
  - **Images** (`redact_image.rs`): decoded through hayro-syntax
    (`decoded_image`, which covers DCT, JPX, JBIG2, CCITT and Flate). Covered
    pixels are set to black in the picture's own colour space. The picture is
    written back as a new XObject under `/RedactedImageN`:
    - JPEG stays JPEG, at a quality estimated from its DQT table.
    - Fax and JBIG2 become 1-bit Flate.
    - Everything else becomes Flate.
    - SMask and Mask are cut too.
  - **Shadings** (`sh`): wrapped in an even-odd clip that excludes each box.
  - **Inside a form**, anything wholly under a box is removed by the walk
    itself, because the canvas cannot delete locked form children.
- **`redact.rs` second pass:** a partly covered Text, VectorPath, Image, Form,
  Shading or Unknown element is now **skipped** (it has already been cut)
  instead of refused. Whole objects are still deleted by the canvas, as before.
  The old "partially covered form" refusal is gone.
- **Still refused:** a painted clipping path (`W f`); an inline image (`BI`)
  partly under a box; text whose letters can't be measured; a picture hayro
  can't decode, or one whose decoded size differs from its dictionary.
- Supporting changes:
  - `canvas.rs`: `display_matrix(page)` and `text_run_bounds` added;
    `xobject_geometry_in`, `transformed_unit_square`, `matrix_from_object`
    and `operation_matrix` are now `pub(crate)`.
  - `font.rs`: a standard-14 font without `/Widths` now uses its real metrics
    (from the previous session).
- Tools:
  - `examples/redact_probe.rs` tries many boxes per real file and tallies
    refusals. `PROBE_DETAIL=1` prints the partial elements behind each refusal.
  - `OnePDFWeb/web/scripts/try-redact.mjs` drives the real app in Chrome.

## What to do next, in order

1. **Tidy:** fix the one build warning (`Path::stroke_outside` is used only by
   tests; mark it `#[cfg(test)]` or make the tests use `StrokePiece::outside`).
2. **Unit tests:**
   `cargo test --release --lib redact` (tests in `redact_path`, `redact_image`
   and `redact_text`), then `cargo test --release --test pdf_redaction`.
   - Expect `partial_shared_forms_painted_clips_and_piece_info_refuse_before_output`
     to fail: it asserts a refusal for a partly covered **shared form**, which is
     now cut instead. Update it to assert the cut. The painted-clip and
     PieceInfo refusals in that test should still hold.
   - Add tests:
     - background rect + box → hole;
     - a scan image + box → pixels black, rest unchanged;
     - a nested shared form + box;
     - a dashed stroke + box;
     - a 0.05 pt sliver neighbour stays.
3. **Probe the real files.** Build with
   `cargo build --release --example redact_probe`. Copy the exe to a scratch
   dir and run one process per file, in parallel:
   ```
   PROBE_DETAIL=1 redact_probe.exe "<file>"   # prints REFUSED/PROBLEM/SLOW lines and a tally
   ```
   - Files:
     - `OnePDFWeb/test-files/{research-proposal,fillable-form-w9}.pdf`
     - `Downloads\Okoh Faith Uchechukwu - CV.pdf`
     - `Downloads\Okoh_Faith_Uchechukwu_CV .pdf`
     - `Downloads\Rizqua Brand Identity.pdf`
     - `Documents\me@quahhar.com (4) (2).pdf`
     - `Documents\Blue and White Modern Traditional Completion Certificate.pdf`
     - `Documents\Gmail - Fwd_ Receipt…pdf`
     - `Desktop\mail.pdf`
     - `Desktop\mail-tester-report-test-km3saazv8.pdf`
   - Target: no `refused` except the deliberate cases above, and no `PROBLEM`.
     `PROBLEM` means text is still readable under the box, or text clear of
     the box went missing.
   - The probe does **not** yet check rendering. Add a check: render before
     and after with `raster::render_page_with_password` and compare pixels
     outside the boxes. That catches a wrong fill cut, a shifted dash, or a
     re-encoded picture whose colours changed (watch CMYK JPEGs with
     `/Decode`).
4. **Signed files (the W-9).** The web app always passes
   `allowSignedDocumentChange: false`, so every signed file fails.
   - First check what the W-9's "signature" is. It is probably a usage-rights
     `/Perms /UR3` dictionary, not a real signature; if so, the engine's
     `signature_count` (redact.rs) arguably should not count it.
   - For real signatures, add a confirm ("This file is signed. Redacting
     breaks the signature.") and retry with `true`:
     - web: `OnePDFWeb/web/src/app/Workspace.tsx` `applyRedactions`;
     - phone: `app/lib/src/ui/editor_screen.dart`.
   - Keep UI text minimal (the user hates extra text).
5. **Browser engine.** In `OnePDFWeb/web`, run `npm run wasm -- --only engine`
   (about 8 min, or about 26 min from scratch). Check free space on C: first,
   then:
   - `npm run test:flows` and `npm run test:tools`;
   - `node scripts/try-redact.mjs "<file>" partial` (also `words`, `loose`)
     on the files above.
6. **Start it for the user:** `npm run dev` in `OnePDFWeb/web`, then
   http://localhost:5173. Tell them which files and boxes were tested.
7. **Mobile parity (the user's question).** Facts so far:
   - Both front-ends call the same engine entry point,
     `redactPdfDocument` → `src/api/document.rs` → `redact_pdf_with_password`.
     It is one Rust crate compiled for wasm32 and for Android arm64.
   - Platform-specific engine code is small:
     - `src/core/time.rs`: the wall clock comes from JS `Date` on wasm;
     - `src/codec/pdf/fontset.rs`: Android discovers system fonts from
       `/system/etc/fonts.xml`; other targets use only the fonts they are
       given;
     - `Cargo.toml`: `rust_xlsxwriter` gets its `wasm` feature on wasm only.
   - So engine logic is the same everywhere. Native `cargo test` exercises the
     same code the phone runs. Fonts differ by design: the web installs Noto
     fallbacks and library fonts.
   - The phone only gets this fix once the APK is rebuilt. Read memories
     `apk-build-hides-rust-failure` (grep the log for SEVERE) and
     `bridge-codegen-version`. The API did not change, so no codegen is needed.
   - Ideally, run the redaction on the TECNO test phone.
8. **Commit and push.** `git fetch`, then
   `git merge-base --is-ancestor origin/main master` (merge if needed; never
   force-push), then `git push origin master:main`. Delete this file, or
   update it, when done.

## Build notes for this machine

- The first `cargo build --release` after the release folder was reset took
  **47 min**, almost all of it dependencies. After a change to the `one_pdf`
  lib it takes about 4 min. VS Code's rust-analyzer starts its own `cargo
  check` and competes for CPU.
- C: runs nearly full (9–18 GB free during this work). Before a big build,
  `cargo clean --profile dev` frees about 8 GB and leaves the release and
  wasm builds alone.
- The release build and the wasm build share the `target/` lock, so they run
  one after the other.
