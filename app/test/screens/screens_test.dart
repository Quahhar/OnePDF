// Pictures of the app's screens at phone size, drawn by the test renderer
// with the real engine, for checking the design without a phone.
//
//   SCREENS_OUT=/some/dir flutter test test/screens/screens_test.dart
//
// Skipped unless SCREENS_OUT is set. Needs the engine built for this machine
// (`flutter build linux --debug`), which it loads from the build folder.
import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:one_pdf_editor/src/app/i18n.dart';
import 'package:one_pdf_editor/src/fallback_fonts.dart';
import 'package:one_pdf_editor/src/app/library.dart';
import 'package:one_pdf_editor/src/app/opener.dart';
import 'package:one_pdf_editor/src/app/settings.dart';
import 'package:one_pdf_editor/src/app/shell.dart';
import 'package:one_pdf_editor/src/app/theme.dart';
import 'package:one_pdf_editor/src/rust/frb_generated.dart';
import 'package:one_pdf_editor/src/ui/editor_screen.dart';
import 'package:shared_preferences/shared_preferences.dart';

final _out = Platform.environment['SCREENS_OUT'];
final _pdf = Platform.environment['SCREENS_PDF'] ??
    '../tests/fixtures/titan-annotated.pdf';
final _dark = Platform.environment['SCREENS_DARK'] == '1';
final _language = Platform.environment['SCREENS_LANG'];

const _boundary = Key('screen');

Future<void> _font(String family, List<String> files) async {
  final loader = FontLoader(family);
  for (final file in files) {
    loader.addFont(File(file).readAsBytes().then((b) => ByteData.sublistView(b)));
  }
  await loader.load();
}

Future<void> _shot(WidgetTester tester, String name) async {
  for (var i = 0; i < 6; i++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 120)));
    await tester.pump(const Duration(milliseconds: 100));
  }
  final boundary = tester.renderObject<RenderRepaintBoundary>(find.byKey(_boundary));
  await tester.runAsync(() async {
    final image = await boundary.toImage(pixelRatio: 2);
    final data = await image.toByteData(format: ui.ImageByteFormat.png);
    File('$_out/${_dark ? 'dark-' : ''}$name.png').writeAsBytesSync(data!.buffer.asUint8List());
  });
  // ignore: avoid_print
  print('shot $name');
}

Future<void> _settle(WidgetTester tester, [int rounds = 10]) async {
  for (var i = 0; i < rounds; i++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 100)));
    await tester.pump(const Duration(milliseconds: 100));
  }
}

Future<void> _tapText(WidgetTester tester, String text) async {
  await tester.tap(find.text(text).last);
  await _settle(tester, 6);
}

void main() {
  testWidgets('screens', skip: _out == null, (tester) async {
    await tester.runAsync(() async {
      await _font('Inter', [for (final w in [400, 500, 600, 700]) 'assets/fonts/Inter-$w.ttf']);
      await _font('Fraunces', [for (final w in [400, 500, 600]) 'assets/fonts/Fraunces-$w.ttf']);
      await _font('MaterialIcons', [
        '${Platform.environment['FLUTTER_ROOT'] ?? '/var/flutter/flutter'}/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf',
      ]);
      await RustLib.init(
        externalLibrary: ExternalLibrary.open(
          'build/linux/x64/debug/bundle/lib/libone_pdf.so',
        ),
      );
    });
    SharedPreferences.setMockInitialValues({});
    final support = Directory.systemTemp.createTempSync('onepdf-screens');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('plugins.flutter.io/path_provider'),
      (call) async => support.path,
    );
    tester.binding.defaultBinaryMessenger.setMockStreamHandler(
      const EventChannel('one_pdf/host_files_events'),
      MockStreamHandler.inline(onListen: (_, _) {}),
    );
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('one_pdf/host_files'),
      (call) async => null,
    );
    tester.view.physicalSize = const Size(390 * 2, 844 * 2);
    tester.view.devicePixelRatio = 2;
    addTearDown(tester.view.reset);

    await tester.runAsync(() async {
      await installFallbackFonts();
      await AppSettings.instance.load();
      if (_dark) await AppSettings.instance.setTheme(ThemeMode.dark);
      if (_language != null) {
        await AppSettings.instance.setLanguage(AppLocale.fromCode(_language));
      }
      await Library.instance.load();
    });

    await tester.pumpWidget(
      RepaintBoundary(
        key: _boundary,
        child: ListenableBuilder(
          listenable: AppSettings.instance,
          builder: (context, _) => MaterialApp(
            debugShowCheckedModeBanner: false,
            theme: buildTheme(Brightness.light),
            darkTheme: buildTheme(Brightness.dark),
            themeMode: AppSettings.instance.theme,
            locale: AppSettings.instance.effectiveLanguage.locale,
            supportedLocales: [for (final l in AppLocale.values) l.locale],
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: const AppShell(),
            builder: (context, child) => Stack(children: [child!, const BusyScrim()]),
          ),
        ),
      ),
    );
    await _settle(tester);
    await _shot(tester, '01-files-empty');

    await _tapText(tester, t('Tools'));
    await _shot(tester, '02-tools');
    await tester.drag(find.byType(CustomScrollView).last, const Offset(0, -900));
    await _settle(tester, 4);
    await _shot(tester, '03-tools-more');

    // Open a PDF, as the Open button would.
    await _tapText(tester, t('Files'));
    final bytes = File(_pdf).readAsBytesSync();
    final context = tester.element(find.byType(AppShell));
    unawaited(Opener.openBytes(context, bytes, _pdf.split('/').last));
    for (var i = 0; i < 40 && find.byType(EditorScreen).evaluate().isEmpty; i++) {
      await _settle(tester, 1);
    }
    await _settle(tester, 15);
    await _shot(tester, '04-editor');

    await tester.tap(find.text(t('Tools')).last);
    await _settle(tester, 8);
    await _shot(tester, '05-tool-sheet');

    await _tapText(tester, t('Highlight'));
    await _settle(tester, 8);
    await _shot(tester, '06-tool-armed');

    // Every panel, through the sheet's search.
    var n = 7;
    for (final name in [
      'Convert', 'Compress', 'Merge', 'Split', 'Watermark', 'Page numbers',
      'Pages', 'Password', 'Sign', 'Fill form', 'OCR', 'Find', 'Bookmarks',
      'Document info', 'Accessibility', 'All comments',
    ]) {
      await tester.tap(find.byTooltip(t('Tools')).last);
      await _settle(tester, 6);
      await tester.enterText(find.byType(TextField).last, t(name));
      await _settle(tester, 4);
      await tester.tap(find.descendant(
        of: find.byType(DraggableScrollableSheet),
        matching: find.text(t(name)),
      ).last);
      await _settle(tester, 10);
      await _shot(tester, '${(n++).toString().padLeft(2, '0')}-panel-${name.toLowerCase().replaceAll(' ', '-')}');
      // pageBack() looks for the English tooltip; this works in any language.
      final back = find.byType(BackButton).evaluate().isNotEmpty
          ? find.byType(BackButton)
          : find.byTooltip(t('Back'));
      await tester.tap(back.last);
      await _settle(tester, 6);
    }

    await tester.tap(find.byTooltip(t('Back')).first);
    await _settle(tester, 10);
    await _shot(tester, '30-back-out');
    if (find.text(t('Discard')).evaluate().isNotEmpty) {
      await _tapText(tester, t('Discard'));
      await _settle(tester, 10);
    }
    await _shot(tester, '31-files-list');

    await tester.tap(find.byTooltip(t('Settings')).first);
    await _settle(tester, 8);
    await _shot(tester, '32-settings');
  });
}
