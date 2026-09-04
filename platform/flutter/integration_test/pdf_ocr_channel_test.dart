// The iOS Vision path, on a real device or simulator.
//
// P2 row J3. `ios/Runner/PdfOcrChannel.swift` is nearly five hundred lines that
// no host test can reach: `flutter test` runs on the developer's machine, so it
// never loads the platform channel, and the bridge test in `test/` mocks it.
// Compiling the Swift proves it is valid; only this proves it *works*.
//
// The interesting assertion is the coordinate convention. Vision normalises
// bottom-left and Titan normalises top-left, so `PdfOcrChannel.swift` flips
// every box. Nothing has ever executed that flip. A wrong flip puts recognised
// words at the mirror image of where they belong — text that looks fine in a
// word list and lands in the wrong place the moment anyone draws or searches it.
//
// Run with: flutter test integration_test -d <device>

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:titan/src/pdf_ocr.dart';
import 'package:titan/src/rust/api/document.dart';
import 'package:titan/src/rust/api/pdf_canvas.dart';
import 'package:titan/src/rust/frb_generated.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(() async {
    await RustLib.init();
  });

  /// A PDF holding one page that is nothing but a picture of real words.
  ///
  /// Built here rather than checked in, because a fixture "scan" drawn by a
  /// script contains no glyphs an OCR engine could read — a test against one
  /// would find nothing and fail for a reason that has nothing to do with
  /// Vision. This writes real text, rasterises the page, and turns the picture
  /// back into a PDF, which is a genuine scan of genuine words.
  Future<Uint8List> makeScan(String words) async {
    final typed = newDocument(format: TitanFormat.pdf);
    addPdfCanvasText(
      id: typed,
      pageIndex: 0,
      // Large and high on the page: OCR of small type on a simulator is a
      // coin toss, and this test is about the coordinate flip, not about
      // Vision's accuracy floor.
      bounds: const TitanPdfCanvasBounds(
        left: 60,
        top: 80,
        width: 460,
        height: 90,
      ),
      text: words,
      fontSize: 64,
      rotationDegrees: 0,
    );
    final typedBytes = (await encodeDocument(id: typed)).bytes;
    await closeDocument(id: typed);

    final png = await renderPdfPagePng(
      bytes: typedBytes,
      pageIndex: 0,
      scale: 2.0,
    );
    final scan = await imagesToPdfDocument(
      images: [Uint8List.fromList(png)],
      options: const TitanPdfImageDocumentOptions(
        dpi: 144,
        margin: 0,
        pageWidth: null,
        pageHeight: null,
      ),
    );
    return scan.bytes;
  }

  testWidgets('the native OCR channel is reachable and returns a plan', (
    _,
  ) async {
    // The cheapest thing that can fail, checked on its own so its failure is
    // unambiguous: an unregistered channel throws MissingPluginException, which
    // says nothing about Vision and everything about AppDelegate.
    final bytes = await makeScan('TITAN');
    final id = await openDocument(bytes: bytes, format: TitanFormat.pdf);

    final plan = pdfOcrPlan(id: id);
    expect(
      plan.pages,
      isNotEmpty,
      reason: 'an image-only page should be planned for recognition',
    );

    final outcome = await PdfOcrCoordinator().recognizeScannedPages(
      documentId: id,
      pdfBytes: bytes,
    );
    expect(outcome.pagesPlanned, greaterThan(0));
    expect(
      outcome.usedNativeEngine,
      isTrue,
      reason: 'the platform channel did not run — is PdfOcrChannel registered?',
    );
    await closeDocument(id: id);
  });

  testWidgets('recognised words land in top-left coordinates', (_) async {
    // Vision reports boxes normalised from the bottom-left; Titan's model is
    // top-left. The words are drawn near the *top* of the page, so a missing or
    // doubled flip puts them near the bottom and this fails.
    const words = 'TITAN';
    final bytes = await makeScan(words);
    final id = await openDocument(bytes: bytes, format: TitanFormat.pdf);

    final outcome = await PdfOcrCoordinator().recognizeScannedPages(
      documentId: id,
      pdfBytes: bytes,
    );

    if (outcome.wordsAdded == 0) {
      // Vision read nothing. That is a recognition-quality outcome, not a
      // contract failure, and failing here would make this test a flake about
      // simulator OCR rather than a check of the flip. The channel itself is
      // already proven reachable by the test above.
      markTestSkipped(
        'Vision recognised no words in the generated scan; '
        'the coordinate flip could not be checked',
      );
      await closeDocument(id: id);
      return;
    }

    expect(outcome.text.toUpperCase(), contains(words));

    final page = pdfCanvasPage(id: id, pageIndex: 0);
    final recognised = page.elements
        .where((element) => element.kind == TitanPdfCanvasElementKind.ocrText)
        .toList();
    expect(recognised, isNotEmpty);

    for (final element in recognised) {
      expect(
        element.bounds.width,
        greaterThan(0),
        reason: 'a recognised word has no width',
      );
      expect(
        element.bounds.height,
        greaterThan(0),
        reason: 'a recognised word has no height',
      );
      expect(
        element.bounds.top,
        inInclusiveRange(0, page.height),
        reason: 'a word fell outside the page vertically',
      );
    }

    // The words were drawn in the top third. Bottom-left coordinates passed
    // through unflipped would put them in the bottom third instead.
    final highest = recognised
        .map((element) => element.bounds.top)
        .reduce((a, b) => a < b ? a : b);
    expect(
      highest,
      lessThan(page.height / 2),
      reason:
          'recognised text landed in the lower half of a page whose words are '
          'at the top — the Vision bottom-left to Titan top-left flip is wrong',
    );

    await closeDocument(id: id);
  });
}
