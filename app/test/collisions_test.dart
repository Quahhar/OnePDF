// What a paragraph that grew runs into. The same cases as the browser's
// `tests/unit/collisions.test.ts`, so the two apps say the same thing.

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:one_pdf_editor/src/rust/api/pdf_canvas.dart' as pdf;
import 'package:one_pdf_editor/src/ui/collisions.dart';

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

pdf.TitanPdfTextBlock paragraph(String text, pdf.TitanPdfCanvasBounds bounds) =>
    pdf.TitanPdfTextBlock(
      id: 1,
      pageIndex: 0,
      bounds: bounds,
      rotationDegrees: 0,
      frame: bounds,
      text: text,
      elementIds: Uint32List(0),
      lines: const [],
      fontSize: 10,
      lineHeight: 12,
      alignment: pdf.TitanPdfTextAlignment.left,
      firstLineIndent: 0,
      listMarker: false,
      bold: false,
      italic: false,
      serif: false,
      monospace: false,
      fontWeight: 400,
      spans: const [],
    );

void main() {
  // The CV this was found on: a six-line paragraph gains a seventh and draws
  // it over the heading below.
  final heading = paragraph('Flutter Experience', box(261.5, 418.4, 97.2, 10));
  final date = paragraph('2022 - 2024', box(526.9, 417, 50.1, 9));
  final before = box(274.9, 331.3, 295.1, 78);

  test('names what the new last line was drawn over', () {
    final grown = paragraph(
      'Developed pure backend logic, and more',
      box(274.9, 331.3, 295.1, 92),
    );
    final hit = collisions(before, grown.text, [heading, grown, date]);
    expect(hit.map((block) => block.text), [
      'Flutter Experience',
      '2022 - 2024',
    ]);
  });

  test('says nothing when the paragraph still fits', () {
    final shorter = paragraph(
      'Developed pure backend',
      box(274.9, 331.3, 295.1, 64),
    );
    expect(collisions(before, shorter.text, [heading, shorter, date]), isEmpty);
  });

  test('leaves alone an overlap the page was designed with', () {
    final label = paragraph('Label', box(280, 350, 60, 10));
    final grown = paragraph(
      'Developed pure backend logic, and more',
      box(274.9, 331.3, 295.1, 78),
    );
    expect(collisions(before, grown.text, [label, grown]), isEmpty);
  });

  test('says nothing when the paragraph cannot be found again', () {
    expect(collisions(before, 'something else', [heading, date]), isEmpty);
  });

  test('does not count lines that only touch', () {
    expect(overlapping(box(0, 0, 100, 10), box(0, 10, 100, 10)), isFalse);
    expect(overlapping(box(0, 0, 100, 10), box(0, 9, 100, 10)), isFalse);
    expect(overlapping(box(0, 0, 100, 10), box(0, 5, 100, 10)), isTrue);
  });

  test('names a paragraph by its first words', () {
    expect(named('Mr Ogunlana'), '“Mr Ogunlana”');
    expect(
      named('Developed pure backend logic using Python and used libraries'),
      '“Developed pure backend logic u…”',
    );
  });
}
