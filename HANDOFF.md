# Handoff — 2026-09-18

Read this first. `HANDOFF_TEXT_EDITING.md` is the running log of the text
editor and is still accurate for that; this file covers what changed on
2026-09-18 and what is left.

**2026-09-23:** an audit before the UI goes to design, run in Chrome against
the WebAssembly build and the user's CV, is the last section of
`HANDOFF_TEXT_EDITING.md` ("the audit before design"). It fixed engine width
tables, tracking, fallback faces and mark placement, gave the web a font source
(₦ and Yoruba now type), made document properties an ordinary undoable edit in
both apps, and fixed the web editor's layout on open. Its "Left undone" list is
current; item 5 below (redactions as screen state) and the others here still
stand.

## What the session was asked for

Make OnePDF an enterprise-grade PDF reader, editor and creator: every feature a
PDF editor has, in both front-ends, with no shortcuts that leave technical debt.
Keep the prototype UI. And a direct question — *should I build a signing
certificate myself?*

## The answer to the certificate question

**For building and proving the pipeline, yes. For documents other people must
trust, no, and no code change will make it otherwise.**

A self-signed certificate seals a document exactly as strongly as a purchased
one: the cryptography is identical, and any later change to the bytes is
detected. What it cannot do is tell a reader *who* signed. Acrobat shows a
self-signed signature as yellow "validity unknown", never green, because the
issuer is not on Adobe's Approved Trust List. Trust is a statement about who
vouched for the key, not about the mathematics.

So the signer takes **any PKCS#12** (`.p12`/`.pfx`) the user supplies. Buying an
AATL certificate later needs no code change at all — it drops into the same
"Open a certificate" button. Generating one in the app is offered beside it, and
the UI says plainly what it is worth.

## Engine: what is new

### Cryptographic signatures — `src/codec/pdf/sign.rs`, `identity.rs`

Previously absent by decision (the old note in `security.rs` explained why).
Now implemented end to end.

- **Signing.** `sign_pdf(bytes, password, identity, options)` appends an
  incremental update carrying a signature dictionary, a signature widget and, if
  asked, a drawn appearance. `/ByteRange` and `/Contents` are written as
  fixed-width placeholders and patched in place afterwards, so no byte moves
  between the digest and the write. The original file comes back unchanged at
  the front of the result — which is what lets the signature cover it.
- **The CMS.** A detached `SignedData` (`adbe.pkcs7.detached`) with signed
  attributes: contentType, messageDigest, signingTime, and
  `signingCertificateV2` (RFC 5035), which pins the signature to one exact
  certificate so it cannot be replayed under another holding the same key.
  SHA-256 with RSA or ECDSA P-256.
- **Certification.** `/DocMDP` with the three permission levels, `/Perms` in the
  catalogue, and the rule that a document may only be certified once and only
  before anything else signs it.
- **Verification.** `verify_pdf_signatures` re-parses the finished file from
  scratch, re-derives the ranges from what the file says, and re-computes the
  digest. It reports three findings *separately* — the bytes are unchanged, the
  signature matches its certificate, it covers the whole document — and never
  collapses them into "valid". Reads SHA-1/256/384/512 so a document signed a
  decade ago can still be looked at; writes SHA-256 only.
- **Identities.** PKCS#12 read and write. Reading copes with PBES2/AES and with
  the legacy PKCS#12 schemes (3DES, RC2, RC4) that Windows and older OpenSSL
  produce — refusing those would mean refusing certificates people actually
  hold. Writing shrouds the key with PBES2/AES-256 under 100 000 rounds.
  `SigningIdentity::self_signed` generates a 3072-bit RSA identity with the key
  usages Adobe looks for.

Tests: `tests/pdf_signing.rs`, 16 of them, all against the *bytes*. The
`/ByteRange` test checks the arithmetic offset by offset; the tamper test flips
one byte of page content and requires detection; the countersigning test checks
that the first signature stays sound but stops covering the whole document; the
visible-signature test renders the page with `hayro` — an independent renderer —
and requires ink where the box was placed. Plus 11 in `identity.rs`.

### Document metadata — `src/codec/pdf/metadata.rs`

Previously absent end to end: nothing read or wrote `/Info`.

The hard part is that a PDF records its metadata **twice** and readers prefer
the XMP packet over `/Info`. Writing only `/Info` therefore looks like it did
nothing in Acrobat. So `read_pdf_info` takes XMP first and falls back to
`/Info` field by field, and `write_pdf_info` rewrites the matching XMP
properties surgically — keeping schemas the engine knows nothing about, which
regenerating the packet would delete.

Adding a title to a document with no `/Info` means adding an entry to the
**trailer**, one of only two things in a PDF that cannot be changed by appending
an object. `edit::append_objects_with_trailer` is new for that.

Tests: `tests/pdf_metadata.rs` (11) and 8 unit tests.

### EXIF orientation, applied

A phone writes the sensor's own pixels and a tag saying which way up the camera
was held. The tag was read and stored and then **ignored**: the compiler said
so, `CanvasImageOrientation::matrix` being dead code. A photograph taken in
portrait was drawn on its side.

Two places needed it. `edit::image_to_canvas` now composes the orientation into
the placement matrix, so the picture is turned upright inside whatever box it
was put in. And `image_document` sizes a page from the shape the picture
*appears* at rather than the shape it is stored at — otherwise building a PDF
from a portrait photograph gave a landscape page with the photograph rotated
into it.

`tests/pdf_image_orientation.rs` (5) proves it by rendering: a two-pixel
picture, red then blue, placed on a page, and which colour landed on the left.
Reading the image back would prove nothing — the stored bytes are identical
either way. Each of the two orientation tests was checked to go red with the
fix disabled, and the two control tests to stay green.

### Smaller engine changes

- `edit::append_objects_located` reports where each appended object landed, so
  the signer patches by offset rather than by searching the file for its own
  placeholder — a search that would work until a document happened to contain
  the same bytes.
- `[profile.dev.package.*]` optimises the crypto crates in debug builds. RSA key
  generation went from tens of seconds to well under one. This is why the app is
  usable in a debug build at all.

## Both front-ends

### Phone (Flutter)

- **Eighteen tools**, grouped into Edit / Comment / Draw / Insert / Protect. The
  row is built from `ToolGroup`, and `ToolGroup.check()` — called by a test —
  proves every tool is in exactly one group. The canvas dispatches on a tool's
  *gesture* (select, rectangle, tap, markup, freehand), so a tool cannot be
  added without being reachable.
- **Ten panels** from a Tools button, built from `_Panel.values`: pages,
  comments, forms, navigation, document, protect, **sign**, accessibility, OCR,
  find & replace. All of these existed as files that nothing imported.
- **Find & replace** leaves a strip over the page with the match count and
  next/previous, and the reader highlights matches.
- **Sign** (`ui/panels/signature_panel.dart`): check what a document carries,
  open a `.p12` or create an identity, sign or certify. Shows the three findings
  separately and prints the certificate fingerprint in pairs.
- **Document properties**: title, author, subject and keywords are editable;
  dates, producer and the document's own custom keys are shown.

`flutter analyze` clean; 88 tests pass.

### Browser (React + WASM)

- The same eighteen tools in `app/tools.ts`, with the same groups and gestures,
  deliberately mirroring the phone's list.
- `app/Panels.tsx`: pages, document properties, comments, forms, navigation,
  sign and protect, as a panel beside the page.
- `PageView.tsx` dispatches all three new gestures — drag a rectangle, tap,
  draw freehand — and shows what is about to be placed while the pointer is
  still down.
- The engine bindings were regenerated and the WebAssembly rebuilt: 176
  functions, including the six new signing and metadata calls.
- `tests/unit/tools.test.ts` reads the phone's own `tools.dart` and checks both
  front-ends offer the same eighteen tools with the same gestures. Two apps
  over one engine should not drift apart, and a copied list is a third thing to
  keep in step.

## Verified

- `cargo test`: **43 binaries, 692 tests, 0 failures** (was 40 / 628).
- `cargo clippy --all-targets`: clean, no warnings.
- `flutter analyze`: clean. `flutter test`: 89 pass.
- `npm run typecheck`: clean. `npm test`: 65 pass (was 60).
- `npm run audit`: every check passes against the CV (see the audit section).
- `npm run test:browser`: every check passes in Chrome against the rebuilt
  WebAssembly — a paragraph edited, moved and saved, the save confirmed to be
  an incremental update of the original bytes, and a scanned receipt recognised
  and retyped.
- The bridge was regenerated with **flutter_rust_bridge_codegen 2.12.0** — the
  pinned runtime version — installed to a scratch root rather than over the
  2.13.0-beta on the PATH.

## The audit — 2026-09-19

Driven in Chrome against a real document (a two-column CV exported by Canva,
35 paragraphs, a 30-entry outline). `OnePDFWeb/web/scripts/audit.mjs` is the
script; `npm run audit -- --pdf <file>` runs it on any PDF, and it defaults to
a fixture so it runs anywhere. It arms every tool, opens every panel, and asks
the engine — not the screen — what the document now says.

Eight defects, all fixed. The first was reported; the rest the audit found.

### 1. Every tool could still edit the text (reported)

Only Select is supposed to reach the paragraphs already on the page. In fact
the paragraph overlay — a layer of buttons over the whole page — had **no tool
check at all**, and neither did the code that picks a paragraph up. So with
Rectangle armed, a click on a line of text opened it for typing and a drag
carried the paragraph away, while the rectangle was never drawn. On a text-
heavy page the new tools barely worked at all.

Three separate paths into the editor, each deciding for itself. Now one rule —
`reachesText`, true only for Select — gates the overlay, the pick-up, the
handles and the page's own click. The phone had the same hole in `_tap` and is
fixed the same way. `audit.mjs` checks all ten other tools.

### 2. A bookmark title with an en dash made a whole outline unreadable

The CV's outline is 30 entries; the app showed none of them and refused to add
one, with *"could not encode this document: could not decode this file: a PDF
bookmark has no readable /Title"*.

The title was `2021 – 2026`. The en dash is the single byte `0x85` in
**PDFDocEncoding** — which is what the specification says a PDF text string is
when it carries no byte-order mark, and which this engine did not implement.
`read_text_string` tried UTF-16, then UTF-8, then gave up. One byte it could
not read disabled the document's whole outline.

That decoder is used by eight modules: bookmarks, form fields, annotations,
tagged-structure alt text, signatures, metadata and fonts. Every one of them
silently failed on an em dash, a curly quote, or any accented letter written
the way the specification says to write it — so a French or German document's
form fields, or any title typed in a word processor, were unreadable.

`decode_pdf_doc` now implements Annex D.2 in full, and a text string can no
longer fail to decode at all. Nine tests in `annot.rs` cover it, including the
exact bytes from the CV and a sweep over all 256 byte values.

### 3. Two controls with one name, twice

The tool row and the group row sit in one toolbar, and both had a control
called **Draw** — a person cannot tell which the label means, and a screen
reader reads them identically. The panel menu and the toolbar were both called
**Tools**. The freehand tool is now **Freehand**, the menu is **Panels**, and a
test in each front-end fails if any two controls ever share a name again.

### 4. A paragraph's accessible name was the whole paragraph

Three lines of CV prose, newlines and all, as one control's `aria-label` — read
out in full by a screen reader before it says what the control does. It also
collided with other labels: a paragraph containing "tools like Nginx" answered
to "Tools". Names are now the first sixty characters; the exact text moved to
`data-text`, which is what the tests match on.

### 5. "Insert blank page" never inserted a page

It asked for a page 0×0 points, on the assumption that zero meant "same as the
one before". The engine refuses anything under a point — correctly. It now
reads the current page's size first.

### 6. "Bookmark this page" never added a bookmark

It passed `Number.MAX_SAFE_INTEGER` as the sibling index, meaning "last". The
engine takes a `u32`, so the value never fitted and the call failed before it
reached the document. It now counts the existing top-level bookmarks.

### 7. The page count went stale

Nothing re-read it after a page was added, deleted or reordered, so the pager
still offered the old number: a page you had just inserted could not be
reached, and deleting the last page left the viewer pointing past the end.
`refresh` re-reads it, and the viewer is clamped into the document.

### 8. Rejections reaching nothing

Every panel that reads the document's bytes did so *outside* the error guard,
so when a bytes-to-bytes operation — signing, optimising, a metadata edit —
replaced the document underneath, the rejection surfaced only as "Uncaught (in
promise)" in the console. Worse, the same stale id reaching `closeDocument`
turned a document that had just opened perfectly well into "could not be
opened — it may need a password". Both fixed; the console is clean through the
whole audit.

Two smaller ones fixed alongside: the Comments panel said "no comments yet"
while it was still reading, and it did not list drawings at all — so a page
covered in pen showed an empty panel.

### What the audit now proves, on the CV

Tool isolation for all ten non-Select tools; all fourteen tools placing a mark
in the document; redaction marks held rather than written; every panel opening
and doing its work; a signing identity created, the document signed, and the
signature verified with its three findings reported separately; the document
saving as a PDF; and no errors in the console.

## Left undone, and where to start

Ordered by what a user would miss first.

1. **Nothing has run on the phone.** No APK has been built or installed this
   session. Everything above is host tests, and `flutter analyze`. This is the
   single biggest gap: start here.
2. **The web's new tools have not been driven in a browser.** `npm run
   test:browser` passes against the rebuilt WebAssembly — editing, moving,
   saving, recognition, the incremental-update check — but its script only
   exercises the tools that existed before. Nothing has clicked the new
   rectangle, tap or freehand tools, or opened a panel, in a real browser.
3. **A visible signature cannot be placed by dragging** in either front-end.
   The engine takes a rectangle (`SignatureAppearance`); no UI offers one yet,
   so every signature made from the apps is invisible.
4. **Form XObject copy-on-write.** An image drawn inside a Form XObject cannot
   be moved or deleted, which is most images in documents from design tools.
5. **Redaction marks are screen state, not document state.** They live in
   `_redactions` in the editor and vanish if the document is reopened. Marking,
   reviewing and applying later needs them stored in the document.
6. **PDF → Markdown / plain text is refused** by `core/convert.rs`, and the
   Document panel's "Export the text as" would error if it were wired to it.
   The raw material exists (`pdf_canvas_text_blocks` with reading order); the
   writer does not.
7. **No trust store.** Verification reports the mathematics and says so. Adding
   AATL roots would let it say more, and would need a policy on where the list
   comes from and how it is updated.
8. Page labels, form-field creation, FDF/XFDF import and export, tag editing,
   sanitisation, and public-key encryption are all still absent — see the gap
   matrix that the survey produced for the full list.

## Traps on this machine

Everything in `HANDOFF_TEXT_EDITING.md` still applies. Two more:

- **C: fills up.** A full `cargo test` ran out of disk mid-run ("os error 112").
  `target/debug/incremental` was 5.5 GB of pure cache and was deleted;
  `CARGO_INCREMENTAL=0` keeps it from coming back. `app/build` is another 10 GB
  and is rebuildable.
- **A stale test process holds its own binary.** A `cargo test` that is killed
  leaves the test executable running, and the next build fails with `LNK1104:
  cannot open file`. Check for a process named after the test binary.
