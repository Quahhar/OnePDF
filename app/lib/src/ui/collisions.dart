// What a paragraph that grew runs into.
//
// A PDF has no flow: a paragraph that grows by a line is drawn over whatever
// was below it, and nothing below moves to make room. Moving it for them would
// be a guess: the dots, rules and bullets drawn beside a paragraph are not
// text and would stay where they were, so the person is told instead, and can
// shorten it, set it smaller, or carry it somewhere with room.
//
// The same rule as the browser's `collisions.ts`, checked against the same
// cases in each.

import '../rust/api/pdf_canvas.dart' as pdf;

/// How much two boxes have to share, in points each way, to count as one
/// running into the other. A paragraph's box is its ink, so neighbouring lines
/// never share this much; a line set on top of another always does.
const double _meets = 2;

bool overlapping(pdf.TitanPdfCanvasBounds a, pdf.TitanPdfCanvasBounds b) {
  final across =
      _min(a.left + a.width, b.left + b.width) - _max(a.left, b.left);
  final down = _min(a.top + a.height, b.top + b.height) - _max(a.top, b.top);
  return across > _meets && down > _meets;
}

/// The paragraphs a paragraph that now reads [text] runs into, among [after],
/// that its box [before] the edit did not already overlap: an overlap the
/// page was designed with is not something the edit did.
List<pdf.TitanPdfTextBlock> collisions(
  pdf.TitanPdfCanvasBounds before,
  String text,
  List<pdf.TitanPdfTextBlock> after,
) {
  final edited = after.where((block) => block.text == text).firstOrNull;
  if (edited == null) return const [];
  return [
    for (final block in after)
      if (!identical(block, edited) &&
          overlapping(edited.bounds, block.bounds) &&
          !overlapping(before, block.bounds))
        block,
  ];
}

/// A paragraph's first words, to name it in a sentence.
String named(String text) {
  final words = text.replaceAll(RegExp(r'\s+'), ' ').trim();
  return '“${words.length > 32 ? '${words.substring(0, 30).trimRight()}…' : words}”';
}

double _min(double a, double b) => a < b ? a : b;
double _max(double a, double b) => a > b ? a : b;
