// Pictures of the app's screens at phone size, drawn by the test renderer
// with the real engine, for checking the design without a phone.
//
//   SCREENS_OUT=/some/dir flutter test test/screens/screens_test.dart
//
// Skipped unless SCREENS_OUT is set. Needs the engine built for this machine
// (`flutter build linux --debug`), which it loads from the build folder.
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
import 'package:one_pdf_editor/src/app/writer/rich_controller.dart';
import 'package:one_pdf_editor/src/rust/frb_generated.dart';
import 'package:one_pdf_editor/src/ui/editor_screen.dart';
import 'package:shared_preferences/shared_preferences.dart';

final _out = Platform.environment['SCREENS_OUT'];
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
  testWidgets('writer', skip: _out == null, (tester) async {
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

    // Create PDF, from the Tools tab.
    await _tapText(tester, t('Tools'));
    await _tapText(tester, t('Create PDF'));
    await _settle(tester, 6);
    await _shot(tester, '40-writer-empty');
    final page = find.byType(EditableText).at(0);
    await tester.enterText(page, '${RichController.sentinel}Quarterly report');
    await _settle(tester, 2);
    await tester.tap(find.byTooltip(t('Style')));
    await _settle(tester, 4);
    await _shot(tester, '40b-style-menu');
    await tester.tap(find.text(t('Heading 1')).last, warnIfMissed: false);
    await _settle(tester, 4);
    await _shot(tester, '40c-heading');
    // Enter, then a paragraph.
    await tester.enterText(page, '${RichController.sentinel}Quarterly report\nSales rose in every region.');
    await _settle(tester, 4);
    await _shot(tester, '40d-after-enter');
    final second = find.byType(EditableText).at(1);
    await tester.tap(second, warnIfMissed: false);
    await tester.enterText(second, '${RichController.sentinel}Sales rose in every region.\nNorth');
    await _settle(tester, 4);
    await tester.tap(find.byType(EditableText).at(2), warnIfMissed: false);
    await _settle(tester, 2);
    await tester.tap(find.byTooltip(t('Bulleted list')));
    await _settle(tester, 4);
    final third = find.byType(EditableText).at(2);
    await tester.enterText(third, '${RichController.sentinel}North\nSouth');
    await _settle(tester, 4);
    await _shot(tester, '41-writer-written');
    await tester.tap(find.widgetWithText(FilledButton, t('Create PDF')));
    await _settle(tester, 3);
    // ignore: avoid_print
    print('after tap: ${find.byType(SnackBar).evaluate().map((e) => ((e.widget as SnackBar).content as Text).data).toList()} busy=${find.byType(CircularProgressIndicator).evaluate().length} scrim=${Opener.busy.value}');
    for (var i = 0; i < 200 && find.byType(EditorScreen).evaluate().isEmpty; i++) {
      await _settle(tester, 1);
    }
    await _settle(tester, 15);
    await _shot(tester, '42-writer-made');
    // Create PDF converted the writing and opened the result.
    expect(find.byType(EditorScreen), findsOneWidget);
  });
}
