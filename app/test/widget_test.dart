// Host-side tests: `flutter test` runs on the host and never loads the native
// library, so anything that calls into Rust belongs in integration_test
// instead. What is left is the part of the app that is pure Dart — the
// arithmetic of what is for sale, what is reachable, and what the screens say
// when there is no engine behind them.

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:one_pdf_editor/src/pro.dart';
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

  group('the tool rail', () {
    test('reaches every tool', () {
      final grouped = {
        for (final group in ToolGroup.values) ...group.tools,
      };
      // Select is pinned outside the groups, because it is the way out of a
      // tool rather than one of them. Everything else has to be in a group or
      // it is a tool nobody can arm.
      final expected = Tool.values.toSet()..remove(Tool.select);
      expect(grouped, expected);
    });

    test('puts each tool in exactly one group', () {
      final seen = <Tool>[];
      for (final group in ToolGroup.values) {
        seen.addAll(group.tools);
      }
      expect(seen.length, seen.toSet().length);
    });

    test('has no empty group', () {
      for (final group in ToolGroup.values) {
        expect(group.tools, isNotEmpty, reason: '${group.label} is empty');
      }
    });
  });

  group('pro features', () {
    test('are all available when the build sells nothing', () {
      // Billing.init is never called here, so nothing is configured — which is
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

    testWidgets('open the paywall on the one that was blocked', (
      tester,
    ) async {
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
}
