// The arithmetic behind touching text on a page: which paragraph a fingertip
// means, where the caret goes, how the view moves to keep it in sight, and
// what colour the paper under a paragraph is. All of it is pure Dart, so it
// runs on the host with no engine behind it.

import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:one_pdf_editor/src/rust/api/pdf_canvas.dart' as pdf;
import 'package:one_pdf_editor/src/ui/page_canvas.dart';

pdf.TitanPdfCanvasBounds box(
  double left,
  double top,
  double width,
  double height,
) => pdf.TitanPdfCanvasBounds(
  left: left,
  top: top,
  width: width,
  height: height,
);

pdf.TitanPdfTextBlock block({
  required int id,
  required pdf.TitanPdfCanvasBounds bounds,
  String text = 'text',
  List<pdf.TitanPdfTextBlockLine> lines = const [],
}) => pdf.TitanPdfTextBlock(
  id: id,
  pageIndex: 0,
  bounds: bounds,
  text: text,
  elementIds: Uint32List.fromList([id]),
  lines: lines,
  fontSize: 10,
  lineHeight: 12,
  alignment: pdf.TitanPdfTextAlignment.left,
  firstLineIndent: 0,
  listMarker: false,
  bold: false,
  italic: false,
  serif: false,
  monospace: false,
);

pdf.TitanPdfTextBlockLine line(String text, pdf.TitanPdfCanvasBounds bounds) =>
    pdf.TitanPdfTextBlockLine(
      bounds: bounds,
      baseline: bounds.top + 8,
      elementIds: Uint32List(0),
      text: text,
    );

void main() {
  group('the paragraph a touch means', () {
    final label = block(id: 1, bounds: box(20, 100, 60, 10));
    final value = block(id: 2, bounds: box(200, 100, 80, 10));
    final card = block(id: 3, bounds: box(10, 90, 300, 40));

    test('is the one under the finger', () {
      expect(blockNear([label, value], const Offset(40, 105), 4)?.id, 1);
      expect(blockNear([label, value], const Offset(250, 105), 4)?.id, 2);
    });

    test('is the smaller of two the finger is inside', () {
      expect(blockNear([card, label], const Offset(40, 105), 4)?.id, 1);
    });

    test('is the nearest one when the finger lands just outside', () {
      // Three points below a 10pt line: a miss by the old 2pt box, and exactly
      // what a fingertip on small type does.
      expect(blockNear([label, value], const Offset(40, 113), 4)?.id, 1);
    });

    test('is nothing when the finger is nowhere near text', () {
      expect(blockNear([label, value], const Offset(140, 105), 4), isNull);
    });
  });

  group('the caret', () {
    const style = TextStyle(fontSize: 10);
    // Two lines of one paragraph, each its own box, joined by a space.
    final paragraph = block(
      id: 1,
      bounds: box(0, 0, 100, 24),
      text: 'Hello world again and second line',
      lines: [
        line('Hello world again and', box(0, 0, 100, 12)),
        line('second line', box(0, 12, 50, 12)),
      ],
    );

    test('lands at the start of the line a touch at its left edge is on', () {
      expect(caretOffsetAt(paragraph, const Offset(-3, 18), style), 22);
      expect(caretOffsetAt(paragraph, const Offset(-3, 4), style), 0);
    });

    test('lands at the end of the line a touch past its right edge is on', () {
      expect(caretOffsetAt(paragraph, const Offset(90, 18), style), 33);
      expect(caretOffsetAt(paragraph, const Offset(120, 4), style), 21);
    });

    test('lands between the letters under the finger', () {
      // Halfway along "second line" is inside "second" or the space after it,
      // never on the first line and never past the end of the paragraph.
      final offset = caretOffsetAt(paragraph, const Offset(25, 18), style);
      expect(offset, inInclusiveRange(24, 29));
    });

    test('lands after a deliberate line break, not before it', () {
      // The engine joins lines broken on purpose — bank details, an address —
      // with a line break rather than a space. A touch at the start of the
      // second line is after that break.
      final details = block(
        id: 2,
        bounds: box(0, 0, 150, 24),
        text: 'Bank: Zenith Bank Plc\nAccount name: Northbridge',
        lines: [
          line('Bank: Zenith Bank Plc', box(0, 0, 90, 12)),
          line('Account name: Northbridge', box(0, 12, 150, 12)),
        ],
      );
      expect(caretOffsetAt(details, const Offset(-2, 18), style), 22);
      expect(
        caretOffsetAt(details, const Offset(200, 4), style),
        21,
        reason: 'past the end of the first line is before the break',
      );
    });

    test('goes on the line nearest a touch between lines', () {
      expect(
        caretOffsetAt(paragraph, const Offset(-1, 30), style),
        22,
        reason: 'below the paragraph is the last line',
      );
    });
  });

  group('the view', () {
    const viewport = Size(360, 300);
    const content = Size(360, 780);

    Offset translation(Matrix4 matrix) {
      final t = matrix.getTranslation();
      return Offset(t.x, t.y);
    }

    test('scrolls a target below the fold up into sight', () {
      final matrix = matrixShowing(
        target: const Rect.fromLTWH(20, 600, 100, 20),
        scale: 1,
        viewport: viewport,
        content: content,
        current: Matrix4.identity(),
      );
      final shown = MatrixUtils.transformRect(
        matrix,
        const Rect.fromLTWH(20, 600, 100, 20),
      );
      expect(shown.bottom, lessThanOrEqualTo(viewport.height - 24 + 1e-9));
      expect(shown.top, greaterThanOrEqualTo(0));
    });

    test('does not move when the target is already in sight', () {
      final matrix = matrixShowing(
        target: const Rect.fromLTWH(20, 100, 100, 20),
        scale: 1,
        viewport: viewport,
        content: content,
        current: Matrix4.identity(),
      );
      expect(translation(matrix), Offset.zero);
    });

    test('never scrolls past the end of the page', () {
      final matrix = matrixShowing(
        target: const Rect.fromLTWH(20, 770, 100, 30),
        scale: 1,
        viewport: viewport,
        content: content,
        current: Matrix4.identity(),
      );
      expect(
        translation(matrix).dy,
        closeTo(viewport.height - content.height, 1e-9),
      );
    });

    test('zooms in keeping the tapped spot under the finger', () {
      const target = Rect.fromLTWH(170, 120, 16, 10);
      final matrix = matrixShowing(
        target: target,
        scale: 2,
        viewport: viewport,
        content: content,
        current: Matrix4.identity(),
      );
      expect(matrix.getMaxScaleOnAxis(), 2);
      final before = target.center.dx;
      final after = MatrixUtils.transformPoint(matrix, target.center).dx;
      expect(after, closeTo(before, 1e-9));
    });
  });

  group('the zoom to type at', () {
    test('leaves type that is already legible alone', () {
      expect(
        readingScale(
          fontOnScreen: 14,
          widthOnScreen: 300,
          viewportWidth: 344,
          current: 1,
        ),
        1,
      );
    });

    test('keeps a paragraph that fits at a legible size inside the screen', () {
      // Small grey footer type on a phone: 10px, in a paragraph 270px wide.
      // At a comfortable 16px it would run off both edges of a 344px view;
      // zoomed only as far as the view is wide, it is still over 12px.
      final scale = readingScale(
        fontOnScreen: 9.9,
        widthOnScreen: 270,
        viewportWidth: 344,
        current: 1,
      );
      expect(270 * scale, closeTo(344, 1e-9));
      expect(9.9 * scale, greaterThanOrEqualTo(12));
    });

    test('fits a paragraph that is only a little too wide at legible size', () {
      // Found on the emulator: the receipt's footer, 284px wide, was zoomed to
      // exactly 12px and lost a couple of letters at each edge of the screen.
      // Whole lines at a fraction of a pixel smaller read better than that.
      final scale = readingScale(
        fontOnScreen: 9.9,
        widthOnScreen: 284,
        viewportWidth: 344,
        current: 1,
      );
      expect(284 * scale, closeTo(344, 1e-9));
      expect(9.9 * scale, greaterThanOrEqualTo(12 * 0.9));
    });

    test('keeps type legible when fitting would shrink it far', () {
      final scale = readingScale(
        fontOnScreen: 9.9,
        widthOnScreen: 400,
        viewportWidth: 344,
        current: 1,
      );
      expect(9.9 * scale, closeTo(12, 1e-9));
    });

    test('zooms a short label all the way to a comfortable size', () {
      final scale = readingScale(
        fontOnScreen: 9.9,
        widthOnScreen: 40,
        viewportWidth: 344,
        current: 1,
      );
      expect(9.9 * scale, closeTo(16, 1e-9));
    });

    test('never shrinks type below legible to fit a wide paragraph', () {
      // A4 body text on a phone: 6px type in a paragraph as wide as the page.
      final scale = readingScale(
        fontOnScreen: 6,
        widthOnScreen: 270,
        viewportWidth: 344,
        current: 1,
      );
      expect(6 * scale, closeTo(12, 1e-9));
    });

    test('never zooms out from where the reader already is', () {
      expect(
        readingScale(
          fontOnScreen: 5,
          widthOnScreen: 300,
          viewportWidth: 344,
          current: 2.3,
        ),
        greaterThanOrEqualTo(2.3),
      );
    });
  });

  group('the ink', () {
    /// A 60 x 30 image of [paper], with every other column of the box
    /// 10..50 x 10..20 stroked in [type].
    ByteData page(Color paper, Color type) {
      final data = ByteData(60 * 30 * 4);
      for (var y = 0; y < 30; y++) {
        for (var x = 0; x < 60; x++) {
          final stroke = x >= 10 && x < 50 && y >= 10 && y < 20 && x.isEven;
          final color = stroke ? type : paper;
          final index = (y * 60 + x) * 4;
          data
            ..setUint8(index, (color.r * 255).round())
            ..setUint8(index + 1, (color.g * 255).round())
            ..setUint8(index + 2, (color.b * 255).round())
            ..setUint8(index + 3, 255);
        }
      }
      return data;
    }

    const words = Rect.fromLTWH(10, 10, 40, 10);

    test('is the dark strokes on light paper', () {
      const paper = Color(0xFFE8E4DA);
      const navy = Color(0xFF232846);
      final ink = inkColor(page(paper, navy), 60, 30, words, paper);
      expect(ink?.toARGB32(), navy.toARGB32());
    });

    test('is the light strokes on a dark band', () {
      const band = Color(0xFF1F3A5F);
      const white = Color(0xFFFAFAFA);
      final ink = inkColor(page(band, white), 60, 30, words, band);
      expect(ink?.toARGB32(), white.toARGB32());
    });

    test('is nothing when nothing inside stands apart from the paper', () {
      const paper = Color(0xFFFFFFFF);
      final ink = inkColor(page(paper, paper), 60, 30, words, paper);
      expect(ink, isNull);
    });
  });

  group('the paper', () {
    ByteData image(int width, int height, Color fill) {
      final data = ByteData(width * height * 4);
      for (var index = 0; index < width * height; index++) {
        data
          ..setUint8(index * 4, (fill.r * 255).round())
          ..setUint8(index * 4 + 1, (fill.g * 255).round())
          ..setUint8(index * 4 + 2, (fill.b * 255).round())
          ..setUint8(index * 4 + 3, 255);
      }
      return data;
    }

    test('is the colour around a paragraph, not the text crossing it', () {
      const grey = Color(0xFFEEEEEE);
      final pixels = image(40, 40, grey);
      // A black letter from a neighbour sitting on the border.
      final corner = (10 * 40 + 10) * 4;
      pixels
        ..setUint8(corner, 0)
        ..setUint8(corner + 1, 0)
        ..setUint8(corner + 2, 0);
      final color = paperColor(
        pixels,
        40,
        40,
        const Rect.fromLTWH(10, 10, 20, 20),
      );
      expect(color?.toARGB32(), grey.toARGB32());
    });

    test('is white where nothing was painted', () {
      final pixels = ByteData(20 * 20 * 4);
      final color = paperColor(
        pixels,
        20,
        20,
        const Rect.fromLTWH(2, 2, 10, 10),
      );
      expect(color?.toARGB32(), 0xFFFFFFFF);
    });
  });

  group('inkReach', () {
    // White paper 40 by 20 pixels, with black "letters" in rows 5 to 14.
    ByteData page(List<(int, int)> letters) {
      const width = 40;
      const height = 20;
      final pixels = ByteData(width * height * 4);
      for (var index = 0; index < width * height; index++) {
        for (var channel = 0; channel < 4; channel++) {
          pixels.setUint8(index * 4 + channel, 255);
        }
      }
      for (final (left, right) in letters) {
        for (var y = 5; y < 15; y++) {
          for (var x = left; x < right; x++) {
            final index = (y * width + x) * 4;
            pixels.setUint8(index, 0);
            pixels.setUint8(index + 1, 0);
            pixels.setUint8(index + 2, 0);
          }
        }
      }
      return pixels;
    }

    test('reaches the end of a letter the box cut, not the next one', () {
      // A letter from 10 to 22 the box stops inside at 18; the next letter
      // starts at 24, past two clean columns.
      final grown = inkReach(
        page([(10, 22), (24, 30)]),
        40,
        20,
        const Rect.fromLTRB(10, 5, 18, 15),
        Colors.white,
        reachAcross: 20,
        reachDown: 5,
      );
      expect(grown, const Rect.fromLTRB(10, 5, 22, 15));
    });

    test('never reaches further than it is allowed', () {
      final grown = inkReach(
        page([(0, 40)]),
        40,
        20,
        const Rect.fromLTRB(10, 5, 18, 15),
        Colors.white,
        reachAcross: 4,
        reachDown: 5,
      );
      expect(grown.left, greaterThanOrEqualTo(6));
      expect(grown.right, lessThanOrEqualTo(22));
    });
  });
}
