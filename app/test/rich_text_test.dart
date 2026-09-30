// Typing into a paragraph that is not all one style: what the formatting
// controls show, what typed text takes, and what the engine is told.
//
// The contract these guard is that formatting travels as *changes*. A
// paragraph opened and closed again sends nothing; a word made bold sends
// bold over that word and nothing else. Sending the whole paragraph's
// formatting back would hand the engine its own reading of the page: a size
// rounded to two places, a family it named but cannot resolve, as if a
// person had asked for it.

import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:one_pdf_editor/src/rust/api/pdf_canvas.dart' as pdf;
import 'package:one_pdf_editor/src/ui/rich_text.dart';
import 'package:one_pdf_editor/src/ui/text_toolbar.dart';

pdf.TitanPdfTextSpan span(
  int start,
  int end, {
  int weight = 400,
  bool italic = false,
  bool underline = false,
  bool strikethrough = false,
  double size = 12,
  String? family,
  double letterSpacing = 0,
  double rise = 0,
  double opacity = 1,
}) => pdf.TitanPdfTextSpan(
  start: start,
  end: end,
  fontFamily: family,
  fontWeight: weight,
  italic: italic,
  serif: false,
  monospace: false,
  fontSize: size,
  letterSpacing: letterSpacing,
  wordSpacing: 0,
  horizontalScale: 1,
  rise: rise,
  underline: underline,
  strikethrough: strikethrough,
  filled: true,
  outlineWidth: 0,
  opacity: opacity,
);

/// "Pay now please", with "now" bold and underlined.
pdf.TitanPdfTextBlock marked({List<pdf.TitanPdfTextSpan>? spans}) =>
    pdf.TitanPdfTextBlock(
      id: 1,
      pageIndex: 0,
      bounds: pdf.TitanPdfCanvasBounds(left: 0, top: 0, width: 100, height: 12),
      rotationDegrees: 0,
      frame: pdf.TitanPdfCanvasBounds(left: 0, top: 0, width: 100, height: 12),
      text: 'Pay now please',
      elementIds: Uint32List.fromList([1]),
      lines: const [],
      fontSize: 12,
      lineHeight: 14,
      alignment: pdf.TitanPdfTextAlignment.left,
      firstLineIndent: 0,
      listMarker: false,
      bold: false,
      italic: false,
      serif: false,
      monospace: false,
      fontFamily: 'Helvetica',
      fontWeight: 400,
      spans:
          spans ??
          [span(0, 4), span(4, 7, weight: 700, underline: true), span(7, 14)],
    );

RichTextController opened({List<pdf.TitanPdfTextSpan>? spans}) {
  final controller = RichTextController();
  controller.openOn(marked(spans: spans), (_) => const TextStyle());
  return controller;
}

/// The one change the engine is told about, when there is exactly one.
pdf.TitanPdfTextFormat only(RichTextController controller) {
  final formats = controller.formats();
  expect(formats, hasLength(1), reason: 'one change: $formats');
  return formats.single;
}

void main() {
  group('what the controls show', () {
    test('is read from the spans the page drew', () {
      final controller = opened();
      controller.selection = const TextSelection(
        baseOffset: 4,
        extentOffset: 7,
      );
      expect(controller.showsEverywhere(TextFormat.bold), isTrue);
      expect(controller.showsEverywhere(TextFormat.underline), isTrue);
      expect(controller.showsEverywhere(TextFormat.italic), isFalse);

      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 7,
      );
      expect(
        controller.showsEverywhere(TextFormat.bold),
        isFalse,
        reason: 'not every letter of the selection is bold',
      );
    });

    test('says nothing where the selection is not all one way', () {
      final controller = opened(
        spans: [span(0, 7, size: 12), span(7, 14, size: 20)],
      );
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 4,
      );
      expect(controller.uniform<double?>((style) => style.fontSize), 12);
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 14,
      );
      expect(
        controller.uniform<double?>((style) => style.fontSize),
        isNull,
        reason: 'two sizes: the control shows neither',
      );
    });
  });

  group('what the engine is told', () {
    test('is nothing at all when nothing was changed', () {
      final controller = opened();
      expect(controller.formats(), isEmpty);
      expect(controller.restyled, isFalse);
      expect(controller.layout.sent, isNull);
    });

    test('is only the stretch that changed', () {
      final controller = opened();
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 3,
      );
      controller.toggle(TextFormat.italic);
      expect(controller.showsEverywhere(TextFormat.italic), isTrue);
      expect(controller.restyled, isTrue);

      final change = only(controller);
      expect(change.start, 0);
      expect(change.end, 3);
      expect(change.italic, isTrue);
      expect(
        change.bold,
        isNull,
        reason: 'the weight was not asked about, so it is left alone',
      );
      expect(change.fontSize, isNull);
      expect(change.fontFamily, isNull);
    });

    test('keeps a bold word bold when it is switched off again', () {
      final controller = opened();
      controller.selection = const TextSelection(
        baseOffset: 4,
        extentOffset: 7,
      );
      controller.toggle(TextFormat.bold);
      expect(controller.showsEverywhere(TextFormat.bold), isFalse);
      expect(only(controller).bold, isFalse, reason: 'asked for, not implied');
    });

    test('carries a face, a size and a colour', () {
      final controller = opened();
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 3,
      );
      controller.apply(
        (_) =>
            const Formatting(fontFamily: 'Courier', color: Color(0xFFFF0000)),
      );
      controller.setSize(18);
      final change = only(controller);
      expect(change.fontFamily, 'Courier');
      expect(change.fontSize, 18);
      expect(change.color?.red, closeTo(1, 0.01));
      expect(change.color?.green, closeTo(0, 0.01));
    });

    test('is one run per stretch that was changed the same way', () {
      final controller = opened();
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 3,
      );
      controller.toggle(TextFormat.italic);
      controller.selection = const TextSelection(
        baseOffset: 8,
        extentOffset: 14,
      );
      controller.toggle(TextFormat.italic);
      final formats = controller.formats();
      expect(formats, hasLength(2));
      expect(formats.map((format) => format.start), [0, 8]);
      expect(formats.map((format) => format.end), [3, 14]);
    });
  });

  group('typing', () {
    test('keeps the formatting it lands in', () {
      final controller = opened();
      controller.selection = const TextSelection(
        baseOffset: 4,
        extentOffset: 7,
      );
      controller.toggle(TextFormat.italic);
      // Inside the word that was just made italic.
      controller.value = const TextEditingValue(
        text: 'Pay nooow please',
        selection: TextSelection.collapsed(offset: 7),
      );
      final change = only(controller);
      expect(change.italic, isTrue);
      expect(change.start, 4);
      expect(change.end, 9, reason: 'the whole word is still one run');
    });

    test('takes what was switched on with nothing selected', () {
      final controller = opened();
      controller.selection = const TextSelection.collapsed(offset: 14);
      controller.toggle(TextFormat.bold);
      expect(controller.showsEverywhere(TextFormat.bold), isTrue);
      controller.value = const TextEditingValue(
        text: 'Pay now please!',
        selection: TextSelection.collapsed(offset: 15),
      );
      final change = only(controller);
      expect(change.start, 14);
      expect(change.end, 15);
      expect(change.bold, isTrue, reason: 'the typed "!" is bold');
    });

    test('over a deleted word leaves the rest untouched', () {
      final controller = opened();
      controller.value = const TextEditingValue(
        text: 'Pay please',
        selection: TextSelection.collapsed(offset: 4),
      );
      expect(
        controller.formats(),
        isEmpty,
        reason: 'the text changed; how the rest is drawn did not',
      );
    });
  });

  group('the size control', () {
    test('steps every size of a mixed selection by the same ratio', () {
      final controller = opened(
        spans: [span(0, 7, size: 10), span(7, 14, size: 20)],
      );
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 14,
      );
      controller.scaleSize(1.5);
      final formats = controller.formats();
      expect(formats, hasLength(2));
      expect(formats[0].fontSize, closeTo(15, 0.01));
      expect(formats[1].fontSize, closeTo(30, 0.01));
    });

    test('never goes below a size that can be drawn', () {
      final controller = opened();
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 3,
      );
      for (var step = 0; step < 40; step++) {
        controller.scaleSize(0.5);
      }
      expect(only(controller).fontSize, greaterThanOrEqualTo(1));
    });
  });

  group('superscript', () {
    test('raises the text and sets it smaller', () {
      final controller = opened();
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 3,
      );
      controller.setBaseline(BaselinePlace.superscript);
      final change = only(controller);
      expect(change.rise, greaterThan(0));
      expect(change.fontSize, lessThan(12));
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 3,
      );
      expect(
        controller.uniform<BaselinePlace?>((style) => style.baseline),
        BaselinePlace.superscript,
      );
    });

    test('gives the size back when the text comes down again', () {
      final controller = opened();
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 3,
      );
      controller.setBaseline(BaselinePlace.superscript);
      controller.setBaseline(BaselinePlace.subscript);
      controller.setBaseline(BaselinePlace.normal);
      final change = only(controller);
      expect(change.rise, 0);
      expect(
        change.fontSize,
        closeTo(12, 0.05),
        reason: 'raising twice must not shrink it twice',
      );
    });
  });

  test('clearing formatting puts the selection back to the paragraph', () {
    final controller = opened();
    controller.selection = const TextSelection(baseOffset: 4, extentOffset: 7);
    controller.clearFormatting();
    final change = only(controller);
    expect(change.bold, isFalse);
    expect(change.underline, isFalse);
    expect(change.strikethrough, isFalse);
    expect(change.fontSize, 12);
    expect(change.fontFamily, 'Helvetica');
    expect(change.letterSpacing, 0);
    expect(change.horizontalScale, 1);
    expect(change.rise, 0);
    expect(change.opacity, 1);
    expect(change.outlineWidth, 0);
  });

  group('the paragraph', () {
    test('carries its alignment, pitch and indent when they are changed', () {
      final controller = opened();
      expect(controller.layout.sent, isNull);
      controller.setLayout(
        (layout) => layout.copyWith(
          alignment: pdf.TitanPdfTextAlignment.center,
          lineHeight: 18,
          firstLineIndent: 12,
        ),
      );
      expect(controller.restyled, isTrue);
      final sent = controller.layout.sent!;
      expect(sent.alignment, pdf.TitanPdfTextAlignment.center);
      expect(sent.lineHeight, 18);
      expect(sent.firstLineIndent, 12);
      expect(
        controller.formats(),
        isEmpty,
        reason: 'the paragraph changed, not how any of its text is drawn',
      );
    });
  });

  group('case', () {
    test('changes the selected text and nothing else', () {
      final controller = opened();
      controller.selection = const TextSelection(
        baseOffset: 4,
        extentOffset: 7,
      );
      controller.transformSelection((text) => text.toUpperCase());
      expect(controller.text, 'Pay NOW please');
      expect(
        controller.selection,
        const TextSelection(baseOffset: 4, extentOffset: 7),
        reason: 'so the next control still acts on the same word',
      );
    });

    test('capitalises each word and lowers the rest', () {
      expect(
        titleCase("the quick brown fox's day"),
        "The Quick Brown Fox's Day",
      );
      expect(titleCase('SHOUTING WORDS'), 'Shouting Words');
      expect(titleCase('a1 b2'), 'A1 B2');
    });
  });

  group('a control used with nothing selected', () {
    test('works from its own last value, not from the page’s', () {
      final controller = opened();
      controller.selection = const TextSelection.collapsed(offset: 3);
      controller.scaleSize(2);
      expect(controller.formattingNow.fontSize, closeTo(24, 0.01));
      controller.scaleSize(2);
      expect(
        controller.formattingNow.fontSize,
        closeTo(48, 0.01),
        reason: 'the second step is on top of the first',
      );
    });

    test('spends no undo step when nothing was typed into it', () {
      final controller = opened();
      controller.selection = const TextSelection.collapsed(offset: 3);
      controller.toggle(TextFormat.bold);
      expect(controller.showsEverywhere(TextFormat.bold), isTrue);
      expect(
        controller.restyled,
        isFalse,
        reason: 'nothing on the page is drawn any differently yet',
      );
      controller.value = const TextEditingValue(
        text: 'Payx now please',
        selection: TextSelection.collapsed(offset: 4),
      );
      expect(controller.restyled, isTrue);
    });

    test('is undone by switching it off again', () {
      final controller = opened();
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 3,
      );
      controller.toggle(TextFormat.italic);
      expect(controller.restyled, isTrue);
      controller.toggle(TextFormat.italic);
      expect(
        controller.formats().single.italic,
        isFalse,
        reason: 'asked for upright, which is a change worth sending',
      );
    });
  });

  group('text typed where the page has no run of its own', () {
    test('is shown as the run beside it, not as the paragraph', () {
      final controller = opened(
        spans: [span(0, 7), span(7, 14, size: 30, weight: 700)],
      );
      // Typed onto the end, past every span the page drew.
      controller.value = const TextEditingValue(
        text: 'Pay now pleaseX',
        selection: TextSelection.collapsed(offset: 15),
      );
      final here = controller.formattingNow;
      expect(here.fontSize, 30, reason: 'the word it was typed after');
      expect(here.bold, isTrue);
    });

    test('keeps formatting put on it', () {
      final controller = opened();
      controller.value = const TextEditingValue(
        text: 'Pay now pleaseX',
        selection: TextSelection.collapsed(offset: 15),
      );
      controller.selection = const TextSelection(
        baseOffset: 14,
        extentOffset: 15,
      );
      controller.toggle(TextFormat.italic);
      final change = only(controller);
      expect(change.start, 14);
      expect(change.end, 15);
      expect(change.italic, isTrue);
    });
  });

  // The canvas measures each of the page's own lines on a line of its own
  // by laying the paragraph's styling over a copy of its text with the
  // spaces the lines wrapped at made into line breaks. The copy must be drawn
  // exactly as the paragraph is, stretch for stretch.
  group('drawing a copy of the text', () {
    test("lays the paragraph's own styling over text of its length", () {
      final controller = RichTextController();
      controller.openOn(
        marked(),
        (span) => TextStyle(
          fontWeight: span.fontWeight >= 600
              ? FontWeight.w700
              : FontWeight.w400,
          letterSpacing: span.letterSpacing,
        ),
      );
      final copy = controller.spansOver('Pay\nnow please');
      expect(copy, isNotNull);
      final runs = copy!.children!.cast<TextSpan>();
      expect(runs.map((run) => run.text).join(), 'Pay\nnow please');
      final bold = runs.firstWhere((run) => run.text == 'now');
      expect(bold.style?.fontWeight, FontWeight.w700);
      expect(bold.style?.decoration, TextDecoration.underline);
    });

    test('says nothing of text another length', () {
      final controller = opened();
      expect(controller.spansOver('Pay now'), isNull);
      expect(controller.spansOver('Pay now please!'), isNull);
    });

    test('says nothing before a paragraph is opened', () {
      expect(RichTextController().spansOver(''), isNull);
    });
  });
}
