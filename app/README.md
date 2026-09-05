# OnePDF — the Android app

A PDF editor for Android, built on the `one_pdf` engine in the directory above.

Everything the app does to a document, it does through the engine: 164 bridge
functions, generated into Dart by `flutter_rust_bridge`. There is no PDF logic
on this side — no parser, no renderer, no undo stack, no save semantics. The
Dart here is a page surface, gestures, and controls.

```
lib/
  main.dart                  Engine init, theme, entry
  src/
    session.dart             One open document: caches pages and renders,
                             invalidated by whatever an edit reports
    files.dart               Open/save through the picker, documents handed
                             over by other apps, and sharing one back out
    recents.dart             The documents opened before, and their copies
    recovery.dart            Crash snapshots: the host half of the engine's
                             autosave
    pdf_ocr.dart             The OCR channel's Dart half
    config.dart              Build-time keys and legal URLs
    billing.dart             RevenueCat entitlement state
    pro.dart                 What a subscription buys, and who may run it
    consent.dart             The UMP gate in front of every ad
    diagnostics.dart         Crash reports, and what they may not carry
    ads.dart                 One interstitial format, free tier only
    rust/                    Generated — do not edit
    ui/
      home_screen.dart       Recent documents; open, blank, or from images
      editor_screen.dart     Read/edit modes, tool rail, tool centre
      reader.dart            Reading mode: continuous pages, no chrome
      page_canvas.dart       Page image, object outlines, form fields, gestures
      inspector.dart         Properties of the selection
      tools.dart             What a drag does, and how the rail groups it
      common.dart            Shared controls, and the refusal surface
      paywall.dart           Subscription screen, built from ProFeature
      settings_screen.dart   Subscription, storage, ad privacy, legal, about
      panels/                Pages, comments, forms, navigation, document,
                             protect, accessibility, OCR, find & replace

android/app/src/main/kotlin/…/
  MainActivity.kt            Wires the two channels to the engine
  PdfOcrChannel.kt           ML Kit recognition for pages Rust authorised
  HostFilesChannel.kt        Documents in from an intent, one copy back out
```

## The interface

Two modes, and the app opens in the first of them.

**Read** is the document and nothing else: pages flow continuously under one
scroll, each one pinch-zoomable on its own, with no object outlines drawn over
them and no tool armed. A page indicator appears while you are moving and fades
when you stop. Most sessions never leave this mode, which is the point — an
editor that arms a tool before you have seen the page is a tool looking for
work.

**Edit** adds the tool rail, the object outlines and the properties sheet. The
rail is two rows: the kind of work — comment, draw, insert, protect — and then
the tools that do it, with **Select** pinned where it can always be reached
because it is the way out of a tool rather than one of them. Eighteen tools in
one scrolling strip meant the last six were never found.

What you do to an object, you do to the object:

- **Drag to move.** The selection follows the finger while the drag is in
  progress rather than jumping when it lifts, and lands through the engine's
  snapping so edges line up with what is already on the page.
- **Drag a corner to resize.** The four handles are hit-tested with a touch
  slop wide enough for a fingertip, the new box is previewed as you drag, and
  the corner opposite the one you grabbed stays put. Dragging past it flips the
  rectangle rather than inverting it — the engine is never handed a negative
  width.
- **Double-tap text to retype it,** in an editor sized to the run's own font.

**Form fields are shaded on the page**, not hidden in a drawer: a blue wash
with a blue edge, a red edge when the field is required, grey when it is
read-only, and a lighter wash once it holds a value. Tapping one fills it in
the shape that field actually takes — a checkbox flips, a choice list offers
its options, a text field opens for typing. The list in **Fill & sign** is
still there for working through a form field by field, but nobody has to find
it to fill in the box they are looking at. Shading can be turned off from the
overflow menu.

**Getting around a long document.** The page counter in the title bar is a
button: tap it and type a page number. The reader's scroll thumb is draggable,
so four hundred pages is one gesture rather than a hundred flicks.

**Find** hands its query to a bar above the document rather than keeping it.
The find panel is a full screen, so stepping through matches from inside it
would mean closing and reopening it for every one; the bar has the arrows, the
count, and the way out, and the reader marks the runs holding the match — over
the run rather than the exact characters, because a run is what the engine
reports geometry for. A regular-expression search steps but does not mark:
looking for `\d+` inside a run would highlight every run containing a
backslash and none of the matches, and a wrong highlight is worse than none.

**Zoom redraws the page.** Pinching used to scale a bitmap rendered at 2× up to
6×, which is exactly as sharp as that sounds. The page is now re-rendered for
the zoom it settles at, up to 4× — on interaction end rather than mid-pinch,
since a render per frame is a render per frame thrown away — and a redraw the
engine refuses at its pixel ceiling falls back to the scale that was working
instead of leaving a hole where someone was reading.

## Authoring, not just editing

`codec::markdown` and `codec::plain` exist in the engine so a document can be
*written* into a PDF, and for a while nothing in the app asked. **Build one
from text or Markdown** on the home screen does: `convertDocumentToPdf` takes
the source bytes and hands back a PDF.

A conversion is the one operation the engine is allowed to lose things in, so
it reports what it lost. Most of those notes are a character the built-in
encoding cannot draw, which an embedded font fixes — so the app shows the notes
and offers to pick a font and convert again, rather than only reporting the
damage.

## Documents from elsewhere

The app registers for `application/pdf`, so it appears in "Open with" and in
share sheets across the device. `HostFilesChannel` reads the intent's `Uri` off
the main thread and hands the bytes over; a document arriving while the editor
is already open replaces what is there rather than stacking a second editor on
top of it. **Share a copy** in the overflow menu goes back the other way,
through a `FileProvider` scoped to one cache directory the channel sweeps daily.

Rust sees none of this. Bytes cross in both directions and a path never does —
the same boundary as the file picker, reached from a different direction.

## Losing work

Two things used to throw away an edit without a word, and neither does now.

**The back gesture.** The title bar said "· unsaved" and that was the whole
warning. `EditorScreen` is wrapped in a `PopScope` that asks, with three
answers rather than two — keep editing, discard, or save — because someone who
backed out by accident wants the first one and offering only the other two
makes the accident expensive. A save cancelled at the file picker is not
permission to close, so it does not close.

**Being killed.** The engine has had autosave since it arrived and the app
never called it. It does now: `documentAutosaveDue` is cheap enough to poll
every ten seconds, `documentAutosaveSnapshot` encodes only when something
actually changed, and `recovery.dart` writes what comes back to app-private
storage — the payload first, the sidecar second, so a kill between the two
leaves an orphan file rather than a sidecar promising one that is not there.

Nothing is ever offered as recovered work until `documentSnapshotIsIntact`
agrees the bytes are whole. A snapshot written as the process died is the
*expected* case, not the exceptional one, and handing someone a truncated file
and calling it their afternoon is worse than admitting it is gone.

What comes back is offered at the top of the home screen rather than in a
launch dialog: it is the first thing anyone sees, it does not block someone who
opened the app to read something else, it is still there next launch if they
are not ready to decide, and it would be flatly wrong as a modal when the app
was started by another app handing it a document.

One subtlety worth naming. Restored work is *clean* the instant it opens — the
session was opened from exactly those bytes — so every "is there anything
outstanding" check would read no. The editor therefore adopts the snapshot it
was restored from and treats the document as unwritten until a real save
supersedes it, which the engine decides via `documentAutosaveSnapshotIsStale`
rather than the app assuming a closed file dialog meant success.

## Recent documents

The home screen lists what has been opened before. Reopening needs the bytes,
and the bytes are the one thing the app cannot keep a reference to: an Android
SAF `Uri` from the picker is not durably readable, so a list of paths would be a
list of rows that fail when tapped. `recents.dart` therefore keeps its own copy
of each document in app-private storage.

That is a real cost in storage and a real statement about privacy, so it is
bounded and stated: at most twelve documents, at most 200 MB in total, nothing
over 40 MB copied at all, one row per document rather than one per save, and a
**Clear recent files** action in Settings that says what it is deleting. Nothing
in the store ever leaves the device.

## What the engine offers that the app does not use

130 of the engine's 164 bridge functions are called from here. The rest divide
into two piles, and it is worth saying which is which so the gap is not read as
an oversight.

**Not for this app.** Seventeen of them are Titan's line-based text editor —
`sortLines`, `indentLines`, `joinLines`, `statistics` and the rest — along with
`insertText`, `deleteRange` and `replaceRange`. A PDF editor has no line buffer
to run them against; the canvas operations are how text is edited here.
`convertScannedPdfPageToEditableBlank` is deliberately skipped too: the engine's
own documentation says to prefer `persistPdfOcrLayer`, which keeps the scan and
adds an invisible text layer, over rebuilding the page and dropping the picture.
`greet` is flutter_rust_bridge's sample function.

**Blocked, not forgotten.** `documentSourceConflict` answers "has the file on
disk changed since this was opened", and it is a blocking refusal worth having.
It needs the app to be able to re-read the original file, and it cannot: a SAF
`Uri` from the system picker is not durably readable, and every save here goes
through the picker rather than back to a remembered location. Making this work
means taking a persistable URI permission and offering a real save-in-place,
which is a change to what saving *means* and not one to make quietly.

**Still worth doing.** `pdfCanvasElementsIn` would give marquee selection —
drag a box on empty page to select what is inside it. `setPdfLayerMembership`
would let content be moved between optional-content layers, where today they
can only be shown and hidden. `setPdfCanvasElementQuad` would allow editing a
rotated or sheared placement as its real corners rather than its bounding box.
And `renderPdfPageRegion` renders a tile rather than a page: the reader
currently redraws the whole page for a zoom level, and tiling would cut the
bridge payload at deep zoom, which is the dominant cost.

## Building

```bash
flutter pub get
flutter run                     # debug, on a connected device
flutter build appbundle         # release
```

The Rust engine is compiled by cargokit from `rust_builder/`, which points at
`../` — the `one_pdf` crate itself, not a wrapper. Building the app builds the
engine for `aarch64-linux-android` and friends; no separate step.

### Regenerating the bridge

After changing anything in `../src/api/`:

```bash
flutter_rust_bridge_codegen generate     # run from this directory
```

That rewrites `lib/src/rust/` and `../src/frb_generated.rs`. Both are generated
output; neither is edited by hand.

## Configuration

Keys and URLs arrive through `--dart-define` and default to empty. Every
integration treats empty as "not configured" and degrades rather than failing:
a build with no RevenueCat key is a complete, unrestricted editor, and a build
with no AdMob unit shows no ads at all.

```bash
flutter build appbundle \
  --dart-define=REVENUECAT_ANDROID_KEY=goog_… \
  --dart-define=REVENUECAT_ENTITLEMENT=pro \
  --dart-define=ADMOB_INTERSTITIAL_ID=ca-app-pub-…/… \
  --dart-define=SENTRY_DSN=https://…@…ingest.sentry.io/… \
  --dart-define=PRIVACY_POLICY_URL=https://… \
  --dart-define=TERMS_URL=https://… \
  --dart-define=SUPPORT_EMAIL=…
```

The privacy policy URL defaults to the published one
(<https://www.tensoractivity.com/onepdf/privacy>) rather than to empty, because
Play and AdMob both require a reachable policy and a forgotten `--dart-define`
should not ship an app with no link to it.

The AdMob **application** id is not `--dart-define`-able — Google reads it from
the merged manifest before any Dart runs — so it comes from the environment or
a Gradle property instead:

```bash
ADMOB_APP_ID=ca-app-pub-…~… flutter build appbundle
# or: flutter build appbundle --android-project-arg=admobAppId=ca-app-pub-…~…
```

With neither supplied it falls back to Google's public *test* id, which serves
test ads.

### Release signing

Supply a keystore and the release build signs with it; supply nothing and it
falls back to the debug key so `flutter run --release` still works, with a
Gradle warning saying the result cannot be uploaded to Play. Nothing has to be
edited in the build script either way.

Either write `android/key.properties` — gitignored, along with `*.jks` and
`*.keystore`:

```properties
storeFile=upload-keystore.jks
storePassword=…
keyAlias=upload
keyPassword=…
```

or set the same four values in the environment, which is what CI wants:

```bash
ANDROID_KEYSTORE_PATH=… ANDROID_KEYSTORE_PASSWORD=… \
ANDROID_KEY_ALIAS=… ANDROID_KEY_PASSWORD=… \
flutter build appbundle
```

`storeFile` is resolved relative to `android/`. The environment wins over the
file, so a CI runner does not have to delete a developer's.

## Ads

**There are no banner ads, in any configuration.** A strip pinned under a
document is the one placement that is always in the way: it takes height from
the page on every screen, it sits between the page and the controls beneath it,
and ads wedged between two rows of tap targets are how an AdMob account gets
closed for invalid traffic. `config.dart` has no banner unit to configure.

What is left is one interstitial, between tasks, and four rules that all have
to be satisfied before it appears (`ads.dart`):

| Rule | Why |
|---|---|
| Nothing until three tasks are finished | A new user spends their first minutes deciding whether to keep the app |
| Nothing in the first two minutes of a session | However many tasks got finished in them |
| At least three minutes between two | Two ads in quick succession is what people remember about an app |
| At most three in a session | A long working session cannot become a stream of them |

`onTaskFinished` is called at exactly one place: after a save has been written
*and* the user has been told it worked. It counts the task whether or not an ad
follows, and for most sessions none does.

Sharing is deliberately not a task boundary. It ends with the system chooser
taking the screen and another app taking the foreground, which is the one place
a full-screen ad must never be fired into.

### Consent

Every ad is behind Google's User Messaging Platform, in two steps that are
deliberately separate (`consent.dart`):

- `prepare()` asks the SDK what this user's situation is and shows nothing, so
  it runs behind the first frame at launch.
- `ensure()` presents the form, and is only reached when an ad is genuinely
  about to be requested — at least two minutes and three finished tasks in.
  Google requires consent before ads, not before the app, and a first-time user
  asked to read a consent form before they have seen a page is an uninstall.

If any of it fails, `canRequestAds` stays false and the session shows no ads.
A broken consent flow must never become an ad shown without consent. The SDK
itself is not initialised until consent permits a request, and ad content is
capped at `MaxAdContentRating.g`.

Where a privacy options entry point is required, it appears in Settings as
**Ad privacy**.

## Crash reports

`SENTRY_DSN` turns them on; without it nothing is initialised and nothing is
sent. The whole of startup runs inside `Diagnostics.run`, so a crash while
bringing the engine up is reported like any other.

The app's claim is that a document never leaves the device, so what a crash
report may carry is drawn to keep that true:

| Setting | Why |
|---|---|
| `attachScreenshot = false` | It would photograph the open document |
| view hierarchy left off | Same, for the widget tree — it is off by default and stays off |
| `sendDefaultPii = false` | No device name, no IP |
| `enableAutoSessionTracking = false` | That a crash happened is the point; how long someone read for is not |

What is left is a stack trace, the device model and OS version, and the app
version. **Send crash reports** in Settings turns it off, and `beforeSend`
drops events the moment it does rather than at the next launch — the toggle is
shown only in a build that has a DSN.

`Diagnostics.record` is for failures the app catches and handles but should not
have had to. `recovery.dart` uses it, because a snapshot that could not be
written is invisible until somebody loses an afternoon to it.

## What a subscription buys

`ProFeature` in `pro.dart` is one list used for two jobs that must never
disagree: the paywall is built from it, and every gate in the app names a
member of it.

| Feature | Gated at |
|---|---|
| Redaction | Arming the redact tool |
| Passwords & permissions | The **Protect** panel |
| Scan & OCR | The **Scan & OCR** panel |
| Optimise | The action inside the otherwise free **Document** panel |
| Merge, split & extract | Those actions inside the otherwise free **Pages** panel |

The two that gate a single action rather than a screen do it at the action,
because the panels they live in are mostly free and locking the door to a room
of free tools would be worse than asking at the one that costs money.

A build with no RevenueCat key configured gates none of it: there is no purchase
to make, so withholding the work would only punish someone who has no way to pay
for it. `Pro.selling` is what that turns on, and a test asserts every
`ProFeature` is reachable in that state.

## OCR

`Document::pdf_ocr_plan` decides which pages have no text layer; the app renders
and recognises those pages through ML Kit in `PdfOcrChannel.kt`; the engine
validates every returned box and writes the text back. The recognition is the
platform's, because both mobile platforms ship a good engine and neither can be
called from portable Rust. `platform/ios/PdfOcrChannel.swift` in the repo root
is the same channel for Vision, ready if iOS is added.

## Tests

```bash
flutter analyze                 # clean
flutter test                    # host-side, no engine
flutter test integration_test   # on a connected device, with the engine
```

`flutter test` runs on the host and never loads the native library, so it
covers the parts that are pure Dart: that every tool is reachable from some
group in the rail, that every `ProFeature` the app gates is also a feature the
paywall advertises, and the formatters.

`integration_test/` is where the engine is. It builds its own fixtures —
`newDocument` then `encodeDocument` is a real PDF, so there are no assets to
check in and the file under test is one this build wrote — and covers the
round-trip, the render, unchanged bytes coming back byte for byte, undo, the
dirty flag surviving an encode that has not been written yet, that
`PdfSession` closes every document it opens (`openDocumentCount` makes leaks
visible), and both halves of crash recovery including a deliberately truncated
snapshot being refused.

### Memory

An open document is held three times over: the source bytes, the re-encode a
render needs, and the page image cache. The manifest asks for `largeHeap`, and
the app still refuses anything past 128 MB with a sentence saying why —
refusing beats being killed by the OS halfway through opening.
