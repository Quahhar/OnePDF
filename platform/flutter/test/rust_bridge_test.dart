// Exercises the FFI bridge for real: every call here crosses into the compiled
// Rust library and comes back.
//
// The Rust test suite proves the core is correct and `flutter build` proves the
// library links. Neither proves the *bridge* works — that the generated
// bindings marshal the right types, that a `Result<_, String>` surfaces as a
// Dart exception, that UTF-16 offsets mean the same thing on both sides. A
// mismatch there compiles and links perfectly and fails at runtime, so it needs
// a test that actually executes across the boundary.

import 'dart:convert';
import 'dart:typed_data';
import 'dart:io';

// ignore: invalid_use_of_internal_member — loading a specific .so is exactly
// what a host-side bridge test needs to do.
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated_io.dart'
    show ExternalLibrary;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:titan/src/pdf_ocr.dart';
import 'package:titan/src/rust/api/document.dart';
import 'package:titan/src/rust/api/pdf_canvas.dart';
import 'package:titan/src/rust/api/sheet.dart';
import 'package:titan/src/rust/frb_generated.dart';

/// A minimal truecolour PNG, built here so the image-to-PDF bridge has a real
/// encoded image to decode rather than a checked-in binary fixture.
List<int> _png(int width, int height, List<int> rgb) {
  int crc32(List<int> data) {
    var crc = 0xFFFFFFFF;
    for (final byte in data) {
      crc ^= byte;
      for (var bit = 0; bit < 8; bit++) {
        crc = (crc & 1) != 0 ? (crc >> 1) ^ 0xEDB88320 : crc >> 1;
      }
    }
    return crc ^ 0xFFFFFFFF;
  }

  List<int> be32(int value) => [
    (value >> 24) & 0xFF,
    (value >> 16) & 0xFF,
    (value >> 8) & 0xFF,
    value & 0xFF,
  ];

  List<int> chunk(String tag, List<int> data) {
    final body = <int>[...ascii.encode(tag), ...data];
    return <int>[...be32(data.length), ...body, ...be32(crc32(body))];
  }

  // Each scanline carries a leading filter byte; 8-bit truecolour is type 2.
  final row = <int>[0, for (var x = 0; x < width; x++) ...rgb];
  final raw = <int>[for (var y = 0; y < height; y++) ...row];
  return <int>[
    0x89,
    0x50,
    0x4E,
    0x47,
    0x0D,
    0x0A,
    0x1A,
    0x0A,
    ...chunk('IHDR', [...be32(width), ...be32(height), 8, 2, 0, 0, 0]),
    ...chunk('IDAT', ZLibCodec().encode(raw)),
    ...chunk('IEND', const <int>[]),
  ];
}

/// The host-native build, preferring release (where the generated loader looks)
/// and falling back to the debug build used during development.
String? _libraryPath() {
  for (final profile in const ['release', 'debug']) {
    final path = 'rust/target/$profile/librust_lib_titan.so';
    if (File(path).existsSync()) return path;
  }
  return null;
}

/// Reads one binary fixture from a checked-in corpus ZIP without making a
/// second copy of the workbook in the repository.
Uint8List _corpusMember(String member) {
  final result = Process.runSync(
    'unzip',
    ['-p', 'rust/tests/fixtures/excel-conformance/corpus.zip', member],
    stdoutEncoding: null,
    stderrEncoding: utf8,
  );
  if (result.exitCode != 0 || result.stdout is! List<int>) {
    throw StateError('could not read corpus member $member: ${result.stderr}');
  }
  return Uint8List.fromList(result.stdout as List<int>);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  final library = _libraryPath();
  if (library == null) {
    // Fail loudly: a missing host library used to make this whole file
    // vanish silently, which is the one thing a bridge test must not do.
    test('host Rust library is built', () {
      fail('no host librust_lib_titan.so — run `cargo build` in rust/');
    });
    return;
  }

  setUpAll(() async {
    await RustLib.init(externalLibrary: ExternalLibrary.open(library));
  });

  tearDown(() async {
    // Documents live in a Rust-side registry; a leak here would make
    // openDocumentCount() meaningless for every later test. Handles are issued
    // in increasing order and never reused, so a fixed ceiling silently stops
    // cleaning up once the suite has opened that many — walk until the registry
    // reports empty instead, with a bound only to avoid an infinite loop.
    for (var id = 0; openDocumentCount() > 0 && id < 100000; id++) {
      try {
        await closeDocument(id: id);
      } catch (_) {}
    }
  });

  group('plain text', () {
    test('round-trips bytes through Rust', () async {
      final id = await openDocument(
        bytes: utf8.encode('hello\nworld\n'),
        format: TitanFormat.plainText,
      );
      expect(fullText(id: id), 'hello\nworld\n');

      final encoded = await encodeDocument(id: id);
      expect(utf8.decode(encoded.bytes), 'hello\nworld\n');
      expect(encoded.revision, BigInt.zero);
    });

    test('edits report revisions and survive undo/redo', () async {
      final id = newDocument(format: TitanFormat.plainText);

      final inserted = insertText(id: id, at: 0, text: 'abc');
      expect(inserted.inserted, 3);
      expect(fullText(id: id), 'abc');

      replaceRange(id: id, start: 1, end: 2, text: 'XY');
      expect(fullText(id: id), 'aXYc');

      undo(id: id);
      expect(fullText(id: id), 'abc');
      redo(id: id);
      expect(fullText(id: id), 'aXYc');

      final stats = documentStats(id: id);
      expect(stats.dirty, isTrue);
      expect(stats.canUndo, isTrue);

      final encoded = await encodeDocument(id: id);
      expect(encoded.revision, stats.revision);
      expect(
        await markSaved(id: id, encodedRevision: encoded.revision),
        isTrue,
      );
      expect(documentStats(id: id).dirty, isFalse);

      insertText(id: id, at: 4, text: '!');
      expect(
        await markSaved(id: id, encodedRevision: encoded.revision),
        isFalse,
      );
      expect(documentStats(id: id).dirty, isTrue);
    });

    test('offsets are UTF-16 code units, matching Dart string indices', () {
      // A CJK character outside the BMP is two UTF-16 units but one scalar.
      // If Rust used chars here, this insert would land in the wrong place.
      const text = 'a\u{20BB7}b';
      final id = newDocument(format: TitanFormat.plainText);
      insertText(id: id, at: 0, text: text);

      expect(documentStats(id: id).lenUtf16, text.length);
      expect(documentStats(id: id).lenUtf16, 4);
      expect(documentStats(id: id).lenChars, 3);

      insertText(id: id, at: 3, text: '!');
      expect(fullText(id: id), 'a\u{20BB7}!b');
    });

    test('a Rust error surfaces as a Dart exception', () {
      expect(() => fullText(id: 9999), throwsA(anything));
    });
  });

  group('docx', () {
    test('creates, edits and re-opens its own file', () async {
      final id = newDocument(format: TitanFormat.docx);
      insertText(id: id, at: 0, text: 'Hello from Titan');
      final bytes = (await encodeDocument(id: id)).bytes;

      // A real DOCX is a ZIP: "PK\x03\x04".
      expect(bytes.sublist(0, 2), [0x50, 0x4B]);
      expect(bytes.length, greaterThan(400));

      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.docx,
      );
      expect(fullText(id: reopened), contains('Hello from Titan'));
    });

    test('preserves unmodelled parts across a round trip', () async {
      final id = newDocument(format: TitanFormat.docx);
      insertText(id: id, at: 0, text: 'first\nsecond');
      final once = (await encodeDocument(id: id)).bytes;

      final reopened = await openDocument(
        bytes: once,
        format: TitanFormat.docx,
      );
      final twice = (await encodeDocument(id: reopened)).bytes;

      // Byte-identical would depend on zip metadata; equal text plus a
      // comparable size is the honest assertion.
      expect(fullText(id: reopened), 'first\nsecond');
      expect((twice.length - once.length).abs(), lessThan(64));
    });
  });

  group('xlsx', () {
    test('creates a workbook and reads back its grid as text', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      insertText(id: id, at: 0, text: 'name\tqty\nbolt\t4');
      final bytes = (await encodeDocument(id: id)).bytes;
      expect(bytes.sublist(0, 2), [0x50, 0x4B]);

      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.xlsx,
      );
      final text = fullText(id: reopened);
      expect(text, contains('name'));
      expect(text, contains('bolt'));
      expect(text, contains('\t'));
    });

    test(
      'types a formula into a cell and reads back the computed value',
      () async {
        // The whole point of the grid bridge: before it existed, 269 functions
        // were implemented in Rust and no Dart caller could reach one of them.
        final bytes = File(
          'rust/tests/fixtures/titan-formulas.xlsx',
        ).readAsBytesSync();
        final id = await openDocument(bytes: bytes, format: TitanFormat.xlsx);

        sheetSetCell(id: id, sheet: 0, row: 100, column: 0, input: '2');
        sheetSetCell(id: id, sheet: 0, row: 101, column: 0, input: '3');
        final report = sheetSetCell(
          id: id,
          sheet: 0,
          row: 102,
          column: 0,
          input: '=SUM(A101:A102)',
        );
        expect(report.circular, isEmpty);

        final cells = sheetViewport(
          id: id,
          sheet: 0,
          top: 102,
          left: 0,
          bottom: 102,
          right: 0,
        );
        expect(cells, hasLength(1));
        expect(cells.first.kind, TitanCellKind.number);
        expect(cells.first.number, 5.0);
        expect(cells.first.formula, 'SUM(A101:A102)');
        expect(cells.first.reference, 'A103');
      },
    );

    test(
      'lists sheets, previews a formula and offers its function names',
      () async {
        final bytes = File(
          'rust/tests/fixtures/titan-sample.xlsx',
        ).readAsBytesSync();
        final id = await openDocument(bytes: bytes, format: TitanFormat.xlsx);

        final sheets = sheetList(id: id);
        expect(sheets, isNotEmpty);
        expect(sheets.first.name, isNotEmpty);

        // A preview computes without storing.
        final previewed = sheetPreviewFormula(
          id: id,
          sheet: 0,
          formula: '=1+2',
        );
        expect(previewed.number, 3.0);

        final names = calcFunctionNames();
        expect(names, contains('SUM'));
        expect(names, contains('VLOOKUP'));
        expect(names.length, greaterThan(250));
      },
    );

    test('a formula the parser refuses is reported, not stored', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      expect(
        () => sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '=SUM('),
        throwsA(anything),
      );
    });

    test('undoes a grid edit and recomputes what read it', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '2');
      sheetSetCell(id: id, sheet: 0, row: 1, column: 0, input: '=A1*10');
      sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '5');

      List<TitanCell> dependent() =>
          sheetViewport(id: id, sheet: 0, top: 1, left: 0, bottom: 1, right: 0);
      expect(dependent().first.number, 50.0);

      expect(sheetCanUndo(id: id), isTrue);
      sheetUndo(id: id);
      expect(dependent().first.number, 20.0);
      sheetRedo(id: id);
      expect(dependent().first.number, 50.0);
    });
  });

  // The grid-operation half of the sheet bridge. `flutter analyze` proves these
  // compile and `cargo test` proves the core is right; only running them proves
  // the generated bindings marshal an `i64` count, a tuple list, and a
  // `Result<_, String>` the same way on both sides.
  group('xlsx grid operations', () {
    /// The text of one cell, or `''` where nothing is stored.
    String cellAt(int id, int row, int column) {
      final cells = sheetViewport(
        id: id,
        sheet: 0,
        top: row,
        left: column,
        bottom: row,
        right: column,
      );
      return cells.isEmpty ? '' : cells.first.display;
    }

    test(
      'inserting a row moves what is below it and follows the formulas',
      () async {
        final id = newDocument(format: TitanFormat.xlsx);
        sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '10');
        sheetSetCell(id: id, sheet: 0, row: 1, column: 0, input: '20');
        sheetSetCell(id: id, sheet: 0, row: 2, column: 0, input: '=SUM(A1:A2)');

        final report = sheetInsertRows(id: id, sheet: 0, row: 0, count: 1);
        expect(report.circular, isEmpty);
        expect(report.revision, greaterThan(BigInt.zero));

        // Everything slid down one, and the sum followed rather than staying
        // pinned to rows that no longer hold those numbers.
        expect(cellAt(id, 0, 0), '');
        expect(cellAt(id, 1, 0), '10');
        expect(cellAt(id, 3, 0), '30');
        final moved = sheetViewport(
          id: id,
          sheet: 0,
          top: 3,
          left: 0,
          bottom: 3,
          right: 0,
        );
        expect(moved.first.formula, 'SUM(A2:A3)');
      },
    );

    test(
      'deleting a column leaves #REF! in a formula that read into it',
      () async {
        final id = newDocument(format: TitanFormat.xlsx);
        sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '7');
        sheetSetCell(id: id, sheet: 0, row: 0, column: 1, input: '=A1*2');

        // A negative count deletes. The reference into the deleted column must
        // break loudly; quietly re-pointing it at whatever moved into that
        // position is the failure this asserts against.
        sheetInsertColumns(id: id, sheet: 0, column: 0, count: -1);
        expect(cellAt(id, 0, 0), '#REF!');
      },
    );

    test('sheets are added, renamed, reordered and deleted', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      final added = sheetAdd(id: id, name: 'Data');
      expect(added, 1);
      expect(sheetList(id: id).map((s) => s.name), contains('Data'));

      // A formula that names a sheet has to be rewritten when the sheet is
      // renamed, or it reads a name nothing answers to.
      sheetSetCell(id: id, sheet: 1, row: 0, column: 0, input: '4');
      sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '=Data!A1+1');
      expect(cellAt(id, 0, 0), '5');

      sheetRename(id: id, sheet: 1, name: 'Inputs');
      final renamed = sheetViewport(
        id: id,
        sheet: 0,
        top: 0,
        left: 0,
        bottom: 0,
        right: 0,
      );
      expect(renamed.first.formula, 'Inputs!A1+1');
      expect(renamed.first.display, '5');

      sheetMove(id: id, from: 1, to: 0);
      expect(sheetList(id: id).first.name, 'Inputs');

      sheetDelete(id: id, sheet: 0);
      expect(sheetList(id: id).map((s) => s.name), isNot(contains('Inputs')));
      // The formula that read the deleted sheet now says so.
      expect(cellAt(id, 0, 0), '#REF!');
    });

    test('a duplicate sheet name is made unique rather than refused', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      final first = sheetList(id: id).first.name;
      final index = sheetAdd(id: id, name: first);
      expect(sheetList(id: id)[index].name, isNot(first));
    });

    test('sorting a rectangle carries whole rows with their key', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      for (final (row, key, label) in const [
        (0, '3', 'gamma'),
        (1, '1', 'alpha'),
        (2, '2', 'beta'),
      ]) {
        sheetSetCell(id: id, sheet: 0, row: row, column: 0, input: key);
        sheetSetCell(id: id, sheet: 0, row: row, column: 1, input: label);
      }

      sheetSortRange(
        id: id,
        sheet: 0,
        top: 0,
        left: 0,
        bottom: 2,
        right: 1,
        by: 0,
        ascending: true,
      );

      expect(
        [cellAt(id, 0, 0), cellAt(id, 1, 0), cellAt(id, 2, 0)],
        ['1', '2', '3'],
      );
      // The labels travelled with their keys. Sorting one column in place and
      // leaving the other is how a sorted sheet becomes wrong data.
      expect(
        [cellAt(id, 0, 1), cellAt(id, 1, 1), cellAt(id, 2, 1)],
        ['alpha', 'beta', 'gamma'],
      );
    });

    test('merging and freezing read back as sheet features', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      expect(sheetFeatures(id: id, sheet: 0).merged, isEmpty);

      sheetSetMerge(
        id: id,
        sheet: 0,
        top: 1,
        left: 0,
        bottom: 1,
        right: 2,
        merged: true,
      );
      sheetFreeze(id: id, sheet: 0, rows: 1, columns: 2);

      final features = sheetFeatures(id: id, sheet: 0);
      expect(features.merged, hasLength(1));
      expect(features.merged.first.top, 1);
      expect(features.merged.first.left, 0);
      expect(features.merged.first.bottom, 1);
      expect(features.merged.first.right, 2);
      expect(features.frozenRows, 1);
      expect(features.frozenColumns, 2);
      // A freeze is not a draggable split, and a UI draws the two differently.
      expect(features.split, isFalse);

      sheetSetMerge(
        id: id,
        sheet: 0,
        top: 1,
        left: 0,
        bottom: 1,
        right: 2,
        merged: false,
      );
      sheetFreeze(id: id, sheet: 0, rows: 0, columns: 0);
      final cleared = sheetFeatures(id: id, sheet: 0);
      expect(cleared.merged, isEmpty);
      expect(cleared.frozenRows, 0);
    });

    test('recalculate reports what it computed, and redo is offered', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '2');
      sheetSetCell(id: id, sheet: 0, row: 1, column: 0, input: '=A1*3');

      final report = sheetRecalculate(id: id);
      expect(report.computed, greaterThan(0));
      expect(report.unreadable, isEmpty);
      expect(report.blocked, isEmpty);

      expect(sheetCanRedo(id: id), isFalse);
      sheetUndo(id: id);
      expect(sheetCanRedo(id: id), isTrue);
    });

    test(
      'a grid operation on a sheet that is not there is an exception',
      () async {
        final id = newDocument(format: TitanFormat.xlsx);
        expect(
          () => sheetFreeze(id: id, sheet: 99, rows: 1, columns: 1),
          throwsA(anything),
        );
      },
    );
  });

  // The reader half: everything Phases 4 to 7 parse. `titan-features.xlsx` is
  // hand-built by `make_fixtures.py` to carry a chart, a pivot cache and an
  // external link at once, so these assert real values rather than checking
  // that an absent thing is absent — which passes just as happily when the
  // decode across the boundary is broken.
  group('xlsx workbook features', () {
    Future<int> featured() async => openDocument(
      bytes: File('rust/tests/fixtures/titan-features.xlsx').readAsBytesSync(),
      format: TitanFormat.xlsx,
    );

    test('panes, merges, outline, hidden lines and the filter cross', () async {
      final features = sheetFeatures(id: await featured(), sheet: 0);
      expect(features.frozenRows, 1);
      expect(features.frozenColumns, 1);
      // A freeze is not a draggable split, and a UI draws the two differently.
      expect(features.split, isFalse);

      expect(features.merged, hasLength(1));
      expect(features.merged.first.top, 5);
      expect(features.merged.first.right, 1);

      // Hidden and grouped are separate facts about a line, set on different
      // lines in the fixture so conflating them fails here.
      expect(features.hiddenRows, contains(3));
      expect(features.hiddenColumns, contains(2));
      expect(features.columnOutline, contains((2, 2)));
      expect(features.rowOutline, contains((2, 1)));

      expect(features.protected, isTrue);
      expect(features.autoFilter, isNotNull);
      expect(features.autoFilter!.right, 3);
    });

    test(
      'a styled cell reports the font, fill, border and alignment',
      () async {
        final id = await featured();
        // A1 carries cellXf 1: Cambria 12 bold, a solid fill, a part-set border
        // and centred/top alignment with an indent.
        final heading = sheetCellStyle(id: id, sheet: 0, row: 0, column: 0);
        expect(heading.bold, isTrue);
        expect(heading.font, 'Cambria');
        expect(heading.size, 12.0);
        expect(heading.color, 'FF1F4E79');
        expect(heading.fill, 'FFFFF2CC');
        expect(heading.horizontal, 'center');
        expect(heading.vertical, 'top');
        expect(heading.wrap, isTrue);
        expect(heading.indent, 2);
        // Left, right, top, bottom — and the right edge is deliberately unset,
        // so a reader that fills all four from one style fails here.
        expect(heading.borders, hasLength(4));
        expect(heading.borders[0], 'thin');
        expect(heading.borders[1], isNull);
        expect(heading.borders[2], 'medium');

        // A2 carries the default xf and must not inherit the heading's weight.
        expect(
          sheetCellStyle(id: id, sheet: 0, row: 1, column: 0).bold,
          isFalse,
        );
      },
    );

    test('conditional formatting is evaluated, not merely reported', () async {
      final id = await featured();
      // B3 holds 50 against a `cellIs greaterThan 40` rule, so the rule is the
      // one that matched and its differential format comes back applied.
      final matched = sheetConditionalFormat(
        id: id,
        sheet: 0,
        row: 2,
        column: 1,
      );
      expect(matched.kind, 'format');
      expect(matched.bold, isTrue);
      expect(matched.color, 'FF9C0006');

      // B2 holds 10 and matches nothing.
      final missed = sheetConditionalFormat(
        id: id,
        sheet: 0,
        row: 1,
        column: 1,
      );
      expect(missed.kind, 'none');

      // D3 holds 0.5 in a min/max data bar over 0.25..0.5, so it fills whole.
      final bar = sheetConditionalFormat(id: id, sheet: 0, row: 2, column: 3);
      expect(bar.kind, 'bar');
      expect(bar.fraction, closeTo(1.0, 1e-9));
      expect(bar.fill, 'FF638EC6');
    });

    test(
      'validations, hyperlinks and tables cross with their detail',
      () async {
        final id = await featured();

        final rules = sheetValidations(id: id, sheet: 0);
        expect(rules, hasLength(2));
        expect(rules[0].kind, 'list');
        expect(rules[0].prompt, 'Pick one');
        expect(rules[0].errorStyle, 'warning');
        expect(rules[0].allowBlank, isTrue);
        expect(rules[1].kind, 'whole');
        expect(rules[1].operator_, 'between');
        expect(rules[1].formula2, '100');

        final links = sheetHyperlinks(id: id, sheet: 0);
        expect(links, hasLength(2));
        // The sheet part stores `r:id="rId2"`; the address lives in the rels
        // part beside it. `rId2` is not something a UI can open.
        expect(links[0].target, 'https://example.invalid/report');
        expect(links[0].tooltip, 'Open the report');
        // An internal destination is not a target and never had a relationship.
        expect(links[1].target, isNull);
        expect(links[1].location, 'Data!A1');

        final tables = sheetTables(id: id);
        expect(tables, hasLength(1));
        expect(tables.first.name, 'Sales');
        expect(tables.first.style, 'TableStyleMedium2');
        expect(tables.first.bandedRows, isTrue);
        expect(tables.first.columns, ['Region', 'Units', 'Note', 'Share']);
        expect(tables.first.headerRows, 1);
      },
    );

    test(
      'a chart lists its series and lays out into drawable geometry',
      () async {
        final id = await featured();

        final charts = sheetCharts(id: id);
        expect(charts, hasLength(1));
        // A title split across two runs in the file is one title here.
        expect(charts.first.title, 'Units by region');
        // The kind a chart *reports* is the same vocabulary the authoring
        // calls accept, so a host can read one and pass it back:
        // `sheetSetChartKind` takes 'column', not the raw 'barChart' element
        // name the part happens to spell it with.
        expect(charts.first.kind, 'column');
        expect(charts.first.categories, ['North', 'South', 'East']);
        expect(charts.first.pivotSource, isNull);

        final drawing = sheetChartDrawing(
          id: id,
          chart: 0,
          width: 400,
          height: 300,
        );
        expect(drawing.width, 400.0);
        expect(drawing.height, 300.0);
        expect(drawing.plot.width, greaterThan(0.0));
        expect(drawing.shapes, isNotEmpty);
        // Three categories, one series: three bars, whatever else is drawn
        // around them.
        final bars = drawing.shapes.where((s) => s.kind == 'rect').toList();
        expect(bars.length, greaterThanOrEqualTo(3));
        // Geometry, not a raster — every shape has to land inside the canvas.
        for (final shape in drawing.shapes) {
          expect(shape.x, greaterThanOrEqualTo(-1.0));
          expect(shape.x, lessThanOrEqualTo(401.0));
        }
      },
    );

    test('a pivot is computed from its cache, not read back', () async {
      final id = await featured();
      expect(sheetPivotCount(id: id), 1);

      final grid = sheetPivotGrid(id: id, pivot: 0);
      expect(grid.name, 'RegionTotals');
      expect(grid.measures, ['Sum of Units']);
      // Two distinct regions over three records: North 10 + 90, South 50.
      expect(grid.rows, hasLength(2));
      expect(grid.grandTotal, 150.0);
      final totals = grid.rowTotals.whereType<double>().toList();
      expect(totals, containsAll(<double>[100.0, 50.0]));
    });

    test('an external link says whether its numbers are live', () async {
      final id = await featured();

      final links = sheetExternalLinks(id: id);
      expect(links, hasLength(1));
      expect(links.first.index, 1);
      expect(links.first.target, 'Budget.xlsx');
      expect(links.first.sheets, ['Budget']);
      expect(links.first.cached, isTrue);
      expect(links.first.cachedCells, greaterThan(0));
      // The source is not in the package, so what it holds is cached, and a UI
      // must be able to say so rather than presenting it as live.
      expect(links.first.freshness, 'cached');

      // The host reads the files, not the engine: this passes bytes for a
      // target that does not match, so the link keeps its cache and stays
      // `cached` rather than being blanked.
      final after = sheetRefreshExternalLinks(
        id: id,
        sources: [
          ('Nowhere.xlsx', Uint8List.fromList(const [0x50, 0x4B, 0x03, 0x04])),
        ],
      );
      expect(after, hasLength(1));
      expect(after.first.cached, isTrue);
      expect(after.first.cachedCells, greaterThan(0));
      expect(after.first.freshness, isNot('fresh'));
    });
  });

  // What-if analysis (`XLA-23`, roadmap Phase 9). These work by substituting a
  // value into an input cell and recalculating the whole model, over and over,
  // which is what they are rather than a naive implementation of them.
  group('what-if analysis', () {
    test('goal seek solves for the input, as one undoable edit', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '10');
      sheetSetCell(id: id, sheet: 0, row: 1, column: 0, input: '=A1*3');

      final found = sheetGoalSeek(
        id: id,
        targetSheet: 0,
        targetRow: 1,
        targetColumn: 0,
        goal: 60,
        changingSheet: 0,
        changingRow: 0,
        changingColumn: 0,
      );
      expect(found.converged, isTrue);
      expect(found.input, closeTo(20.0, 1e-6));
      expect(found.result, closeTo(60.0, 1e-6));
      expect(found.residual.abs(), lessThan(1e-6));

      // The answer is in the model.
      final solved = sheetViewport(
        id: id,
        sheet: 0,
        top: 0,
        left: 0,
        bottom: 0,
        right: 0,
      );
      expect(solved.first.number, closeTo(20.0, 1e-6));

      // And one undo takes it back, the way Excel's Cancel does — however
      // many trial values the search needed on the way.
      expect(sheetCanUndo(id: id), isTrue);
      sheetUndo(id: id);
      final back = sheetViewport(
        id: id,
        sheet: 0,
        top: 0,
        left: 0,
        bottom: 0,
        right: 0,
      );
      expect(back.first.number, 10.0);
    });

    test('goal seek names unrelated cells rather than timing out', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '1');
      sheetSetCell(id: id, sheet: 0, row: 0, column: 1, input: '7');
      sheetSetCell(id: id, sheet: 0, row: 1, column: 1, input: '=B1*2');

      // B2 does not read A1. "Did not converge" would read as *try harder*
      // when the real problem is a mistyped reference.
      expect(
        () => sheetGoalSeek(
          id: id,
          targetSheet: 0,
          targetRow: 1,
          targetColumn: 1,
          goal: 60,
          changingSheet: 0,
          changingRow: 0,
          changingColumn: 0,
        ),
        throwsA(
          predicate(
            (error) => error.toString().contains('does not change'),
            'names the cells as unrelated',
          ),
        ),
      );
    });

    test('a data table computes one answer per input and restores it', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '1');
      sheetSetCell(id: id, sheet: 0, row: 0, column: 1, input: '=A1*A1');

      final answers = sheetDataTable(
        id: id,
        formulaSheet: 0,
        formulaRow: 0,
        formulaColumn: 1,
        inputSheet: 0,
        inputRow: 0,
        inputColumn: 0,
        values: [1, 2, 3, 4],
      );
      expect(answers.map((a) => a.number), [1.0, 4.0, 9.0, 16.0]);
      expect(answers.every((a) => a.kind == TitanCellKind.number), isTrue);

      // The input is back where it started — a data table that leaves its last
      // trial value has changed the model it was asked to report on.
      final input = sheetViewport(
        id: id,
        sheet: 0,
        top: 0,
        left: 0,
        bottom: 0,
        right: 0,
      );
      expect(input.first.number, 1.0);
    });

    test(
      'a data table keeps an error answer rather than dropping the row',
      () async {
        final id = newDocument(format: TitanFormat.xlsx);
        sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '1');
        sheetSetCell(id: id, sheet: 0, row: 0, column: 1, input: '=10/A1');

        final answers = sheetDataTable(
          id: id,
          formulaSheet: 0,
          formulaRow: 0,
          formulaColumn: 1,
          inputSheet: 0,
          inputRow: 0,
          inputColumn: 0,
          values: [2, 0, 5],
        );
        // Dropping the divide-by-zero would silently shorten the results and
        // misalign every later row against its input.
        expect(answers, hasLength(3));
        expect(answers[1].kind, TitanCellKind.error);
        expect(answers[1].value, contains('DIV'));
        expect(answers[2].number, 2.0);
      },
    );

    test(
      'a two-variable table pairs its inputs the way Excel names them',
      () async {
        final id = newDocument(format: TitanFormat.xlsx);
        sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '0');
        sheetSetCell(id: id, sheet: 0, row: 1, column: 0, input: '0');
        sheetSetCell(id: id, sheet: 0, row: 0, column: 1, input: '=A1+A2*10');

        final grid = sheetDataTable2D(
          id: id,
          formulaSheet: 0,
          formulaRow: 0,
          formulaColumn: 1,
          rowInputRow: 0,
          rowInputColumn: 0,
          rowValues: [1, 2],
          columnInputRow: 1,
          columnInputColumn: 0,
          columnValues: [3, 4],
        );
        // The row input runs along the top, the column input down the side.
        // Swapping them transposes the grid without changing a number in it.
        expect(grid.map((row) => row.map((v) => v.number).toList()), [
          [31.0, 32.0],
          [41.0, 42.0],
        ]);
      },
    );
  });

  // The trust boundary (`XLA-20`). Everything from the roadmap's Phase 12 on
  // runs code or fetches data because a file asked it to; this is the decision
  // that gates all of it, and it has to be reachable from the host to be worth
  // anything.
  group('the trust boundary', () {
    /// A workbook that asks for every capability at once: a macro project, a
    /// data connection, an external link, an add-in and a Power Query mashup.
    /// Built by `make_fixtures.py`, where the part names are visible.
    Uint8List withMacros() => Uint8List.fromList(
      File('rust/tests/fixtures/titan-macros.xlsm').readAsBytesSync(),
    );

    test('an ordinary workbook asks for nothing and says so', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      final bytes = (await encodeDocument(id: id)).bytes;

      final report = inspectDocumentTrust(
        bytes: bytes,
        origin: TitanTrustOrigin.untrusted,
      );
      expect(report.activeContent, isFalse);
      expect(report.macroPart, isNull);
      expect(report.requested, isEmpty);
      expect(report.granted, isEmpty);
      expect(report.sealed, isNull);
      // The wording matters: "nothing to permit" is not a refusal, and a UI
      // that shows a refusal here trains users to click through real ones.
      expect(report.reason, contains('nothing to permit'));
    });

    test(
      'a macro-bearing workbook is visible as one, and is still readable',
      () async {
        final report = inspectDocumentTrust(
          bytes: withMacros(),
          origin: TitanTrustOrigin.untrusted,
        );
        // The thing a UI must show *before* opening: this file is not ordinary.
        expect(report.activeContent, isTrue);
        expect(report.macroPart, 'xl/vbaProject.bin');
        expect(report.dataConnections, isTrue);
        expect(report.externalLinks, 1);
        expect(report.addIns, isTrue);
        expect(report.embeddedQueries, isTrue);

        // It wants everything, and at an untrusted origin it gets nothing.
        expect(report.requested, hasLength(5));
        expect(report.granted, isEmpty);
        expect(report.reason, contains('run its macros'));
        // The refusal must not read as a failure to open.
        expect(report.reason, contains('readable'));

        // And it genuinely does open and read.
        final id = await openDocument(
          bytes: withMacros(),
          format: TitanFormat.xlsx,
        );
        expect(fullText(id: id), contains('readable'));
      },
    );

    test(
      'approval grants what was asked for, and a plain file stays empty',
      () async {
        final approved = inspectDocumentTrust(
          bytes: withMacros(),
          origin: TitanTrustOrigin.sessionApproved,
        );
        expect(approved.granted, hasLength(5));
        expect(approved.granted, contains('runMacros'));

        // A trusted location is a longer lifetime, not a wider reach.
        final located = inspectDocumentTrust(
          bytes: withMacros(),
          origin: TitanTrustOrigin.trustedLocation,
        );
        expect(located.granted, approved.granted);

        // A capability the document never asked for can never be granted, so a
        // bug that flips an origin cannot become execution with no source.
        final id = newDocument(format: TitanFormat.xlsx);
        final plain = (await encodeDocument(id: id)).bytes;
        for (final origin in TitanTrustOrigin.values) {
          expect(
            inspectDocumentTrust(bytes: plain, origin: origin).granted,
            isEmpty,
            reason: '$origin',
          );
        }
      },
    );

    test('a sealed file is reported as intact, not as corrupt', () async {
      // An ECMA-376 encrypted package is an OLE container whose payload is the
      // `EncryptedPackage` stream. Before this existed it reached the ZIP
      // reader and surfaced as a damaged file, sending the user to repair
      // something with nothing wrong with it.
      final ole = <int>[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
      final report = inspectDocumentTrust(
        bytes: Uint8List.fromList(ole),
        origin: TitanTrustOrigin.untrusted,
      );
      // A truncated container has no directory, so this one reports nothing
      // rather than failing — a trust check must never stop a file opening.
      expect(report.sealed, anyOf(isNull, 'encrypted'));
      expect(report.activeContent, isFalse);
    });

    test(
      'the capability names are stable identifiers a host can switch on',
      () async {
        const known = {
          'runMacros',
          'runEmbeddedCode',
          'fetchExternalData',
          'refreshExternalLinks',
          'loadAddIns',
        };
        final report = inspectDocumentTrust(
          bytes: withMacros(),
          origin: TitanTrustOrigin.sessionApproved,
        );
        for (final name in [...report.requested, ...report.granted]) {
          expect(known, contains(name));
        }
      },
    );
  });

  group('VBA source inspection', () {
    test('lists and reads a real project without executing it', () async {
      final id = await openDocument(
        bytes: _corpusMember('apache-poi/SimpleMacro.xlsm'),
        format: TitanFormat.xlsx,
      );
      final before = documentStats(id: id);
      final beforeText = fullText(id: id);

      final modules = workbookMacroModules(id: id);
      expect(modules, isNotEmpty);
      expect(modules.first.name, isNotEmpty);
      expect(modules.first.streamName, isNotEmpty);
      expect(modules.first.description, isA<String>());
      expect(
        modules.first.kind,
        anyOf(
          TitanMacroModuleKind.standard,
          TitanMacroModuleKind.documentOrClass,
        ),
      );
      expect(modules.first.readOnly, isA<bool>());
      expect(modules.first.private, isA<bool>());

      String? procedureSource;
      for (final module in modules) {
        final source = workbookMacroSource(id: id, module: module.name);
        if (RegExp(
          r'\b(Sub|Function)\b',
          caseSensitive: false,
        ).hasMatch(source)) {
          procedureSource = source;
          break;
        }
      }
      expect(procedureSource, isNotNull);

      // Merely looking at code must never run an open handler, make an edit,
      // or dirty the workbook. Execution has a separate consent-gated API.
      final after = documentStats(id: id);
      expect(after.revision, before.revision);
      expect(after.dirty, before.dirty);
      expect(fullText(id: id), beforeText);
    });

    test(
      'a workbook with no project lists none and source returns an error',
      () {
        final id = newDocument(format: TitanFormat.xlsx);
        expect(workbookMacroModules(id: id), isEmpty);
        expect(
          () => workbookMacroSource(id: id, module: 'MissingModule'),
          throwsA(
            predicate(
              (error) =>
                  error.toString().contains('does not contain a VBA project'),
            ),
          ),
        );
      },
    );
  });

  group('pptx', () {
    test('creates a deck, types a title and body, and reopens', () async {
      final id = newDocument(format: TitanFormat.pptx);
      // A blank deck is a title and a body placeholder: two empty lines. It is
      // not the empty string, and the bridge must agree with Rust about that.
      expect(fullText(id: id), '\n');

      insertText(id: id, at: 0, text: 'Titan roadmap');
      insertText(id: id, at: 14, text: 'Ship the PPTX codec');
      final bytes = (await encodeDocument(id: id)).bytes;
      expect(bytes.sublist(0, 2), [0x50, 0x4B]);

      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.pptx,
      );
      expect(fullText(id: reopened), 'Titan roadmap\nShip the PPTX codec');
      expect(documentStats(id: reopened).format, TitanFormat.pptx);
    });

    test(
      'adding a slide is a line count change, not a lost placeholder',
      () async {
        final id = newDocument(format: TitanFormat.pptx);
        insertText(id: id, at: 0, text: 'One\nTwo\nThree');
        final bytes = (await encodeDocument(id: id)).bytes;

        final reopened = await openDocument(
          bytes: bytes,
          format: TitanFormat.pptx,
        );
        // Three title paragraphs plus the still-empty body placeholder.
        expect(fullText(id: reopened), 'One\nTwo\nThree\n');
      },
    );
  });

  group('legacy Office', () {
    test('creates and reopens a Word DOC', () async {
      final id = newDocument(format: TitanFormat.doc);
      insertText(id: id, at: 0, text: 'Legacy Word\nCJK: \u{20BB7}');
      final bytes = (await encodeDocument(id: id)).bytes;
      expect(bytes.sublist(0, 8), [
        0xD0,
        0xCF,
        0x11,
        0xE0,
        0xA1,
        0xB1,
        0x1A,
        0xE1,
      ]);

      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.doc,
      );
      expect(fullText(id: reopened), 'Legacy Word\nCJK: \u{20BB7}');
      expect(documentStats(id: reopened).format, TitanFormat.doc);
    });

    test('creates and reopens an Excel XLS', () async {
      final id = newDocument(format: TitanFormat.xls);
      insertText(id: id, at: 0, text: 'item\tqty\nbolt\t4');
      final bytes = (await encodeDocument(id: id)).bytes;

      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.xls,
      );
      expect(fullText(id: reopened), 'item\tqty\nbolt\t4');
      expect(documentStats(id: reopened).format, TitanFormat.xls);
    });

    test('creates and reopens a PowerPoint PPT', () async {
      final id = newDocument(format: TitanFormat.ppt);
      insertText(id: id, at: 0, text: 'Legacy deck\nSecond line');
      final bytes = (await encodeDocument(id: id)).bytes;

      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.ppt,
      );
      expect(fullText(id: reopened), 'Legacy deck\nSecond line');
      expect(documentStats(id: reopened).format, TitanFormat.ppt);
    });
  });

  group('OpenDocument', () {
    test('creates and reopens an ODT', () async {
      final id = newDocument(format: TitanFormat.odt);
      insertText(id: id, at: 0, text: 'ODF text\nCJK: \u{20BB7}');
      final bytes = (await encodeDocument(id: id)).bytes;
      expect(bytes.sublist(0, 2), [0x50, 0x4B]);

      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.odt,
      );
      expect(fullText(id: reopened), 'ODF text\nCJK: \u{20BB7}');
      expect(documentStats(id: reopened).format, TitanFormat.odt);
    });

    test('creates and reopens an ODS', () async {
      final id = newDocument(format: TitanFormat.ods);
      insertText(id: id, at: 0, text: 'item\tqty\nbolt\t4');
      final bytes = (await encodeDocument(id: id)).bytes;

      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.ods,
      );
      expect(fullText(id: reopened), 'item\tqty\nbolt\t4');
      expect(documentStats(id: reopened).format, TitanFormat.ods);
    });

    test('creates and reopens an ODP', () async {
      final id = newDocument(format: TitanFormat.odp);
      insertText(id: id, at: 0, text: 'ODF deck\nSecond line');
      final bytes = (await encodeDocument(id: id)).bytes;

      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.odp,
      );
      expect(fullText(id: reopened), 'ODF deck\nSecond line');
      expect(documentStats(id: reopened).format, TitanFormat.odp);
    });
  });

  group('oblix', () {
    test('creates a note archive, types notes, and reopens', () async {
      final id = newDocument(format: TitanFormat.oblix);
      // A new archive is an empty buffer, not an "Untitled" note.
      expect(fullText(id: id), '');

      insertText(id: id, at: 0, text: '# Groceries\n\nbread\nmilk\n\n# Ideas');
      final bytes = (await encodeDocument(id: id)).bytes;
      expect(bytes.sublist(0, 2), [0x50, 0x4B]);

      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.oblix,
      );
      expect(fullText(id: reopened), '# Groceries\n\nbread\nmilk\n\n# Ideas');
      expect(documentStats(id: reopened).format, TitanFormat.oblix);
    });

    test('reads an Oblix export and refuses to restructure it', () async {
      final bytes = File(
        'rust/tests/fixtures/titan-sample.oblix',
      ).readAsBytesSync();
      final id = await openDocument(bytes: bytes, format: TitanFormat.oblix);
      expect(fullText(id: id), startsWith('# Quarterly plan\n\nNorth region'));

      // Saving what was opened is always allowed.
      expect((await encodeDocument(id: id)).bytes, bytes);

      // Adding a note to someone else's export is not, and the reason has to
      // reach the UI as a sentence rather than a code.
      insertText(
        id: id,
        at: fullText(id: id).length,
        text: '\n\n# Fourth',
      );
      await expectLater(
        encodeDocument(id: id),
        throwsA(
          predicate(
            (error) => error.toString().contains('3 note(s)'),
            'explains that the archive holds three notes',
          ),
        ),
      );
    });
  });

  group('pdf', () {
    test('creates a document, types into it, and reopens', () async {
      final id = newDocument(format: TitanFormat.pdf);
      expect(fullText(id: id), '');

      insertText(id: id, at: 0, text: 'Titan writes PDFs\nSecond line');
      final bytes = (await encodeDocument(id: id)).bytes;
      // A PDF starts with "%PDF-".
      expect(utf8.decode(bytes.sublist(0, 5)), '%PDF-');

      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.pdf,
      );
      expect(fullText(id: reopened), 'Titan writes PDFs\nSecond line');
    });

    test('refuses to write text its font cannot draw', () async {
      // The error has to cross the bridge as an exception, not as a silently
      // substituted character.
      final id = newDocument(format: TitanFormat.pdf);
      insertText(id: id, at: 0, text: 'Kanji: 日本語');
      await expectLater(encodeDocument(id: id), throwsA(anything));
    });

    test('edits a word in a saved PDF and reopens it', () async {
      // That the *append* path is used for foreign files is asserted in the
      // Rust suite, which can inspect the bytes; here the point is that the
      // whole open-edit-save-reopen cycle survives the bridge.
      final source = newDocument(format: TitanFormat.pdf);
      insertText(id: source, at: 0, text: 'Titan reads PDFs');
      final original = (await encodeDocument(id: source)).bytes;

      final id = await openDocument(bytes: original, format: TitanFormat.pdf);
      replaceRange(id: id, start: 6, end: 11, text: 'opens');
      final edited = (await encodeDocument(id: id)).bytes;

      final reopened = await openDocument(
        bytes: edited,
        format: TitanFormat.pdf,
      );
      expect(fullText(id: reopened), 'Titan opens PDFs');
    });

    test(
      'exposes exact canvas objects and plans only the scanned page',
      () async {
        final bytes = File(
          'rust/tests/fixtures/titan-sample.pdf',
        ).readAsBytesSync();
        final id = await openDocument(bytes: bytes, format: TitanFormat.pdf);

        expect(pdfCanvasPageCount(id: id), 3);
        final first = pdfCanvasPage(id: id, pageIndex: 0);
        final title = first.elements.singleWhere(
          (element) => element.text == 'Titan reads PDFs',
        );
        expect(title.kind, TitanPdfCanvasElementKind.text);
        expect(title.bounds.left, closeTo(72, 0.01));

        final plan = pdfOcrPlan(id: id);
        expect(plan.documentRevision, BigInt.zero);
        expect(plan.sourceFingerprint, matches(RegExp(r'^[0-9a-f]{64}$')));
        expect(plan.pages.map((page) => page.pageIndex), [2]);
        expect(plan.pages.single.widthPoints, 612);
        expect(plan.pages.single.heightPoints, 792);
      },
    );

    test('links, bookmarks and named destinations cross the bridge', () async {
      final bytes = File(
        'rust/tests/fixtures/titan-navigation.pdf',
      ).readAsBytesSync();
      final id = await openDocument(bytes: bytes, format: TitanFormat.pdf);

      expect(pdfBookmarks(id: id).map((bookmark) => bookmark.title), [
        'Chapter one',
        'Details',
        'Appendix',
      ]);
      expect(pdfNamedDestinations(id: id).single.name, 'appendix');

      final link = addPdfCanvasUrlLink(
        id: id,
        pageIndex: 0,
        bounds: const TitanPdfCanvasBounds(
          left: 72,
          top: 100,
          width: 140,
          height: 24,
        ),
        url: 'https://tensoractivity.com',
      );
      expect(link.element!.linkTarget!.url, 'https://tensoractivity.com');
      final retargeted = setPdfCanvasLinkPage(
        id: id,
        elementId: link.element!.id,
        targetPageIndex: 1,
      );
      expect(retargeted.element!.linkTarget!.pageIndex, 1);

      addPdfBookmark(
        id: id,
        siblingIndex: 2,
        title: 'Bridge bookmark',
        target: const TitanPdfLinkTarget(namedDestination: 'appendix'),
        open: true,
      );
      renamePdfNamedDestination(id: id, oldName: 'appendix', newName: 'annex');
      expect(pdfNamedDestinations(id: id).single.name, 'annex');
      expect(
        pdfBookmarks(id: id)
            .where((bookmark) => bookmark.title == 'Bridge bookmark')
            .single
            .target!
            .namedDestination,
        'annex',
      );

      final saved = (await encodeDocument(id: id)).bytes;
      final reopened = await openDocument(
        bytes: saved,
        format: TitanFormat.pdf,
      );
      expect(pdfNamedDestinations(id: reopened).single.name, 'annex');
      expect(pdfBookmarks(id: reopened), hasLength(4));
      expect(
        pdfCanvasPage(
          id: reopened,
          pageIndex: 0,
        ).elements.any((element) => element.linkTarget?.pageIndex == 1),
        isTrue,
      );
    });

    test('AcroForm filling and flattening cross the bridge', () async {
      final original = File(
        'rust/tests/fixtures/titan-acroform.pdf',
      ).readAsBytesSync();
      final id = await openDocument(bytes: original, format: TitanFormat.pdf);
      final fields = pdfFormFields(id: id);
      expect(fields, hasLength(5));
      final name = fields.singleWhere((field) => field.name == 'profile.name');
      final country = fields.singleWhere((field) => field.name == 'country');
      expect(name.kind, TitanPdfFormFieldKind.text);
      expect(name.widgets.single.pageIndex, 0);
      expect(country.options.first.label, 'United Kingdom');

      expect(
        setPdfFormText(
          id: id,
          fieldId: name.id,
          value: 'Bridge Name',
        ).value.text,
        'Bridge Name',
      );
      setPdfFormChoices(id: id, fieldId: country.id, values: ['us']);
      final filled = (await encodeDocument(id: id)).bytes;
      final filledId = await openDocument(
        bytes: filled,
        format: TitanFormat.pdf,
      );
      expect(
        pdfFormFields(
          id: filledId,
        ).singleWhere((field) => field.name == 'profile.name').value.text,
        'Bridge Name',
      );

      flattenPdfForm(id: id);
      final flattened = (await encodeDocument(id: id)).bytes;
      final flattenedId = await openDocument(
        bytes: flattened,
        format: TitanFormat.pdf,
      );
      expect(pdfFormFields(id: flattenedId), isEmpty);
      expect(fullText(id: flattenedId), contains('Bridge Name'));
    });

    test('real PDF passwords cross the open and save bridge', () async {
      final original = File(
        'rust/tests/fixtures/titan-encrypted-userpw.pdf',
      ).readAsBytesSync();
      await expectLater(
        openDocument(bytes: original, format: TitanFormat.pdf),
        throwsA(anything),
      );
      final id = await openDocument(
        bytes: original,
        format: TitanFormat.pdf,
        password: 'opensesame',
      );
      expect(fullText(id: id), contains('password'));
      final element = pdfCanvasPage(id: id, pageIndex: 0).elements.first;
      replacePdfCanvasText(
        id: id,
        elementId: element.id,
        text: 'Protected bridge text',
      );
      final saved = (await encodeDocument(id: id)).bytes;
      final reopened = await openDocument(
        bytes: saved,
        format: TitanFormat.pdf,
        password: 'opensesame',
      );
      expect(fullText(id: reopened), contains('Protected bridge text'));
    });

    test('PDF extract and split bytes cross the bridge', () async {
      final original = File(
        'rust/tests/fixtures/titan-sample.pdf',
      ).readAsBytesSync();
      final extracted = await extractPdfPages(
        bytes: original,
        pages: [2, 0, 2],
      );
      final extractedId = await openDocument(
        bytes: extracted,
        format: TitanFormat.pdf,
      );
      expect(pdfCanvasPageCount(id: extractedId), 2);

      final parts = await splitPdfPages(bytes: original);
      expect(parts, hasLength(3));
      for (final part in parts) {
        final partId = await openDocument(bytes: part, format: TitanFormat.pdf);
        expect(pdfCanvasPageCount(id: partId), 1);
      }
    });

    test('PDF page editing and merge bytes cross the bridge', () async {
      final original = File(
        'rust/tests/fixtures/titan-sample.pdf',
      ).readAsBytesSync();

      final cropped = await cropPdfPage(
        bytes: original,
        pageIndex: 0,
        bounds: const TitanPdfCanvasBounds(
          left: 50,
          top: 40,
          width: 300,
          height: 400,
        ),
      );
      final croppedId = await openDocument(
        bytes: cropped,
        format: TitanFormat.pdf,
      );
      final croppedPage = pdfCanvasPage(id: croppedId, pageIndex: 0);
      expect(croppedPage.width, closeTo(300, 0.001));
      expect(croppedPage.height, closeTo(400, 0.001));

      final duplicated = await duplicatePdfPage(
        bytes: original,
        pageIndex: 0,
        at: 1,
      );
      final duplicatedId = await openDocument(
        bytes: duplicated,
        format: TitanFormat.pdf,
      );
      expect(pdfCanvasPageCount(id: duplicatedId), 4);
      expect(
        pdfCanvasPage(id: duplicatedId, pageIndex: 0).text,
        pdfCanvasPage(id: duplicatedId, pageIndex: 1).text,
      );

      final targetId = newDocument(format: TitanFormat.pdf);
      insertText(id: targetId, at: 0, text: 'Import target');
      final target = (await encodeDocument(id: targetId)).bytes;
      final imported = await importPdfPages(
        targetBytes: target,
        sourceBytes: original,
        sourcePages: [1, 0, 1],
        at: 1,
      );
      final importedId = await openDocument(
        bytes: imported,
        format: TitanFormat.pdf,
      );
      expect(pdfCanvasPageCount(id: importedId), 4);

      final firstSourcePage = (await splitPdfPages(bytes: original)).first;
      final merged = await mergePdfDocuments(
        documents: [
          TitanPdfInput(bytes: target),
          TitanPdfInput(bytes: firstSourcePage),
        ],
      );
      final mergedId = await openDocument(
        bytes: merged,
        format: TitanFormat.pdf,
      );
      expect(pdfCanvasPageCount(id: mergedId), 2);
      expect(fullText(id: mergedId), contains('Import target'));
      expect(fullText(id: mergedId), contains('Titan reads PDFs'));
    });

    test('PDF advanced object editing crosses the bridge', () async {
      final id = newDocument(format: TitanFormat.pdf);
      final first = (await addPdfCanvasImage(
        id: id,
        pageIndex: 0,
        bounds: const TitanPdfCanvasBounds(
          left: 20,
          top: 30,
          width: 60,
          height: 40,
        ),
        bytes: File(
          'android/app/src/main/res/mipmap-mdpi/ic_launcher.png',
        ).readAsBytesSync(),
        rotationDegrees: 0,
      )).element!;
      final second = (await addPdfCanvasImage(
        id: id,
        pageIndex: 0,
        bounds: const TitanPdfCanvasBounds(
          left: 120,
          top: 80,
          width: 50,
          height: 50,
        ),
        bytes: File(
          'android/app/src/main/res/mipmap-hdpi/ic_launcher.png',
        ).readAsBytesSync(),
        rotationDegrees: 0,
      )).element!;
      final third = (await addPdfCanvasImage(
        id: id,
        pageIndex: 0,
        bounds: const TitanPdfCanvasBounds(
          left: 240,
          top: 140,
          width: 40,
          height: 40,
        ),
        bytes: File(
          'android/app/src/main/res/mipmap-xhdpi/ic_launcher.png',
        ).readAsBytesSync(),
        rotationDegrees: 0,
      )).element!;

      setPdfCanvasImageCropAndMask(
        id: id,
        elementId: first.id,
        crop: const TitanPdfCanvasImageCrop(
          left: 0.1,
          top: 0.15,
          width: 0.8,
          height: 0.7,
        ),
        mask: TitanPdfCanvasImageMask.ellipse,
      );
      setPdfCanvasImageStyle(
        id: id,
        elementId: first.id,
        opacity: 0.6,
        blendMode: TitanPdfCanvasBlendMode.multiply,
      );
      await replacePdfCanvasImage(
        id: id,
        elementId: first.id,
        bytes: File(
          'ios/Runner/Assets.xcassets/AppIcon.appiconset/'
          'Icon-App-40x40@1x.png',
        ).readAsBytesSync(),
      );

      final selected = selectPdfCanvasElements(
        id: id,
        pageIndex: 0,
        bounds: const TitanPdfCanvasBounds(
          left: 0,
          top: 0,
          width: 400,
          height: 300,
        ),
        fullyContained: true,
      );
      expect(
        selected.where(
          (element) => element.kind == TitanPdfCanvasElementKind.image,
        ),
        hasLength(3),
      );

      final grouped = groupPdfCanvasElements(
        id: id,
        elementIds: [first.id, second.id],
      );
      final groupIds = grouped.elements
          .map((element) => element.groupId)
          .toSet();
      expect(groupIds, hasLength(1));
      expect(groupIds.single, isNotNull);
      final members = pdfCanvasGroupMembers(id: id, elementId: first.id);
      expect(members, hasLength(2));
      final beforeTransform = members.map((element) => element.bounds).toList();
      transformPdfCanvasElements(
        id: id,
        elementIds: members.map((element) => element.id).toList(),
        bounds: const TitanPdfCanvasBounds(
          left: 50,
          top: 50,
          width: 180,
          height: 100,
        ),
      );
      undoPdfCanvas(id: id);
      expect(
        pdfCanvasGroupMembers(
          id: id,
          elementId: first.id,
        ).map((element) => element.bounds),
        beforeTransform,
      );
      redoPdfCanvas(id: id);

      alignPdfCanvasElements(
        id: id,
        elementIds: [first.id, second.id, third.id],
        alignment: TitanPdfCanvasAlignment.top,
      );
      distributePdfCanvasElements(
        id: id,
        elementIds: [third.id, first.id, second.id],
        distribution: TitanPdfCanvasDistribution.horizontal,
      );
      final snapped = snapPdfCanvasElements(
        id: id,
        elementIds: [third.id],
        deltaX: 0,
        deltaY: 0,
        tolerance: 8,
        gridSize: 10,
      );
      expect(snapped.appliedDeltaX.isFinite, isTrue);
      expect(snapped.appliedDeltaY.isFinite, isTrue);

      final saved = (await encodeDocument(id: id)).bytes;
      final reopened = await openDocument(
        bytes: saved,
        format: TitanFormat.pdf,
      );
      final reopenedImages = pdfCanvasPage(id: reopened, pageIndex: 0).elements
          .where((element) => element.kind == TitanPdfCanvasElementKind.image)
          .toList();
      expect(reopenedImages, hasLength(3));
      final styled = reopenedImages.singleWhere(
        (element) => element.imageCrop != null,
      );
      expect(styled.imageMask, TitanPdfCanvasImageMask.ellipse);
      expect(styled.opacity, closeTo(0.6, 0.001));
      expect(styled.blendMode, TitanPdfCanvasBlendMode.multiply);
      expect(
        pdfCanvasGroupMembers(id: reopened, elementId: styled.id),
        hasLength(2),
      );
      ungroupPdfCanvasElements(id: reopened, elementId: styled.id);
      expect(
        pdfCanvasGroupMembers(id: reopened, elementId: styled.id),
        hasLength(1),
      );
    });

    test('native OCR coordinates cross the channel and Rust bridge', () async {
      final bytes = File(
        'rust/tests/fixtures/titan-sample.pdf',
      ).readAsBytesSync();
      final id = await openDocument(bytes: bytes, format: TitanFormat.pdf);
      final expectedFingerprint = pdfOcrPlan(id: id).sourceFingerprint;
      const channel = MethodChannel(PdfOcrCoordinator.channelName);
      var nativeCalls = 0;
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            nativeCalls++;
            expect(call.method, 'recognizePdfPages');
            final arguments = (call.arguments as Map).cast<String, Object?>();
            final pages = arguments['pages']! as List;
            expect((pages.single as Map)['pageIndex'], 2);
            expect(arguments['expectedSourceFingerprint'], expectedFingerprint);
            return <String, Object?>{
              'sourceFingerprint': expectedFingerprint,
              'pages': [
                {
                  'pageIndex': 2,
                  'imageWidth': 1224,
                  'imageHeight': 1584,
                  'engine': 'bridge-test',
                  'script': 'latin',
                  'blocks': [
                    {
                      'bounds': {
                        'left': 0.1,
                        'top': 0.1,
                        'right': 0.7,
                        'bottom': 0.2,
                      },
                      'lines': [
                        {
                          'text': 'Scanned \u{20BB7} text',
                          'bounds': {
                            'left': 0.1,
                            'top': 0.1,
                            'right': 0.7,
                            'bottom': 0.2,
                          },
                          'confidence': 0.95,
                          'language': 'en',
                          'rotationDegrees': 0.0,
                          'words': [
                            {
                              'text': 'Scanned',
                              'bounds': {
                                'left': 0.1,
                                'top': 0.1,
                                'right': 0.3,
                                'bottom': 0.2,
                              },
                              'confidence': 0.95,
                              'language': 'en',
                              'rotationDegrees': 0.0,
                            },
                            {
                              'text': '\u{20BB7}',
                              'bounds': {
                                'left': 0.32,
                                'top': 0.1,
                                'right': 0.38,
                                'bottom': 0.2,
                              },
                              'confidence': 0.91,
                              'language': 'zh-Hans',
                              'rotationDegrees': 0.0,
                            },
                            {
                              'text': 'text',
                              'bounds': {
                                'left': 0.4,
                                'top': 0.1,
                                'right': 0.55,
                                'bottom': 0.2,
                              },
                              'confidence': 0.96,
                              'language': 'en',
                              'rotationDegrees': 0.0,
                            },
                          ],
                        },
                      ],
                    },
                  ],
                },
              ],
            };
          });
      try {
        final outcome = await PdfOcrCoordinator(
          channel: channel,
        ).recognizeScannedPages(documentId: id, pdfBytes: bytes);
        expect(nativeCalls, 1);
        expect(outcome.pagesApplied, 1);
        expect(outcome.wordsAdded, 3);
        expect(outcome.text, endsWith('Scanned \u{20BB7} text'));

        final scanned = pdfCanvasPage(id: id, pageIndex: 2);
        expect(scanned.ocrComplete, isTrue);
        final character = scanned.elements.singleWhere(
          (element) => element.text == '\u{20BB7}',
        );
        expect(character.kind, TitanPdfCanvasElementKind.ocrText);
        expect(character.bounds.left, closeTo(0.32 * 612, 0.001));

        // Recognition is session state until it is written into the page.
        // Clearing it puts the page back on the plan.
        expect(clearPdfOcr(id: id, pageIndices: [2]), greaterThan(0));
        expect(pdfCanvasPage(id: id, pageIndex: 2).ocrComplete, isFalse);
        expect(
          pdfOcrPlan(id: id).pages.map((page) => page.pageIndex),
          contains(2),
        );
      } finally {
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .setMockMethodCallHandler(channel, null);
      }
    });

    test('a written OCR layer keeps the scan across the bridge', () async {
      final bytes = File(
        'rust/tests/fixtures/titan-sample.pdf',
      ).readAsBytesSync();
      final id = await openDocument(bytes: bytes, format: TitanFormat.pdf);
      final expectedFingerprint = pdfOcrPlan(id: id).sourceFingerprint;
      const channel = MethodChannel(PdfOcrCoordinator.channelName);
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            return <String, Object?>{
              'sourceFingerprint': expectedFingerprint,
              'pages': [
                {
                  'pageIndex': 2,
                  'imageWidth': 1224,
                  'imageHeight': 1584,
                  'engine': 'bridge-test',
                  'script': 'latin',
                  'blocks': [
                    {
                      'bounds': {
                        'left': 0.1,
                        'top': 0.1,
                        'right': 0.7,
                        'bottom': 0.2,
                      },
                      'lines': [
                        {
                          'text': 'Invoice total',
                          'bounds': {
                            'left': 0.1,
                            'top': 0.1,
                            'right': 0.7,
                            'bottom': 0.2,
                          },
                          'confidence': 0.95,
                          'language': 'en',
                          'rotationDegrees': 0.0,
                          'words': [
                            {
                              'text': 'Invoice',
                              'bounds': {
                                'left': 0.1,
                                'top': 0.1,
                                'right': 0.3,
                                'bottom': 0.2,
                              },
                              'confidence': 0.95,
                              'language': 'en',
                              'rotationDegrees': 0.0,
                            },
                            {
                              'text': 'total',
                              'bounds': {
                                'left': 0.4,
                                'top': 0.1,
                                'right': 0.55,
                                'bottom': 0.2,
                              },
                              'confidence': 0.96,
                              'language': 'en',
                              'rotationDegrees': 0.0,
                            },
                          ],
                        },
                      ],
                    },
                  ],
                },
              ],
            };
          });
      try {
        await PdfOcrCoordinator(
          channel: channel,
        ).recognizeScannedPages(documentId: id, pdfBytes: bytes);

        final written = persistPdfOcrLayer(id: id, pageIndices: [2]);
        expect(written.elements, isNotEmpty);

        // The searchable-PDF contract: the picture is still the picture, and
        // the words are findable after the file is written and reopened.
        final saved = (await encodeDocument(id: id)).bytes;
        final reopened = await openDocument(
          bytes: saved,
          format: TitanFormat.pdf,
        );
        expect(fullText(id: reopened), contains('Invoice total'));
        final page = pdfCanvasPage(id: reopened, pageIndex: 2);
        expect(page.needsOcr, isFalse);
        expect(
          page.elements.any(
            (element) => element.kind == TitanPdfCanvasElementKind.image,
          ),
          isTrue,
          reason: 'the scan was dropped instead of kept under the text layer',
        );
        expect(
          page.elements.any(
            (element) =>
                element.decorationKind ==
                TitanPdfDocumentDecorationKind.ocrLayer,
          ),
          isTrue,
        );
      } finally {
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .setMockMethodCallHandler(channel, null);
      }
    });

    test('born-digital pages never invoke the native OCR channel', () async {
      final id = newDocument(format: TitanFormat.pdf);
      insertText(id: id, at: 0, text: 'Exact PDF text');
      final bytes = (await encodeDocument(id: id)).bytes;
      final reopened = await openDocument(
        bytes: bytes,
        format: TitanFormat.pdf,
      );
      const channel = MethodChannel(PdfOcrCoordinator.channelName);
      var nativeCalls = 0;
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            nativeCalls++;
            return <Object?>[];
          });
      try {
        final outcome = await PdfOcrCoordinator(
          channel: channel,
        ).recognizeScannedPages(documentId: reopened, pdfBytes: bytes);
        expect(outcome.usedNativeEngine, isFalse);
        expect(nativeCalls, 0);
        expect(outcome.text, 'Exact PDF text');
      } finally {
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .setMockMethodCallHandler(channel, null);
      }
    });
  });

  group('pdf whole-file operations', () {
    test('signature detection crosses the bridge', () async {
      // Detection, never verification: `AGENTS.md` §5 keeps cryptographic
      // signatures out of scope, and this is the part that needs none of it —
      // a UI has to be able to warn, before the first edit, that saving makes
      // viewers report the document as changed since it was signed.
      final unsigned = File(
        'rust/tests/fixtures/titan-sample.pdf',
      ).readAsBytesSync();
      final info = await pdfSignatureInfo(bytes: unsigned);
      expect(info.count, 0);
      expect(info.certified, isFalse);
      expect(info.unsignedFields, isFalse);
      expect(
        info.saveWillReportAChange,
        isFalse,
        reason: 'an unsigned document must not warn',
      );
    });

    test('protection information and rewrite cross the bridge', () async {
      final original = File(
        'rust/tests/fixtures/titan-sample.pdf',
      ).readAsBytesSync();
      expect((await pdfSecurityInfo(bytes: original)).encrypted, isFalse);

      final protectedBytes = await setPdfSecurity(
        bytes: original,
        userPassword: 'reader-key',
        ownerPassword: 'owner-key',
        permissions: const TitanPdfPermissions(
          printLowQuality: true,
          modify: false,
          copy: false,
          annotate: false,
          fillForms: true,
          accessibility: true,
          assemble: false,
          printHighQuality: false,
        ),
        allowSignatureInvalidation: false,
      );
      await expectLater(
        openDocument(bytes: protectedBytes, format: TitanFormat.pdf),
        throwsA(anything),
      );

      // The two roles must come back distinguishable, and the eight advisory
      // flags must survive the crossing individually rather than as one blob.
      final asUser = await pdfSecurityInfo(
        bytes: protectedBytes,
        password: 'reader-key',
      );
      expect(asUser.encrypted, isTrue);
      expect(asUser.authentication, TitanPdfAuthentication.user);
      expect(asUser.permissions.printLowQuality, isTrue);
      expect(asUser.permissions.copy, isFalse);
      expect(asUser.permissions.modify, isFalse);
      expect(asUser.permissions.fillForms, isTrue);

      final asOwner = await pdfSecurityInfo(
        bytes: protectedBytes,
        password: 'owner-key',
      );
      expect(asOwner.authentication, TitanPdfAuthentication.owner);
    });

    test('optimization bytes and report cross the bridge', () async {
      final original = File(
        'rust/tests/fixtures/titan-sample.pdf',
      ).readAsBytesSync();
      final result = await optimizePdfDocument(
        bytes: original,
        options: const TitanPdfOptimizeOptions(
          maxImageDimension: 600,
          jpegQuality: 80,
          subsetFonts: true,
          deduplicateObjects: true,
          dropOrphans: true,
          allowSignatureInvalidation: false,
        ),
      );
      // A BigInt field that marshals wrong is the classic FRB failure here.
      expect(result.report.originalBytes, BigInt.from(original.length));
      expect(
        result.report.objectsAfter,
        lessThanOrEqualTo(result.report.objectsBefore),
      );

      final id = await openDocument(
        bytes: result.bytes,
        format: TitanFormat.pdf,
      );
      expect(pdfCanvasPageCount(id: id), 3);
      expect(fullText(id: id), contains('Titan reads PDFs'));
    });

    test('flattening removes interactivity across the bridge', () async {
      final original = File(
        'rust/tests/fixtures/titan-acroform.pdf',
      ).readAsBytesSync();
      final before = await openDocument(
        bytes: original,
        format: TitanFormat.pdf,
      );
      expect(pdfFormFields(id: before), isNotEmpty);

      final result = await flattenPdfDocument(bytes: original);
      expect(result.report.formFieldsRemoved, greaterThan(0));
      expect(result.report.pagesChanged, greaterThan(0));

      final after = await openDocument(
        bytes: result.bytes,
        format: TitanFormat.pdf,
      );
      expect(pdfFormFields(id: after), isEmpty);
    });

    test('images become an image-only PDF across the bridge', () async {
      final image = Uint8List.fromList(_png(8, 6, const [10, 200, 60]));
      final result = await imagesToPdfDocument(
        images: [image, image],
        options: const TitanPdfImageDocumentOptions(
          dpi: 72,
          margin: 0,
          pageWidth: null,
          pageHeight: null,
        ),
      );
      expect(result.pageCount, 2);

      final id = await openDocument(
        bytes: result.bytes,
        format: TitanFormat.pdf,
      );
      expect(pdfCanvasPageCount(id: id), 2);
      final elements = pdfCanvasPage(id: id, pageIndex: 0).elements;
      expect(elements, hasLength(1));
      expect(elements.single.kind, TitanPdfCanvasElementKind.image);
    });

    test('redaction removes the text rather than covering it', () async {
      final original = File(
        'rust/tests/fixtures/titan-sample.pdf',
      ).readAsBytesSync();
      final before = await openDocument(
        bytes: original,
        format: TitanFormat.pdf,
      );
      expect(fullText(id: before), contains('Titan reads PDFs'));

      // A region has to cover a drawing object completely, so take the bounds
      // from the element itself rather than inventing a rectangle.
      final target = pdfCanvasPage(id: before, pageIndex: 0).elements
          .firstWhere(
            (element) => element.text?.contains('Titan reads PDFs') ?? false,
          );
      final result = await redactPdfDocument(
        bytes: original,
        regions: [
          TitanPdfRedactionRegion(
            pageIndex: 0,
            left: target.bounds.left,
            top: target.bounds.top,
            width: target.bounds.width,
            height: target.bounds.height,
          ),
        ],
        options: const TitanPdfRedactionOptions(
          replacementColor: TitanPdfCanvasColor(red: 0, green: 0, blue: 0),
          allowSignedDocumentChange: false,
        ),
      );
      expect(result.report.contentObjectsRemoved, greaterThan(0));
      expect(result.report.regionsApplied, 1);
      // Append-only: the earlier revision still holds what was removed, and the
      // report has to keep saying so or a UI will promise permanence wrongly.
      expect(result.report.sourceRevisionRetained, isTrue);

      final after = await openDocument(
        bytes: result.bytes,
        format: TitanFormat.pdf,
      );
      expect(fullText(id: after), isNot(contains('Titan reads PDFs')));
      expect(fullText(id: after), contains('Words without spaces'));
    });

    test('an image element hands its own pixels across the bridge', () async {
      // K2. The payload a canvas needs to show a thumbnail without rasterising
      // a whole page — and a struct with a String, bytes and two ints is
      // exactly the shape that marshals wrong when it marshals wrong at all.
      final image = Uint8List.fromList(_png(8, 6, const [10, 200, 60]));
      final made = await imagesToPdfDocument(
        images: [image],
        options: const TitanPdfImageDocumentOptions(
          dpi: 72,
          margin: 0,
          pageWidth: null,
          pageHeight: null,
        ),
      );
      final id = await openDocument(bytes: made.bytes, format: TitanFormat.pdf);
      final element = pdfCanvasPage(id: id, pageIndex: 0).elements.single;
      expect(element.kind, TitanPdfCanvasElementKind.image);

      final preview = await pdfCanvasImagePreview(
        id: id,
        elementId: element.id,
      );
      expect(preview.format, anyOf('png', 'jpeg'));
      expect(preview.widthPixels, 8);
      expect(preview.heightPixels, 6);
      expect(preview.bytes, isNotEmpty);
      // The natural size, not the page size: a page render would be far larger.
      expect(preview.bytes.length, lessThan(made.bytes.length));

      // A text element has no picture, and the refusal has to cross as an
      // exception rather than as empty bytes a caller would try to decode.
      final textId = await openDocument(
        bytes: File('rust/tests/fixtures/titan-sample.pdf').readAsBytesSync(),
        format: TitanFormat.pdf,
      );
      final text = pdfCanvasPage(id: textId, pageIndex: 0).elements.firstWhere(
        (candidate) => candidate.kind == TitanPdfCanvasElementKind.text,
      );
      await expectLater(
        pdfCanvasImagePreview(id: textId, elementId: text.id),
        throwsA(anything),
      );
    });

    test('a PDF converts to Office formats across the bridge', () async {
      final original = File(
        'rust/tests/fixtures/titan-sample.pdf',
      ).readAsBytesSync();
      final converted = await convertPdfDocument(
        bytes: original,
        to: TitanFormat.docx,
      );
      final docxId = await openDocument(
        bytes: converted.bytes,
        format: TitanFormat.docx,
      );
      expect(fullText(id: docxId), contains('Titan reads PDFs'));
      expect(converted.notes, isNotEmpty);

      final backToPdf = await convertDocumentToPdf(
        bytes: converted.bytes,
        from: TitanFormat.docx,
      );
      final pdfId = await openDocument(
        bytes: backToPdf.bytes,
        format: TitanFormat.pdf,
      );
      expect(pdfCanvasPageCount(id: pdfId), greaterThan(0));
    });
  });

  group('pdf structure and layers', () {
    test('layers and their content membership cross the bridge', () async {
      final bytes = File(
        'rust/tests/fixtures/titan-structure.pdf',
      ).readAsBytesSync();
      final id = await openDocument(bytes: bytes, format: TitanFormat.pdf);

      final layers = pdfLayers(id: id);
      expect(layers.map((layer) => layer.name), ['Foreground', 'Background']);
      expect(layers.first.visible, isTrue);
      expect(layers.last.visible, isFalse);
      expect(layers.last.locked, isTrue);

      final hidden = setPdfLayerVisible(
        id: id,
        layerId: layers.first.id,
        visible: false,
      );
      expect(hidden.visible, isFalse);
      expect(pdfLayers(id: id).first.visible, isFalse);

      final memberships = pdfLayerMemberships(id: id);
      expect(memberships, isNotEmpty);
      final moved = setPdfLayerMembership(
        id: id,
        membershipId: memberships.first.id,
        layerIds: [layers.last.id],
      );
      expect(moved.layerIds, [layers.last.id]);
    });

    test(
      'tagged structure, alt text and reading order cross the bridge',
      () async {
        final bytes = File(
          'rust/tests/fixtures/titan-structure.pdf',
        ).readAsBytesSync();
        final id = await openDocument(bytes: bytes, format: TitanFormat.pdf);

        final nodes = pdfStructureNodes(id: id);
        expect(nodes, isNotEmpty);
        expect(nodes.first.role, isNotEmpty);
        expect(nodes.first.mappedRole, isNotEmpty);

        final editable = nodes.firstWhere((node) => node.editable);
        expect(
          setPdfStructureNodeAltText(
            id: id,
            nodeId: editable.id,
            altText: 'Bridged node description',
          ).altText,
          'Bridged node description',
        );

        final content = pdfStructuredContent(id: id);
        expect(content, isNotEmpty);
        final image = content.firstWhere(
          (item) => item.kind == TitanPdfStructuredContentKind.image,
        );
        expect(
          setPdfContentAltText(
            id: id,
            contentId: image.id,
            altText: 'A bridged picture',
          ).altText,
          'A bridged picture',
        );

        // Reversing the order must move a known operation and undo must put it
        // back, which is what proves the u64 revision counters mean something.
        final page = content.where((item) => item.pageIndex == 0).toList();
        expect(page.length, greaterThan(1));
        int readingIndexOf(int contentId) => pdfStructuredContent(
          id: id,
        ).firstWhere((item) => item.id == contentId).readingIndex;

        final tracked = page.first.id;
        final before = readingIndexOf(tracked);
        setPdfPageReadingOrder(
          id: id,
          pageIndex: 0,
          contentIds: page.reversed.map((item) => item.id).toList(),
        );
        expect(readingIndexOf(tracked), isNot(before));

        undoPdfStructure(id: id);
        expect(readingIndexOf(tracked), before);
        redoPdfStructure(id: id);
        expect(readingIndexOf(tracked), isNot(before));
      },
    );
  });

  // Printing and PDF export (SHIP.md task 10). The page setup crosses the
  // bridge as one flat struct of switches, and the export comes back as bytes —
  // marshalling neither has been exercised anywhere else.
  group('printing', () {
    test('a page setup round-trips and changes the page count', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      for (var row = 0; row < 40; row++) {
        sheetSetCell(id: id, sheet: 0, row: row, column: 0, input: '$row');
      }
      expect(sheetPageCount(id: id, sheet: 0), 1);

      final setup = sheetPageSetup(id: id, sheet: 0);
      expect(setup.landscape, isFalse);
      sheetSetPageSetup(
        id: id,
        sheet: 0,
        setup: TitanPageSetup(
          landscape: true,
          paperSize: setup.paperSize,
          scale: setup.scale,
          fitToWidth: setup.fitToWidth,
          fitToHeight: setup.fitToHeight,
          firstPageNumber: setup.firstPageNumber,
          overThenDown: setup.overThenDown,
          marginLeft: setup.marginLeft,
          marginRight: setup.marginRight,
          marginTop: setup.marginTop,
          marginBottom: setup.marginBottom,
          marginHeader: setup.marginHeader,
          marginFooter: setup.marginFooter,
          printGridlines: true,
          printHeadings: setup.printHeadings,
          horizontalCentered: setup.horizontalCentered,
          verticalCentered: setup.verticalCentered,
          oddHeader: setup.oddHeader,
          oddFooter: '&RPage &P of &N',
          evenHeader: setup.evenHeader,
          evenFooter: setup.evenFooter,
          firstHeader: setup.firstHeader,
          firstFooter: setup.firstFooter,
          differentOddEven: setup.differentOddEven,
          differentFirst: setup.differentFirst,
          rowBreaks: Uint32List.fromList([10, 20]),
          columnBreaks: setup.columnBreaks,
        ),
      );

      final after = sheetPageSetup(id: id, sheet: 0);
      expect(after.landscape, isTrue);
      expect(after.printGridlines, isTrue);
      expect(after.oddFooter, '&RPage &P of &N');
      expect(after.rowBreaks, [10, 20]);
      // Two manual breaks make three pages out of what was one.
      expect(sheetPageCount(id: id, sheet: 0), 3);
    });

    test('a sheet and a workbook export as readable PDFs', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: 'Revenue');
      sheetSetCell(id: id, sheet: 0, row: 0, column: 1, input: '1250');

      final sheetPdf = await sheetExportPdf(id: id, sheet: 0);
      expect(sheetPdf.length, greaterThan(400));
      expect(String.fromCharCodes(sheetPdf.take(5)), '%PDF-');

      final workbookPdf = await workbookExportPdf(id: id);
      expect(workbookPdf.length, greaterThan(400));

      // And it reopens as a PDF with the sheet's text in it.
      final reopened = await openDocument(
        bytes: workbookPdf,
        format: TitanFormat.pdf,
      );
      expect(fullText(id: reopened), contains('Revenue'));
      await closeDocument(id: reopened);
    });

    test(
      'non-Western text is refused by name rather than drawn as boxes',
      () async {
        final id = newDocument(format: TitanFormat.xlsx);
        sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '収益');
        await expectLater(
          sheetExportPdf(id: id, sheet: 0),
          throwsA(
            predicate(
              (error) =>
                  error.toString().contains('Chinese, Japanese or Korean'),
            ),
          ),
        );
      },
    );
  });

  group('sheet authoring — SHIP.md section H', () {
    Future<int> features() async {
      final bytes = File(
        'rust/tests/fixtures/titan-features.xlsx',
      ).readAsBytesSync();
      return openDocument(bytes: bytes, format: TitanFormat.xlsx);
    }

    test('conditional formats author, reorder and delete', () async {
      final id = await features();
      final before = sheetConditionalFormats(id: id, sheet: 0);
      expect(before, isNotEmpty);

      final index = sheetAddConditionalFormat(
        id: id,
        sheet: 0,
        rule: TitanConditionalFormatRule(
          index: 0,
          ranges: const [TitanRange(top: 1, left: 1, bottom: 3, right: 1)],
          kind: 'cellIs',
          operator_: 'greaterThan',
          formulas: const ['40'],
          priority: 0,
          stopIfTrue: true,
          bottom: false,
          percent: false,
          belowAverage: false,
          colorScale: const [],
          differential: const TitanDifferentialFormat(
            bold: true,
            fillColor: 'FFFFC7CE',
          ),
        ),
      );
      final added = sheetConditionalFormats(id: id, sheet: 0);
      expect(added, hasLength(before.length + 1));
      expect(added[index].kind, 'cellIs');
      expect(added[index].stopIfTrue, isTrue);
      expect(added[index].differential?.fillColor, 'FFFFC7CE');

      // What one cell actually gets, after the rules run in priority order.
      final resolved = sheetConditionalFormat(id: id, sheet: 0, row: 1, column: 1);
      expect(resolved, isNotNull);

      final order = List<int>.generate(added.length, (at) => at).reversed.toList();
      sheetReorderConditionalFormats(id: id, sheet: 0, order: order);
      expect(
        sheetConditionalFormats(id: id, sheet: 0).first.kind,
        added.last.kind,
      );

      sheetDeleteConditionalFormat(id: id, sheet: 0, index: 0);
      expect(sheetConditionalFormats(id: id, sheet: 0), hasLength(added.length - 1));

      // A rule the caller got wrong is refused, not written.
      expect(
        () => sheetAddConditionalFormat(
          id: id,
          sheet: 0,
          rule: const TitanConditionalFormatRule(
            index: 0,
            ranges: [TitanRange(top: 1, left: 1, bottom: 3, right: 1)],
            kind: 'cellIs',
            operator_: 'between',
            formulas: ['10'],
            priority: 0,
            stopIfTrue: false,
            bottom: false,
            percent: false,
            belowAverage: false,
            colorScale: [],
          ),
        ),
        throwsA(anything),
      );
      await closeDocument(id: id);
    });

    test('a validation is authored and then enforced on input', () async {
      final id = await features();
      sheetSetValidation(
        id: id,
        sheet: 0,
        validation: const TitanValidation(
          ranges: [TitanRange(top: 10, left: 5, bottom: 10, right: 5)],
          kind: 'list',
          operator_: '',
          formula1: '"Draft,Final"',
          allowBlank: true,
          dropdown: true,
          errorStyle: 'stop',
        ),
      );
      final at = sheetValidationAt(id: id, sheet: 0, row: 10, column: 5);
      expect(at, isNotNull);
      expect(at!.validation.kind, 'list');
      expect(at.validation.dropdown, isTrue);

      // The rule is enforced through the same funnel every edit uses.
      expect(
        () => sheetSetCell(id: id, sheet: 0, row: 10, column: 5, input: 'Nope'),
        throwsA(anything),
      );
      sheetSetCell(id: id, sheet: 0, row: 10, column: 5, input: 'Final');

      sheetDeleteValidation(id: id, sheet: 0, index: at.index);
      expect(sheetValidationAt(id: id, sheet: 0, row: 10, column: 5), isNull);
      await closeDocument(id: id);
    });

    test('a comment thread is written, answered and resolved', () async {
      final id = await features();
      final parent = sheetAddComment(
        id: id,
        sheet: 0,
        row: 4,
        column: 2,
        text: 'Is this the final figure?',
        displayName: 'Reviewer',
      );
      sheetReplyToComment(
        id: id,
        sheet: 0,
        parent: parent,
        text: 'Yes — checked today.',
        displayName: 'Analyst',
      );
      sheetResolveComment(id: id, sheet: 0, comment: parent, resolved: true);

      final comments = sheetComments(id: id, sheet: 0);
      final thread = comments.where((comment) => comment.row == 4 && comment.column == 2);
      expect(thread, hasLength(2));
      expect(thread.first.threaded, isTrue);
      expect(thread.first.author, 'Reviewer');
      expect(thread.last.parent, thread.first.id);
      expect(thread.every((comment) => comment.resolved), isTrue);

      // One thread per cell; a second is refused rather than silently merged.
      expect(
        () => sheetAddComment(
          id: id,
          sheet: 0,
          row: 4,
          column: 2,
          text: 'Another',
          displayName: 'Reviewer',
        ),
        throwsA(anything),
      );
      await closeDocument(id: id);
    });

    test('a picture crosses the bridge with its description', () async {
      final id = await features();
      final image = sheetInsertImage(
        id: id,
        sheet: 0,
        row: 8,
        column: 0,
        bytes: _png(4, 4, const [200, 30, 30]),
        altText: 'Revenue by region',
        decorative: false,
      );
      final images = sheetImages(id: id);
      expect(images, hasLength(1));
      expect(images[image].altText, 'Revenue by region');
      expect(images[image].described, isTrue);
      expect(images[image].part_, isNotNull);

      sheetMoveImage(
        id: id,
        image: image,
        range: const TitanRange(top: 12, left: 1, bottom: 20, right: 5),
      );
      expect(sheetImages(id: id)[image].range?.top, 12);

      // A description is required, and an unsupported format is refused by name.
      expect(
        () => sheetInsertImage(
          id: id,
          sheet: 0,
          row: 30,
          column: 0,
          bytes: _png(2, 2, const [1, 2, 3]),
          altText: '   ',
          decorative: false,
        ),
        throwsA(anything),
      );
      expect(
        () => sheetInsertImage(
          id: id,
          sheet: 0,
          row: 30,
          column: 0,
          bytes: utf8.encode('<svg/>'),
          altText: 'A logo',
          decorative: false,
        ),
        throwsA(anything),
      );

      sheetDeleteImage(id: id, image: image);
      expect(sheetImages(id: id), isEmpty);
      await closeDocument(id: id);
    });

    test('a table is created, totalled and converted back', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      for (final row in [
        ['Region', 'Units'],
        ['North', '10'],
        ['South', '50'],
      ].asMap().entries) {
        for (final cell in row.value.asMap().entries) {
          sheetSetCell(
            id: id,
            sheet: 0,
            row: row.key,
            column: cell.key,
            input: cell.value,
          );
        }
      }

      final table = sheetCreateTable(
        id: id,
        sheet: 0,
        range: const TitanRange(top: 0, left: 0, bottom: 2, right: 1),
        hasHeaders: true,
        style: const TitanTableStyleOptions(
          name: 'TableStyleMedium2',
          bandedRows: true,
          bandedColumns: false,
          firstColumnEmphasis: false,
          lastColumnEmphasis: false,
        ),
      );
      expect(sheetTables(id: id), hasLength(1));
      expect(sheetTables(id: id)[table].columns, ['Region', 'Units']);

      sheetRenameTable(id: id, table: table, name: 'Sales');
      expect(sheetTables(id: id)[table].name, 'Sales');

      // Typing under a table extends it — the reason tables exist.
      sheetSetCell(id: id, sheet: 0, row: 3, column: 0, input: 'East');
      expect(sheetTables(id: id)[table].range.bottom, 3);

      sheetConvertTableToRange(id: id, table: table);
      expect(sheetTables(id: id), isEmpty);
      expect(
        sheetViewport(id: id, sheet: 0, top: 3, left: 0, bottom: 3, right: 0)
            .first
            .value,
        'East',
      );
      await closeDocument(id: id);
    });

    test('the data tools split, deduplicate and infer', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      for (final entry in ['North,10', 'South,50', 'North,10'].asMap().entries) {
        sheetSetCell(
          id: id,
          sheet: 0,
          row: entry.key,
          column: 0,
          input: entry.value,
        );
      }

      final written = sheetTextToColumns(
        id: id,
        sheet: 0,
        source: const TitanRange(top: 0, left: 0, bottom: 2, right: 0),
        options: TitanTextToColumnsOptions(
          mode: 'delimited',
          delimiters: ',',
          fixedWidths: Uint32List(0),
          columnTypes: const ['general', 'general'],
        ),
      );
      expect(written, 6);

      final removed = sheetRemoveDuplicates(
        id: id,
        sheet: 0,
        range: const TitanRange(top: 0, left: 0, bottom: 2, right: 1),
        keyColumns: Uint32List.fromList(const [0]),
      );
      expect(removed, 1);

      // Flash Fill: two examples, then the pattern carries.
      for (final entry in ['Ada Lovelace', 'Alan Turing', 'Grace Hopper']
          .asMap()
          .entries) {
        sheetSetCell(
          id: id,
          sheet: 0,
          row: 20 + entry.key,
          column: 4,
          input: entry.value,
        );
      }
      final examples = [
        const TitanFlashFillExample(row: 20, value: 'Lovelace'),
        const TitanFlashFillExample(row: 21, value: 'Turing'),
      ];
      final preview = sheetFlashFillPreview(
        id: id,
        sheet: 0,
        source: const TitanRange(top: 20, left: 4, bottom: 22, right: 4),
        destinationColumn: 5,
        examples: examples,
      );
      expect(preview.last.value, 'Hopper');
      expect(
        sheetFlashFill(
          id: id,
          sheet: 0,
          source: const TitanRange(top: 20, left: 4, bottom: 22, right: 4),
          destinationColumn: 5,
          examples: examples,
        ),
        3,
      );

      // An inference it cannot make says so rather than guessing.
      expect(
        () => sheetFlashFillPreview(
          id: id,
          sheet: 0,
          source: const TitanRange(top: 20, left: 4, bottom: 22, right: 4),
          destinationColumn: 6,
          examples: const [
            TitanFlashFillExample(row: 20, value: 'Nothing like the source'),
          ],
        ),
        throwsA(anything),
      );
      await closeDocument(id: id);
    });

    test('workbook protection records intent and refuses what it cannot hash', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      expect(sheetWorkbookProtection(id: id), isNull);

      sheetSetWorkbookProtection(id: id, structureLocked: true, windowsLocked: false);
      final protection = sheetWorkbookProtection(id: id);
      expect(protection, isNotNull);
      expect(protection!.structureLocked, isTrue);
      expect(protection.hasPassword, isFalse);

      sheetSetWorkbookPassword(id: id, password: 'secret');
      expect(sheetWorkbookProtection(id: id)!.hasPassword, isTrue);
      expect(
        () => sheetSetWorkbookPassword(id: id, password: 'p\u00e4ssword'),
        throwsA(anything),
      );

      sheetSetReadOnlyRecommended(id: id, recommended: true, userName: 'Finance');
      final sharing = sheetFileSharing(id: id);
      expect(sharing, isNotNull);
      expect(sharing!.readOnlyRecommended, isTrue);
      expect(sharing.userName, 'Finance');
      await closeDocument(id: id);
    });

    test('auditing traces precedents, dependents and cycles', () async {
      final id = newDocument(format: TitanFormat.xlsx);
      sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: '2');
      sheetSetCell(id: id, sheet: 0, row: 1, column: 0, input: '3');
      sheetSetCell(id: id, sheet: 0, row: 2, column: 0, input: '=SUM(A1:A2)');
      sheetSetCell(id: id, sheet: 0, row: 5, column: 0, input: '=1/0');
      sheetSetCell(id: id, sheet: 0, row: 6, column: 0, input: '=A6+1');
      sheetSetCell(id: id, sheet: 0, row: 8, column: 0, input: '=A9');

      final precedents = sheetPrecedents(
        id: id,
        sheet: 0,
        row: 2,
        column: 0,
        transitive: false,
      );
      expect(precedents, isNotEmpty);
      expect(precedents.first.label, isNotEmpty);

      final dependents = sheetDependents(
        id: id,
        sheet: 0,
        row: 0,
        column: 0,
        transitive: false,
      );
      expect(dependents.any((cell) => cell.row == 2), isTrue);

      expect(
        sheetEvaluationOrder(id: id, sheet: 0, row: 2, column: 0),
        isNotEmpty,
      );

      final broken = sheetBrokenFormulas(id: id);
      expect(broken.any((item) => item.cell.row == 5 && !item.inherited), isTrue);
      expect(broken.any((item) => item.cell.row == 6 && item.inherited), isTrue);

      final cycles = sheetCircularReferences(id: id);
      expect(
        cycles.any((cycle) => cycle.cells.any((cell) => cell.row == 8)),
        isTrue,
      );
      await closeDocument(id: id);
    });

    test('opening a template hands back a workbook', () async {
      // A template's bytes are a workbook's bytes with one content type
      // changed, and opening one must produce a document that saves as a
      // workbook rather than over the template.
      final id = newDocument(format: TitanFormat.xltx);
      expect(documentStats(id: id).format, TitanFormat.xltx);
      sheetSetCell(id: id, sheet: 0, row: 0, column: 0, input: 'From a template');
      final saved = (await encodeDocument(id: id)).bytes;
      final reopened = await openDocument(bytes: saved, format: TitanFormat.xlsx);
      expect(
        sheetViewport(id: reopened, sheet: 0, top: 0, left: 0, bottom: 0, right: 0)
            .first
            .value,
        'From a template',
      );
      await closeDocument(id: id);
      await closeDocument(id: reopened);
    });

    test('sheets added, renamed, moved and deleted survive a save', () async {
      final bytes = File(
        'rust/tests/fixtures/titan-sample.xlsx',
      ).readAsBytesSync();
      final id = await openDocument(bytes: bytes, format: TitanFormat.xlsx);
      final original = sheetList(id: id);
      expect(original.length, greaterThan(1));

      final added = sheetAdd(id: id, name: 'Extract');
      sheetSetCell(id: id, sheet: added, row: 0, column: 0, input: 'Added');
      sheetRename(id: id, sheet: 0, name: 'Renamed');
      sheetMove(id: id, from: 0, to: 1);

      final saved = (await encodeDocument(id: id)).bytes;
      final reopened = await openDocument(bytes: saved, format: TitanFormat.xlsx);
      final tabs = sheetList(id: reopened);
      expect(tabs.map((sheet) => sheet.name), [
        original[1].name,
        'Renamed',
        'Extract',
      ]);
      expect(
        sheetViewport(id: reopened, sheet: 2, top: 0, left: 0, bottom: 0, right: 0)
            .first
            .value,
        'Added',
      );

      sheetDelete(id: reopened, sheet: 2);
      final after = (await encodeDocument(id: reopened)).bytes;
      final again = await openDocument(bytes: after, format: TitanFormat.xlsx);
      expect(sheetList(id: again), hasLength(2));
      await closeDocument(id: id);
      await closeDocument(id: reopened);
      await closeDocument(id: again);
    });
  });

  test('the registry tracks open documents', () async {
    expect(openDocumentCount(), 0);
    final a = newDocument(format: TitanFormat.plainText);
    final b = newDocument(format: TitanFormat.docx);
    expect(openDocumentCount(), 2);

    await closeDocument(id: a);
    expect(openDocumentCount(), 1);
    await closeDocument(id: b);
    expect(openDocumentCount(), 0);
  });
}
