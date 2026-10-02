# Remaining: Redact

Last updated 2026-10-02. Start here.

## Where it stands

Redact works on real files and is live at https://tensoractivity.com/OnePdf/
(`www.` redirects there). What a box covers only part of is cut where the box
is: letters, shapes, pictures, forms, shadings. Afterwards, three checks run:

- **No letter left:** if a letter a box hides can still be read anywhere on a
  redacted page, the redaction is refused (`letters_left_under`).
- **No original left:** every picture and form a redacted page no longer
  draws is taken out of its resources, and the page's thumbnail is dropped
  (`drop_undrawn_xobjects`). Before this, "Also remove it from the file's
  history" kept the original, uncut scan in the file.
- **Usage rights are not a signature:** the IRS W-9's "signature" is Adobe's
  Reader-extensions stamp (`/TransformMethod /UR3`), so it no longer blocks
  redaction. A real signature asks "This file is signed" on the web and the
  phone.

Verified in Chrome against the production build, locally and live
(`scratchpad e2e.mjs`): a line on a page background, a Chromium receipt (the
account number mid-line, a word on the gradient header, part of the photo with
the whole PNG beside it), `mail2.pdf`, a JPEG scan, a CCITT fax scan, and the
W-9. In each case the saved file no longer had the boxed words, nothing outside
the box was lost, and only drawn pictures were left in it, the scan's black
under the box.

## Left to do

1. **Run the redaction integration tests:**
   `cargo test --release --no-default-features --features api --test pdf_redaction`.
   It last ran green before two changes: the usage-rights test and the
   `before_cover` helper, which now finds the revision before the cover rather
   than assuming the cover is last. Both compile.
2. **The Word corpus test** (`--test office`,
   `every_document_in_the_word_corpus_converts`) was stopped after 14 minutes
   on this 2-core server and not re-run. Nothing changed in the converter.
3. **Your own files** on the Windows machine (the CVs, the Canva and Figma
   files, the certificate, the Gmail receipt) have not been tried. Use
   `examples/redact_probe.rs` (it now also renders and fails on pixels changed
   outside the box), or the live site.
4. **Pillow-made PDFs open read-only.** Pillow writes its xref's first entry
   with generation 65536, one past the maximum, so the engine treats the file
   as recovered and refuses every edit. Tolerating that one entry would fix
   it.
5. **A cut JPEG grows a little** (the scan: 366 KB to 381 KB): the encoder
   writes no chroma subsampling.
6. **The phone** gets all this only once the APK is rebuilt (see memories
   `apk-build-hides-rust-failure` and `bridge-codegen-version`; the API did
   not change). It has not been tried on the TECNO phone.
7. **Mobile parity** (your question): both front-ends call the same Rust
   engine (`redactPdfDocument` → `redact_pdf_with_password`), compiled for
   wasm32 and for Android arm64. Nothing in redaction is platform-specific.
   The only engine code that differs by platform is the clock
   (`core/time.rs`), font discovery (`fontset.rs`: Android reads
   `/system/etc/fonts.xml`) and `rust_xlsxwriter`'s wasm feature. So native
   `cargo test` exercises what the phone runs. Not yet checked on a device.
8. **The site's page titles are empty:** `src/entry-server.tsx` says
   `scripts/build-site.mjs` pre-renders each page's head, but that script was
   never committed.

## Deploying again

See "Hosting" in `OnePDFWeb/README.md`. The build needs Node 22 (the server
has 18; a copy was used from the session scratchpad), `npm run setup` once,
and about 9 minutes for `npm run wasm`. nginx's block is in
`/etc/nginx/sites-available/tensoractivity.com` (backup of the version
before it in `/etc/nginx/backup-20261002/`), copied to
`/var/TensorActivity/deploy/nginx/` (uncommitted there, alongside other
uncommitted work).
