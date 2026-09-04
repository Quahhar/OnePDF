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
    files.dart               Open/save through the system picker
    pdf_ocr.dart             The OCR channel's Dart half
    config.dart              Build-time keys and legal URLs
    billing.dart             RevenueCat entitlement state
    ads.dart                 AdMob banner and interstitial, free tier only
    rust/                    Generated — do not edit
    ui/
      home_screen.dart       Open, blank, or build from images
      editor_screen.dart     The editor: tool rail, tool centre, page view
      page_canvas.dart       Page image, object outlines, gestures
      inspector.dart         Properties of the selection
      tools.dart             What a drag does
      common.dart            Shared controls, and the refusal surface
      paywall.dart           Subscription screen
      settings_screen.dart   Subscription, legal links, about
      panels/                Pages, comments, forms, navigation, document,
                             protect, accessibility, OCR, find & replace
```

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
with no AdMob unit shows no ad strip at all.

```bash
flutter build appbundle \
  --dart-define=REVENUECAT_ANDROID_KEY=goog_… \
  --dart-define=REVENUECAT_ENTITLEMENT=pro \
  --dart-define=ADMOB_BANNER_ID=ca-app-pub-…/… \
  --dart-define=ADMOB_INTERSTITIAL_ID=ca-app-pub-…/… \
  --dart-define=PRIVACY_POLICY_URL=https://… \
  --dart-define=TERMS_URL=https://… \
  --dart-define=SUPPORT_EMAIL=…
```

Two things are **not** `--dart-define`-able and have to be edited before a
store release:

| What | Where | Currently |
|---|---|---|
| AdMob application id | `android/app/src/main/AndroidManifest.xml` | Google's public *test* id — serves test ads, and must be replaced |
| Release signing | `android/app/build.gradle.kts` | Signs with the debug key |

## OCR

`Document::pdf_ocr_plan` decides which pages have no text layer; the app renders
and recognises those pages through ML Kit in `PdfOcrChannel.kt`; the engine
validates every returned box and writes the text back. The recognition is the
platform's, because both mobile platforms ship a good engine and neither can be
called from portable Rust. `platform/ios/PdfOcrChannel.swift` in the repo root
is the same channel for Vision, ready if iOS is added.

## Tests

```bash
flutter analyze     # clean
flutter test        # host-side widget tests
```

`flutter test` runs on the host and never loads the native library, so anything
that calls into Rust belongs in `integration_test/` on a real device.
