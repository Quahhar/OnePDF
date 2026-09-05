// The bridge, exercised on a real device.
//
// `flutter test` runs on the host and never loads the native library, so none
// of the 164 bridge calls are reachable there. Everything in this directory
// needs the engine, and runs with:
//
// ```bash
// flutter test integration_test          # on a connected device
// ```
//
// Fixtures are built by the engine rather than checked in: `newDocument`
// followed by `encodeDocument` produces a real PDF, which keeps these tests
// free of assets and means the file under test is one this build actually
// wrote.

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:one_pdf_editor/src/rust/api/document.dart' as doc;
import 'package:one_pdf_editor/src/rust/api/pdf_canvas.dart' as pdf;
import 'package:one_pdf_editor/src/rust/frb_generated.dart';
import 'package:one_pdf_editor/src/session.dart';

/// A one-page PDF, written by the engine.
Future<Uint8List> blankPdf() async {
  final id = doc.newDocument(format: doc.TitanFormat.pdf);
  try {
    return (await doc.encodeDocument(id: id)).bytes;
  } finally {
    await doc.closeDocument(id: id);
  }
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(() async => RustLib.init());

  group('a document', () {
    testWidgets('round-trips through the engine', (tester) async {
      final bytes = await blankPdf();
      expect(bytes, isNotEmpty);

      final session = await PdfSession.open(bytes, 'round-trip.pdf');
      addTearDown(session.dispose);

      expect(session.pageCount, 1);
      expect(session.dirty, isFalse);

      final page = session.page(0);
      expect(page.width, greaterThan(0));
      expect(page.height, greaterThan(0));
    });

    testWidgets('renders a page to a PNG', (tester) async {
      final session = await PdfSession.open(await blankPdf(), 'render.pdf');
      addTearDown(session.dispose);

      final png = await session.render(0, 1);
      expect(png.length, greaterThan(8));
      // The PNG signature, so this is an image and not an error string that
      // happened to survive the bridge.
      expect(png.sublist(0, 8), [137, 80, 78, 71, 13, 10, 26, 10]);
    });

    testWidgets('hands unchanged bytes back unchanged', (tester) async {
      final bytes = await blankPdf();
      final session = await PdfSession.open(bytes, 'unchanged.pdf');
      addTearDown(session.dispose);

      // The engine's central promise: a document nobody edited is the document
      // that arrived, byte for byte.
      expect(await session.bytes(), bytes);
    });
  });

  group('editing', () {
    testWidgets('adds a page, and undo takes it back', (tester) async {
      final session = await PdfSession.open(await blankPdf(), 'pages.pdf');
      addTearDown(session.dispose);

      final outcome = pdf.addPdfCanvasPage(
        id: session.id,
        at: 1,
        width: 595.28,
        height: 841.89,
      );
      session.applyOutcome(outcome);

      expect(outcome.canUndo, isTrue);
      expect(session.pageCount, 2);
      expect(session.dirty, isTrue);

      session.undo();
      expect(session.pageCount, 1);
    });

    testWidgets('clears the dirty flag only once the save is confirmed', (
      tester,
    ) async {
      final session = await PdfSession.open(await blankPdf(), 'dirty.pdf');
      addTearDown(session.dispose);

      session.applyOutcome(
        pdf.addPdfCanvasPage(id: session.id, at: 1, width: 200, height: 200),
      );
      expect(session.dirty, isTrue);

      final encoded = await session.encode();
      // Encoding is not saving: the host may still fail to write the file, and
      // a document marked clean before that would lose the edit silently.
      expect(session.dirty, isTrue);

      await session.confirmSaved(encoded.revision);
      expect(session.dirty, isFalse);
    });

    testWidgets('reopens what it saved', (tester) async {
      final session = await PdfSession.open(await blankPdf(), 'reopen.pdf');
      session.applyOutcome(
        pdf.addPdfCanvasPage(id: session.id, at: 1, width: 300, height: 400),
      );
      final encoded = await session.encode();
      session.dispose();

      final reopened = await PdfSession.open(encoded.bytes, 'reopen.pdf');
      addTearDown(reopened.dispose);
      expect(reopened.pageCount, 2);
    });
  });

  group('crash snapshots', () {
    testWidgets('verify against their own digest', (tester) async {
      final session = await PdfSession.open(await blankPdf(), 'snapshot.pdf');
      addTearDown(session.dispose);

      doc.documentSetAutosaveIntervalSeconds(
        id: session.id,
        seconds: BigInt.one,
      );
      session.applyOutcome(
        pdf.addPdfCanvasPage(id: session.id, at: 1, width: 200, height: 200),
      );

      final now = BigInt.from(DateTime.now().millisecondsSinceEpoch ~/ 1000);
      expect(doc.documentAutosaveDue(id: session.id, now: now), isTrue);

      final snapshot = await doc.documentAutosaveSnapshot(
        id: session.id,
        now: now,
      );
      expect(snapshot, isNotNull);
      expect(snapshot!.bytes, isNotEmpty);

      // This is the guarantee `Recovery` leans on: a snapshot written as the
      // process died is the expected case, so nothing is offered as recovered
      // work until the engine agrees the bytes are whole.
      expect(
        doc.documentSnapshotIsIntact(
          bytes: snapshot.bytes,
          digest: snapshot.digest,
        ),
        isTrue,
      );
    });

    testWidgets('reject bytes that were truncated', (tester) async {
      final session = await PdfSession.open(await blankPdf(), 'truncated.pdf');
      addTearDown(session.dispose);

      doc.documentSetAutosaveIntervalSeconds(
        id: session.id,
        seconds: BigInt.one,
      );
      session.applyOutcome(
        pdf.addPdfCanvasPage(id: session.id, at: 1, width: 200, height: 200),
      );
      final snapshot = await doc.documentAutosaveSnapshot(
        id: session.id,
        now: BigInt.from(DateTime.now().millisecondsSinceEpoch ~/ 1000),
      );
      expect(snapshot, isNotNull);

      final truncated = snapshot!.bytes.sublist(
        0,
        snapshot.bytes.length ~/ 2,
      );
      expect(
        doc.documentSnapshotIsIntact(
          bytes: truncated,
          digest: snapshot.digest,
        ),
        isFalse,
      );
    });

    testWidgets('go stale once a real save supersedes them', (tester) async {
      final session = await PdfSession.open(await blankPdf(), 'stale.pdf');
      addTearDown(session.dispose);

      doc.documentSetAutosaveIntervalSeconds(
        id: session.id,
        seconds: BigInt.one,
      );
      session.applyOutcome(
        pdf.addPdfCanvasPage(id: session.id, at: 1, width: 200, height: 200),
      );
      await doc.documentAutosaveSnapshot(
        id: session.id,
        now: BigInt.from(DateTime.now().millisecondsSinceEpoch ~/ 1000),
      );

      final encoded = await session.encode();
      await session.confirmSaved(encoded.revision);

      // What tells the editor its snapshot file can be deleted. Asking the
      // engine rather than assuming a closed file dialog means a cancelled or
      // partial save leaves the snapshot exactly where it is.
      expect(doc.documentAutosaveSnapshotIsStale(id: session.id), isTrue);
    });
  });

  group('the session', () {
    testWidgets('closes every document it opens', (tester) async {
      final before = doc.openDocumentCount();

      final session = await PdfSession.open(await blankPdf(), 'leak.pdf');
      expect(doc.openDocumentCount(), before + 1);

      session.dispose();
      expect(doc.openDocumentCount(), before);
    });

    testWidgets('survives being disposed twice', (tester) async {
      // A document swapped out by a bytes-to-bytes operation is disposed by
      // whoever replaced it, and the screen that owned it does not know that
      // happened.
      final before = doc.openDocumentCount();
      final session = await PdfSession.open(await blankPdf(), 'twice.pdf');
      session.dispose();
      session.dispose();
      expect(doc.openDocumentCount(), before);
    });

    testWidgets('reports what a save would refuse', (tester) async {
      final session = await PdfSession.open(await blankPdf(), 'refusals.pdf');
      addTearDown(session.dispose);

      await session.encode();
      // A document this build wrote and nobody has damaged has nothing to
      // refuse. The list existing at all is the point: the app shows it rather
      // than discovering the refusal from a counterparty.
      expect(session.refusals, isEmpty);
    });
  });
}
