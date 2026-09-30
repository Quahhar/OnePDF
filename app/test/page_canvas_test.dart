// The arithmetic behind touching text on a page: which paragraph a fingertip
// means, where the caret goes, how the view moves to keep it in sight, and
// what colour the paper under a paragraph is. All of it is pure Dart, so it
// runs on the host with no engine behind it.

import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:one_pdf_editor/src/rust/api/pdf_canvas.dart' as pdf;
import 'package:one_pdf_editor/src/ui/page_canvas.dart';
import 'package:one_pdf_editor/src/ui/tools.dart';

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
  List<pdf.TitanPdfTextSpan> spans = const [],
  int fontWeight = 400,
}) => pdf.TitanPdfTextBlock(
  id: id,
  pageIndex: 0,
  bounds: bounds,
  rotationDegrees: 0,
  frame: bounds,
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
  fontWeight: fontWeight,
  spans: spans,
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
      // The engine joins lines broken on purpose: bank details, an address,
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

  group('where a carried paragraph lands', () {
    const page = Size(600, 800);

    DropPlace dropped(
      Rect frame,
      Offset delta, {
      List<Rect> others = const [],
      double tolerance = 4,
    }) => dropPlace(
      frame: frame,
      delta: delta,
      others: others,
      page: page,
      tolerance: tolerance,
    );

    test('lands where the finger left it when nothing is near', () {
      final place = dropped(
        const Rect.fromLTWH(100, 100, 200, 40),
        const Offset(37, -23),
      );
      expect(place.frame, const Rect.fromLTWH(137, 77, 200, 40));
      expect(place.delta, const Offset(37, -23));
      expect(place.verticalGuide, isNull);
      expect(place.horizontalGuide, isNull);
    });

    test('lines its left edge up with another paragraph it comes near', () {
      final place = dropped(
        const Rect.fromLTWH(100, 400, 200, 40),
        const Offset(-27, 0),
        others: [const Rect.fromLTWH(70, 60, 300, 20)],
      );
      expect(place.frame.left, 70);
      expect(place.verticalGuide, 70);
    });

    test('leaves a paragraph alone when nothing is within reach', () {
      final place = dropped(
        const Rect.fromLTWH(100, 400, 200, 40),
        const Offset(-25, 0),
        others: [const Rect.fromLTWH(70, 60, 300, 20)],
      );
      expect(place.frame.left, 75);
      expect(place.verticalGuide, isNull);
    });

    test('takes the nearest of two lines within reach', () {
      final place = dropped(
        const Rect.fromLTWH(100, 400, 200, 40),
        const Offset(-2, 0),
        others: [
          const Rect.fromLTWH(96, 60, 300, 20),
          const Rect.fromLTWH(99, 90, 300, 20),
        ],
      );
      expect(place.frame.left, 99);
      expect(place.verticalGuide, 99);
    });

    test('lines a right edge up with another right edge', () {
      final place = dropped(
        const Rect.fromLTWH(100, 400, 200, 40),
        const Offset(3, 0),
        others: [const Rect.fromLTWH(60, 60, 245, 20)],
      );
      expect(place.frame.right, 305);
      expect(place.verticalGuide, 305);
    });

    test('lines centres up with each other', () {
      final place = dropped(
        const Rect.fromLTWH(100, 400, 200, 40),
        const Offset(50, 0),
        others: [const Rect.fromLTWH(200, 60, 100, 20)],
      );
      expect(place.frame.center.dx, 250);
      expect(place.verticalGuide, 250);
    });

    test('lines up with the middle of the page', () {
      final place = dropped(
        const Rect.fromLTWH(100, 400, 200, 40),
        const Offset(98, 0),
      );
      expect(place.frame.center.dx, 300);
      expect(place.verticalGuide, 300);
    });

    test('lines rows up as well as columns, each on its own', () {
      final place = dropped(
        const Rect.fromLTWH(100, 400, 200, 40),
        const Offset(60, -38),
        others: [const Rect.fromLTWH(20, 360, 40, 20)],
      );
      expect(place.frame.top, 360);
      expect(place.horizontalGuide, 360);
      expect(place.frame.left, 160);
      expect(place.verticalGuide, isNull);
    });

    test('keeps a paragraph dragged off the top on the page', () {
      final place = dropped(
        const Rect.fromLTWH(100, 30, 200, 40),
        const Offset(0, -90),
      );
      expect(place.frame.top, 0);
      expect(place.delta, const Offset(0, -30));
    });

    test('keeps one dragged off the right on the page', () {
      final place = dropped(
        const Rect.fromLTWH(380, 100, 200, 40),
        const Offset(300, 0),
      );
      expect(place.frame.right, 600);
      expect(place.frame.width, 200);
    });

    test('draws no guide for an edge the page pushed back', () {
      // A neighbour hanging off the foot of the page would have taken the
      // paragraph with it; the page keeps it, so it is not on that line.
      final place = dropped(
        const Rect.fromLTWH(100, 760, 180, 40),
        const Offset(0, 4),
        others: [const Rect.fromLTWH(0, 795, 10, 10)],
      );
      expect(place.frame.top, 760);
      expect(place.delta, Offset.zero);
      expect(place.horizontalGuide, isNull);
    });

    test('a paragraph wider than the page keeps its own left edge', () {
      final place = dropped(
        const Rect.fromLTWH(-20, 100, 700, 40),
        const Offset(5, 0),
      );
      expect(place.frame.left, -15);
    });
  });

  group('the page under a finger at the edge', () {
    test('stands still under a finger in the middle', () {
      expect(edgePush(400, 800, 64, 14), 0);
    });

    test('slides down at its fastest under a finger at the very top', () {
      expect(edgePush(0, 800, 64, 14), 14);
    });

    test('slides up under a finger at the bottom', () {
      expect(edgePush(800, 800, 64, 14), -14);
    });

    test('slides slower the further from the edge the finger is', () {
      expect(edgePush(32, 800, 64, 14), 7);
      expect(edgePush(800 - 32, 800, 64, 14), -7);
    });

    test('stands still for a finger just inside the band', () {
      expect(edgePush(64, 800, 64, 14), 0);
    });

    test('never scrolls a view with no room for two bands', () {
      expect(edgePush(4, 120, 64, 14), 0);
    });

    test('goes no faster than its fastest for a finger past the edge', () {
      expect(edgePush(-40, 800, 64, 14), 14);
      expect(edgePush(900, 800, 64, 14), -14);
    });
  });

  group("lengthening a paragraph's frame by its side handles", () {
    (Rect, double?) stretch(
      Rect frame,
      bool leftEdge,
      double dx, {
      List<Rect> others = const [],
      double tolerance = 4,
    }) => stretchFrame(
      frame: frame,
      leftEdge: leftEdge,
      dx: dx,
      others: others,
      pageWidth: 600,
      tolerance: tolerance,
    );

    test('moves only the left edge, keeping the right where it was', () {
      final (frame, _) = stretch(
        const Rect.fromLTWH(100, 100, 200, 40),
        true,
        -30,
      );
      expect(frame, const Rect.fromLTRB(70, 100, 300, 140));
    });

    test('moves only the right edge, keeping the left where it was', () {
      final (frame, _) = stretch(
        const Rect.fromLTWH(100, 100, 200, 40),
        false,
        50,
      );
      expect(frame, const Rect.fromLTRB(100, 100, 350, 140));
    });

    test('shortens the frame when the handle is dragged inwards', () {
      final (frame, _) = stretch(
        const Rect.fromLTWH(100, 100, 200, 40),
        false,
        -60,
      );
      expect(frame.width, 140);
    });

    test('never lets a frame become narrower than a frame can be', () {
      final (frame, _) = stretch(
        const Rect.fromLTWH(100, 100, 200, 40),
        false,
        -400,
      );
      expect(frame.width, 24);
      expect(frame.left, 100);
    });

    test('never lets the left edge pass the right one', () {
      final (frame, _) = stretch(
        const Rect.fromLTWH(100, 100, 200, 40),
        true,
        400,
      );
      expect(frame.left, 276);
      expect(frame.width, 24);
    });

    test('keeps the frame on the page', () {
      final (frame, _) = stretch(
        const Rect.fromLTWH(100, 100, 200, 40),
        true,
        -200,
      );
      expect(frame.left, 0);
      expect(frame.width, 300);
    });

    test("lines the edge up with another paragraph's edge", () {
      final (frame, guide) = stretch(
        const Rect.fromLTWH(100, 100, 200, 40),
        true,
        -28,
        others: [const Rect.fromLTWH(70, 400, 300, 20)],
      );
      expect(frame.left, 70);
      expect(guide, 70);
    });

    test('leaves the edge alone when nothing is within reach', () {
      final (frame, guide) = stretch(
        const Rect.fromLTWH(100, 100, 200, 40),
        true,
        -25,
        others: [const Rect.fromLTWH(70, 400, 300, 20)],
      );
      expect(frame.left, 75);
      expect(guide, isNull);
    });

    test('lines up with the middle of the page', () {
      final (frame, guide) = stretch(
        const Rect.fromLTWH(100, 100, 150, 40),
        false,
        52,
      );
      expect(frame.right, 300);
      expect(guide, 300);
    });

    test('draws no guide for an edge the page pushed back', () {
      final (frame, guide) = stretch(
        const Rect.fromLTWH(100, 100, 200, 40),
        true,
        -102,
        others: [const Rect.fromLTWH(-3, 400, 10, 10)],
      );
      expect(frame.left, 0);
      expect(guide, isNull);
    });
  });

  group('the grip that moves a paragraph', () {
    test('sits on the middle of the top of its frame', () {
      expect(
        moveGrip(const Rect.fromLTWH(100, 200, 80, 40)),
        const Offset(140, 200),
      );
    });
  });

  group('the text a drag marks', () {
    // Two paragraphs, three lines each, 100 wide at 20, 40 and 60.
    final page = [
      block(
        id: 1,
        bounds: box(20, 100, 100, 36),
        lines: [
          line('one', box(20, 100, 100, 12)),
          line('two', box(20, 112, 100, 12)),
          line('three', box(20, 124, 100, 12)),
        ],
      ),
      block(
        id: 2,
        bounds: box(20, 200, 100, 24),
        lines: [
          line('four', box(20, 200, 100, 12)),
          line('five', box(20, 212, 100, 12)),
        ],
      ),
    ];

    test('marks only the stretch dragged along one line', () {
      final regions = markupRegions(
        page,
        const Offset(40, 106),
        const Offset(80, 106),
      );
      expect(regions, [const Rect.fromLTRB(40, 100, 80, 112)]);
    });

    test('marks the same stretch dragged backwards', () {
      expect(
        markupRegions(page, const Offset(80, 106), const Offset(40, 106)),
        markupRegions(page, const Offset(40, 106), const Offset(80, 106)),
      );
    });

    test('runs to the end of the first line and the start of the last', () {
      final regions = markupRegions(
        page,
        const Offset(60, 106),
        const Offset(45, 128),
      );
      expect(regions, [
        const Rect.fromLTRB(60, 100, 120, 112),
        const Rect.fromLTRB(20, 112, 120, 124),
        const Rect.fromLTRB(20, 124, 45, 136),
      ]);
    });

    test('crosses from one paragraph into the next', () {
      final regions = markupRegions(
        page,
        const Offset(70, 130),
        const Offset(60, 206),
      );
      expect(regions, [
        const Rect.fromLTRB(70, 124, 120, 136),
        const Rect.fromLTRB(20, 200, 60, 212),
      ]);
    });

    test('marks every line between, whole', () {
      final regions = markupRegions(
        page,
        const Offset(20, 102),
        const Offset(120, 214),
      );
      expect(regions.length, 5);
      expect(regions.first, const Rect.fromLTRB(20, 100, 120, 112));
      expect(regions.last, const Rect.fromLTRB(20, 212, 120, 224));
    });

    test('marks nothing when a drag stays inside one gap', () {
      expect(
        markupRegions(page, const Offset(40, 150), const Offset(80, 152)),
        isEmpty,
      );
    });

    test('marks nothing on a page with no text', () {
      expect(
        markupRegions(const [], const Offset(0, 0), const Offset(50, 50)),
        isEmpty,
      );
    });

    test('drops a line the drag only grazes the edge of', () {
      // Ends exactly on the left edge of the last line: nothing of it is in.
      final regions = markupRegions(
        page,
        const Offset(60, 106),
        const Offset(20, 128),
      );
      expect(regions.length, 2);
      expect(regions.last, const Rect.fromLTRB(20, 112, 120, 124));
    });
  });

  group('the lines on a page', () {
    test('come back top to bottom, and left to right within a row', () {
      final rows = textLines([
        block(
          id: 1,
          bounds: box(0, 0, 200, 40),
          lines: [
            line('right', box(120, 20, 60, 12)),
            line('left', box(20, 21, 60, 12)),
            line('above', box(20, 0, 60, 12)),
          ],
        ),
      ]);
      expect(rows.map((rect) => rect.left).toList(), [20, 20, 120]);
      expect(rows.first.top, 0);
    });
  });

  group('columns', () {
    // A sidebar at x 20-120 and a main column at x 240-560, as a CV is set.
    final twoColumns = [
      block(
        id: 1,
        bounds: box(20, 100, 100, 24),
        lines: [
          line('side one', box(20, 100, 100, 12)),
          line('side two', box(20, 112, 100, 12)),
        ],
      ),
      block(
        id: 2,
        bounds: box(240, 90, 320, 36),
        lines: [
          line('main one', box(240, 90, 320, 12)),
          line('main two', box(240, 102, 320, 12)),
          line('main three', box(240, 114, 320, 12)),
        ],
      ),
    ];

    test('are found where the page leaves a gutter', () {
      final columns = textColumns(twoColumns);
      expect(columns.length, 2);
      expect(columns[0].length, 2);
      expect(columns[1].length, 3);
      expect(columns[0].first.left, 20);
      expect(columns[1].first.left, 240);
    });

    test('are read down one and then down the next', () {
      expect(textLines(twoColumns).map((rect) => rect.top).toList(), [
        100,
        112,
        90,
        102,
        114,
      ]);
    });

    test('keep a drag down one column out of the other', () {
      // Down the main column, past the rows the sidebar occupies.
      final regions = markupRegions(
        twoColumns,
        const Offset(300, 95),
        const Offset(400, 118),
      );
      expect(regions.length, 3);
      for (final region in regions) {
        expect(region.left, greaterThanOrEqualTo(240));
      }
    });

    test(
      'let a drag from one column into the next take the rest of the first',
      () {
        final regions = markupRegions(
          twoColumns,
          const Offset(60, 105),
          const Offset(400, 106),
        );
        // The rest of the sidebar, then the start of the main column.
        expect(regions.first, const Rect.fromLTRB(60, 100, 120, 112));
        expect(regions.last.left, 240);
        expect(regions.length, 4);
      },
    );

    test('become one column when a line spans the gutter', () {
      final withBanner = [
        ...twoColumns,
        block(
          id: 3,
          bounds: box(20, 60, 540, 12),
          lines: [line('a heading right across', box(20, 60, 540, 12))],
        ),
      ];
      expect(textColumns(withBanner).length, 1);
    });

    test('a page of one column is one column', () {
      expect(
        textColumns([
          block(
            id: 1,
            bounds: box(20, 100, 100, 24),
            lines: [line('a', box(20, 100, 100, 12))],
          ),
        ]).length,
        1,
      );
    });
  });

  group('a picture dropped into a box someone dragged', () {
    // The engine puts an image in exactly the bounds it is given, so the box
    // a finger drew decided the shape of every photograph that went into it.
    test('keeps its own proportions inside a box that is too tall', () {
      // 3:2 into a 100×200 box: the width is the limit.
      final fitted = fitWithin(const Rect.fromLTWH(0, 0, 100, 200), 1.5);
      expect(fitted.width, 100);
      expect(fitted.height, closeTo(100 / 1.5, 0.0001));
    });

    test('keeps its own proportions inside a box that is too wide', () {
      // 3:2 into a 400×100 box: the height is the limit.
      final fitted = fitWithin(const Rect.fromLTWH(0, 0, 400, 100), 1.5);
      expect(fitted.height, 100);
      expect(fitted.width, closeTo(150, 0.0001));
    });

    test('sits in the middle of the box that was drawn', () {
      final box = const Rect.fromLTWH(40, 60, 200, 200);
      final fitted = fitWithin(box, 2);
      expect(fitted.center, box.center);
      // Never larger than what was drawn, either way.
      expect(fitted.width, lessThanOrEqualTo(box.width));
      expect(fitted.height, lessThanOrEqualTo(box.height));
    });

    test('fills a box already of its shape', () {
      final box = const Rect.fromLTWH(10, 10, 300, 150);
      expect(fitWithin(box, 2), box);
    });

    test('leaves a box alone when the shape makes no sense', () {
      final box = const Rect.fromLTWH(0, 0, 100, 50);
      // A picture the device could not measure, or one with no pixels: the
      // box as drawn is handed to the engine, which refuses the bytes itself.
      expect(fitWithin(box, 0), box);
      expect(fitWithin(box, double.nan), box);
      expect(fitWithin(box, double.infinity), box);
      expect(fitWithin(Rect.zero, 1.5), Rect.zero);
    });
  });

  group('a drag worth acting on', () {
    // A flat line is the commonest line anyone draws, and its box is no
    // points tall. Measured as a box it failed the "big enough" test and the
    // touch did nothing at all: silently, which reads as a broken app.
    test('a flat line is a line, not a box of no height', () {
      const flat = DragBox(from: Offset(10, 50), to: Offset(90, 50));
      expect(flat.rect.height, 0);
      expect(worthDrawing(Tool.line, flat), isTrue);
      expect(worthDrawing(Tool.arrow, flat), isTrue);
      // The same drag as a rectangle really is nothing: a box of no height
      // has no inside.
      expect(worthDrawing(Tool.rectangle, flat), isFalse);
    });

    test('an upright line counts too', () {
      const upright = DragBox(from: Offset(50, 10), to: Offset(50, 90));
      expect(upright.rect.width, 0);
      expect(worthDrawing(Tool.line, upright), isTrue);
    });

    test('a tap that slipped is not a drag', () {
      const twitch = DragBox(from: Offset(20, 20), to: Offset(21, 21));
      for (final tool in Tool.values.where((tool) => tool.isDragged)) {
        expect(worthDrawing(tool, twitch), isFalse, reason: tool.label);
      }
    });

    test('a box tool needs a box either way round', () {
      // Dragged up and to the left: the rectangle between the ends is what
      // counts, and it is never negative.
      const upLeft = DragBox(from: Offset(120, 140), to: Offset(40, 60));
      expect(worthDrawing(Tool.image, upLeft), isTrue);
      expect(worthDrawing(Tool.redact, upLeft), isTrue);
    });
  });
}
