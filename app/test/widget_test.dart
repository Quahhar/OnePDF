// Host-side tests: `flutter test` runs on the host and never loads the native
// library, so anything that calls into Rust belongs in integration_test
// instead. What is left is the part of the app that is pure Dart: the
// arithmetic of what is for sale, what is reachable, and what the screens say
// when there is no engine behind them.

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:one_pdf_editor/src/pro.dart';
import 'package:one_pdf_editor/src/rust/api/pdf_canvas.dart';
import 'package:one_pdf_editor/src/ui/common.dart';
import 'package:one_pdf_editor/src/ui/home_screen.dart';
import 'package:one_pdf_editor/src/ui/paywall.dart';
import 'package:one_pdf_editor/src/ui/tools.dart';

void main() {
  testWidgets('the home screen offers every way in', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: HomeScreen()));

    expect(find.text('Open a PDF'), findsOneWidget);
    expect(find.text('Start a blank document'), findsOneWidget);
    expect(find.text('Build one from images'), findsOneWidget);
    expect(find.text('Build one from text or Markdown'), findsOneWidget);
  });

  group('the tools', () {
    test('every one of them is in exactly one group', () {
      // A tool added to this enum without a way to arm it is a tool nobody
      // can reach, which is how eighteen of them came to sit in front of a
      // text editor that could not edit text. Two things stop that now: the
      // tool row is built from `ToolGroup`, and `ToolGroup.check` proves every
      // tool is in exactly one group.
      final grouping = ToolGroup.check();
      expect(
        grouping.missing,
        isEmpty,
        reason: 'no group arms these, so nothing can reach them',
      );
      expect(
        grouping.duplicated,
        isEmpty,
        reason: 'two groups arm these, so the rail contradicts itself',
      );
      expect(Tool.values.length, 18);
    });

    test('have names nothing else in the toolbar shares', () {
      // The tool row and the group row sit together. A tool called 'Draw'
      // inside a group called 'Draw' gives two controls one name: a person
      // cannot tell which the label means, and a screen reader reads them
      // identically.
      final labels = [
        for (final tool in Tool.values) tool.label,
        for (final group in ToolGroup.values) group.label,
      ];
      final duplicated = [
        for (final label in labels)
          if (labels.where((other) => other == label).length > 1) label,
      ];
      expect(duplicated, isEmpty);
    });

    test('every tool says how it is used', () {
      // The canvas dispatches on the gesture, not on the tool, so a gesture
      // nothing handles would be a tool that does nothing.
      for (final tool in Tool.values) {
        expect(ToolGesture.values, contains(tool.gesture), reason: tool.label);
      }
      expect(Tool.select.gesture, ToolGesture.select);
      expect(Tool.text.gesture, ToolGesture.rectangle);
      expect(Tool.note.gesture, ToolGesture.tap);
      expect(Tool.ink.gesture, ToolGesture.freehand);
      expect(Tool.highlight.gesture, ToolGesture.markup);
    });

    test('a tool boxes, marks or draws, and never two of those', () {
      for (final tool in Tool.values) {
        final ways = <bool>[
          tool.isDragged,
          tool.markup != null,
          tool.gesture == ToolGesture.freehand,
          tool.gesture == ToolGesture.tap,
          tool == Tool.select,
        ].where((used) => used).length;
        expect(ways, 1, reason: '${tool.label} is used $ways ways');
      }
    });

    test('a line and an arrow are drawn as a direction, not as a box', () {
      // A box sorts its corners, so a tool given one cannot know which end the
      // finger finished on, which is why every arrow the app drew pointed
      // south-east. These two are the only tools that need the difference.
      final directed = Tool.values.where((tool) => tool.isSegment).toList();
      expect(directed, [Tool.line, Tool.arrow]);
      for (final tool in directed) {
        expect(tool.gesture, ToolGesture.segment);
        expect(tool.isDragged, isTrue, reason: '${tool.label} needs a drag');
      }
      expect(Tool.rectangle.isSegment, isFalse);
      expect(Tool.image.isSegment, isFalse);
    });

    test('a drag carries both its ends, whichever way it went', () {
      const upLeft = DragBox(from: Offset(80, 90), to: Offset(20, 30));
      // The ends are kept as they were given: the engine draws the arrowhead
      // at `to`, so this is what makes an arrow point north-west.
      expect(upLeft.start.x, 80);
      expect(upLeft.start.y, 90);
      expect(upLeft.end.x, 20);
      expect(upLeft.end.y, 30);
      // The rectangle between them is still sorted, for the tools that fill
      // one, and the bounds handed to the engine are never negative.
      expect(upLeft.rect, const Rect.fromLTRB(20, 30, 80, 90));
      expect(upLeft.bounds.width, 60);
      expect(upLeft.bounds.height, 60);

      // A flat line has a box of no height but a length of sixty. Measuring it
      // by the box is what silently threw away every horizontal line.
      const flat = DragBox(from: Offset(10, 50), to: Offset(70, 50));
      expect(flat.rect.height, 0);
      expect(flat.length, 60);
    });

    test('a highlighter is yellow and a pen is red, and both can change', () {
      // The colours the tools start out in. Everything else follows whatever
      // was last chosen, which is what the colour row sets: it used to set a
      // colour that highlighting then ignored entirely.
      expect(Tool.highlight.defaultColor, isNotNull);
      expect(Tool.underline.defaultColor, Tool.strikeOut.defaultColor);
      expect(Tool.highlight.defaultColor, isNot(Tool.underline.defaultColor));
      for (final tool in [Tool.ink, Tool.rectangle, Tool.arrow, Tool.line]) {
        expect(tool.defaultColor, isNull, reason: tool.label);
      }
      // A highlighter lets the words through; every other mark is solid.
      expect(Tool.highlight.markOpacity, lessThan(1));
      for (final tool in Tool.values.where((t) => t != Tool.highlight)) {
        expect(tool.markOpacity, 1, reason: tool.label);
      }
    });

    test('exactly the four shapes name the shape they draw', () {
      final shaping = Tool.values.where((tool) => tool.shape != null).toList();
      expect(shaping, [Tool.rectangle, Tool.ellipse, Tool.line, Tool.arrow]);
    });

    test('exactly the four marks name the mark they make', () {
      final marking = Tool.values.where((tool) => tool.markup != null).toList();
      expect(marking, [
        Tool.highlight,
        Tool.underline,
        Tool.strikeOut,
        Tool.squiggly,
      ]);
      expect(Tool.highlight.markup, TitanPdfMarkupKind.highlight);
      expect(Tool.underline.markup, TitanPdfMarkupKind.underline);
      expect(Tool.strikeOut.markup, TitanPdfMarkupKind.strikeOut);
      expect(Tool.squiggly.markup, TitanPdfMarkupKind.squiggly);
      // A drag across words is not a drag of a box: they cannot both be armed.
      for (final tool in marking) {
        expect(tool.isDragged, isFalse);
      }
    });

    test('a tool whose contents are picked later says so', () {
      // These draw a frame and then ask what goes in it, so the frame is all
      // there is to preview, which is what the label on it is for.
      for (final tool in [
        Tool.text,
        Tool.textBox,
        Tool.stamp,
        Tool.image,
        Tool.link,
      ]) {
        expect(tool.isPlaceholder, isTrue, reason: tool.label);
        expect(tool.isDragged, isTrue, reason: tool.label);
      }
      // A shape is not one: it is drawn as itself while the finger moves.
      for (final tool in [
        Tool.rectangle,
        Tool.ellipse,
        Tool.line,
        Tool.arrow,
        Tool.redact,
      ]) {
        expect(tool.isPlaceholder, isFalse, reason: tool.label);
      }
    });
  });

  group('pro features', () {
    test('are all available when the build sells nothing', () {
      // Billing.init is never called here, so nothing is configured, which is
      // exactly the state a build with no RevenueCat key ships in. It must be
      // a complete editor rather than a locked one.
      expect(Pro.selling, isFalse);
      for (final feature in ProFeature.values) {
        expect(Pro.allows(feature), isTrue, reason: feature.title);
      }
      expect(Pro.locked(ProFeature.redact), isFalse);
    });

    testWidgets('are every one of them named on the paywall', (tester) async {
      await tester.pumpWidget(const MaterialApp(home: Paywall()));
      await tester.pumpAndSettle();

      // The bug this guards is the one that shipped: a paywall advertising
      // features nothing actually gated. Both sides read ProFeature now, and
      // this fails if a feature is ever added to the gate but not the sale.
      for (final feature in ProFeature.values) {
        expect(
          find.text(feature.title),
          findsOneWidget,
          reason: '${feature.title} is gated but never advertised',
        );
      }
    });

    testWidgets('open the paywall on the one that was blocked', (tester) async {
      await tester.pumpWidget(
        const MaterialApp(home: Paywall(highlight: ProFeature.ocr)),
      );
      await tester.pumpAndSettle();

      expect(find.text('Scan & OCR is part of OnePDF Pro'), findsOneWidget);
    });
  });

  group('formatting', () {
    test('sizes', () {
      expect(formatByteCount(512), '512 B');
      expect(formatByteCount(2048), '2.0 KB');
      expect(formatByteCount(5 * 1024 * 1024), '5.00 MB');
    });

    test('recency', () {
      final now = DateTime.now();
      expect(formatWhen(now), 'just now');
      expect(formatWhen(now.subtract(const Duration(minutes: 5))), '5 min ago');
      expect(formatWhen(now.subtract(const Duration(hours: 1))), '1 hour ago');
      expect(formatWhen(now.subtract(const Duration(days: 1))), 'yesterday');
      expect(formatWhen(now.subtract(const Duration(days: 3))), '3 days ago');
      expect(formatWhen(DateTime(2024, 2, 9)), '2024-02-09');
    });
  });

  group('new text', () {
    test('takes its size from the box it was drawn in', () {
      // The engine draws a line of new text at its own natural width, so the
      // box's width says nothing about how big it should be, only its
      // height can. A tall box means big letters.
      expect(newTextSize(12), 12);
      expect(newTextSize(40), 40);
      expect(newTextSize(8), 8);
    });

    test('is never too small to see or big enough to fill the page', () {
      expect(newTextSize(0), 6);
      expect(newTextSize(-5), 6);
      expect(newTextSize(4000), 96);
      // A height that is not a number is not a box: those fall back to a
      // plain reading size rather than to either end of the clamp.
      expect(newTextSize(double.nan), 12);
      expect(newTextSize(double.infinity), 12);
    });
  });
}
