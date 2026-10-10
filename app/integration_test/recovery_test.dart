// Crash recovery, end to end on a device.
//
// `Recovery` writes real files through `path_provider` and verifies them with
// the engine's digest, so neither half of it is reachable from a host-side
// test. This is the file that proves work survives the app being killed.

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:one_pdf_editor/src/app/library.dart';
import 'package:one_pdf_editor/src/recovery.dart';
import 'package:one_pdf_editor/src/rust/api/document.dart' as doc;
import 'package:one_pdf_editor/src/rust/api/pdf_canvas.dart' as pdf;
import 'package:one_pdf_editor/src/rust/frb_generated.dart';
import 'package:one_pdf_editor/src/session.dart';

import 'engine_test.dart' show blankPdf;

/// A document with an unsaved edit, and the snapshot the engine takes of it.
Future<(PdfSession, doc.TitanSnapshot)> editedWithSnapshot(String name) async {
  final session = await PdfSession.open(await blankPdf(), name);
  doc.documentSetAutosaveIntervalSeconds(id: session.id, seconds: BigInt.one);
  session.applyOutcome(
    pdf.addPdfCanvasPage(id: session.id, at: 1, width: 300, height: 400),
  );
  final snapshot = await doc.documentAutosaveSnapshot(
    id: session.id,
    now: BigInt.from(DateTime.now().millisecondsSinceEpoch ~/ 1000),
  );
  return (session, snapshot!);
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  setUpAll(() async => RustLib.init());

  setUp(() async {
    await Recovery.instance.load();
    await Recovery.instance.discardAll();
  });

  tearDown(() async => Recovery.instance.discardAll());

  testWidgets('a written snapshot comes back after a restart', (tester) async {
    final (session, snapshot) = await editedWithSnapshot('survivor.pdf');
    addTearDown(session.dispose);

    await Recovery.instance.write('r-test-1', 'survivor.pdf', snapshot);

    // What a fresh launch does. Nothing is carried over in memory: `load`
    // finds the files or it finds nothing.
    await Recovery.instance.load();
    expect(Recovery.instance.pending, hasLength(1));

    final pending = Recovery.instance.pending.single;
    expect(pending.name, 'survivor.pdf');
    expect(pending.sizeBytes, snapshot.bytes.length);

    final restored = await Recovery.instance.restore(pending);
    expect(restored, snapshot.bytes);

    // And what came back is a document, not just bytes that survived.
    final reopened = await PdfSession.open(restored!, pending.name);
    addTearDown(reopened.dispose);
    expect(reopened.pageCount, 2);
  });

  testWidgets('a snapshot whose file was truncated is refused, not offered', (
    tester,
  ) async {
    final (session, snapshot) = await editedWithSnapshot('truncated.pdf');
    addTearDown(session.dispose);

    await Recovery.instance.write('r-test-2', 'truncated.pdf', snapshot);
    await Recovery.instance.load();
    final pending = Recovery.instance.pending.single;

    // Rewrite the payload as half a file, which is what a process dying
    // mid-write actually leaves behind.
    await Recovery.instance.write(
      'r-test-2',
      'truncated.pdf',
      doc.TitanSnapshot(
        bytes: snapshot.bytes.sublist(0, snapshot.bytes.length ~/ 2),
        revision: snapshot.revision,
        // The digest of the *whole* file, as the engine recorded it.
        digest: snapshot.digest,
        takenAt: snapshot.takenAt,
        keepsUndoHistory: snapshot.keepsUndoHistory,
      ),
    );

    expect(await Recovery.instance.restore(pending), isNull);
    // And it is gone, rather than waiting to disappoint again next launch.
    await Recovery.instance.load();
    expect(Recovery.instance.pending, isEmpty);
  });

  testWidgets('discarding removes both the file and its sidecar', (
    tester,
  ) async {
    final (session, snapshot) = await editedWithSnapshot('discard.pdf');
    addTearDown(session.dispose);

    await Recovery.instance.write('r-test-3', 'discard.pdf', snapshot);
    await Recovery.instance.load();
    expect(Recovery.instance.pending, hasLength(1));

    await Recovery.instance.discard(Recovery.instance.pending.single);
    expect(Recovery.instance.pending, isEmpty);

    await Recovery.instance.load();
    expect(Recovery.instance.pending, isEmpty);
  });

  testWidgets('retiring a snapshot by id leaves the others alone', (
    tester,
  ) async {
    final (first, firstSnapshot) = await editedWithSnapshot('one.pdf');
    addTearDown(first.dispose);
    final (second, secondSnapshot) = await editedWithSnapshot('two.pdf');
    addTearDown(second.dispose);

    await Recovery.instance.write('r-test-4', 'one.pdf', firstSnapshot);
    await Recovery.instance.write('r-test-5', 'two.pdf', secondSnapshot);
    await Recovery.instance.load();
    expect(Recovery.instance.pending, hasLength(2));

    await Recovery.instance.retire('r-test-4');
    await Recovery.instance.load();
    expect(Recovery.instance.pending.single.name, 'two.pdf');
  });

  group('the library', () {
    Future<void> clear() async {
      for (final entry in [...Library.instance.entries]) {
        await Library.instance.forget(entry.id);
      }
    }

    setUp(() async {
      await Library.instance.load();
      await clear();
    });

    tearDown(clear);

    testWidgets('keeps one row per document, not one per save', (tester) async {
      final bytes = await blankPdf();
      await Library.instance.remember('same.pdf', bytes, pages: 1);
      await Library.instance.remember('same.pdf', bytes, pages: 1);
      await Library.instance.remember('same.pdf', bytes, pages: 1);

      expect(Library.instance.entries, hasLength(1));
      expect(Library.instance.entries.single.name, 'same.pdf');
    });

    testWidgets('hands back the bytes it was given', (tester) async {
      final bytes = await blankPdf();
      final id = await Library.instance.remember('readback.pdf', bytes, pages: 1);

      expect(await Library.instance.bytesOf(id!), bytes);
    });

    testWidgets('refuses to copy a document past the size limit', (
      tester,
    ) async {
      // Not a rejection of the document, the app still opens it, only of
      // keeping a copy, which is what the ceiling is actually about.
      final huge = Uint8List(Library.maxFileBytes + 1);
      expect(await Library.instance.remember('huge.pdf', huge, pages: 1), isNull);
      expect(Library.instance.entries, isEmpty);
    });
  });
}
