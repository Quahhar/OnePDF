// The home screen renders without an engine behind it, which is the one thing
// a host-side test can check: `flutter test` runs on the host and never loads
// the native library, so anything that calls into Rust belongs in
// integration_test instead.

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:one_pdf_editor/src/ui/home_screen.dart';

void main() {
  testWidgets('the home screen offers the three ways in', (tester) async {
    await tester.pumpWidget(const MaterialApp(home: HomeScreen()));

    expect(find.text('Open a PDF'), findsOneWidget);
    expect(find.text('Start a blank document'), findsOneWidget);
    expect(find.text('Build one from images'), findsOneWidget);
  });
}
