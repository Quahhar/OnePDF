import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'src/ads.dart';
import 'src/app/account.dart';
import 'src/app/i18n.dart';
import 'src/app/settings.dart';
import 'src/app/shell.dart';
import 'src/app/theme.dart';
import 'src/billing.dart';
import 'src/diagnostics.dart';
import 'src/fallback_fonts.dart';
import 'src/rust/frb_generated.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();

  // Everything else runs inside this, so a crash while bringing the engine up
  // is reported like any other. With no DSN configured it is a plain call.
  await Diagnostics.run(() async {
    // The engine first: nothing in the UI can run without it.
    await RustLib.init();
    // Before any document opens: the fonts new text falls back on.
    await installFallbackFonts();

    // Light or dark and the language, before the first frame draws in the
    // wrong one; who is signed in, as last known, so the badge does not flash.
    await AppSettings.instance.load();
    await AccountStore.instance.load();

    // Whether ads are off. It degrades to "nothing is for sale" when no key
    // is configured.
    await Billing.instance.init();

    // Ads start behind the first frame: a consent lookup over the network
    // that nothing about opening a document waits for.
    unawaited(Ads.start());

    runApp(const OnePdfApp());
  });
}

class OnePdfApp extends StatelessWidget {
  const OnePdfApp({super.key});

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: AppSettings.instance,
      builder: (context, _) => MaterialApp(
        title: 'OnePDF',
        debugShowCheckedModeBanner: false,
        theme: buildTheme(Brightness.light),
        darkTheme: buildTheme(Brightness.dark),
        themeMode: AppSettings.instance.theme,
        locale: AppSettings.instance.effectiveLanguage.locale,
        supportedLocales: [for (final l in AppLocale.values) l.locale],
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        // Rebuilt from the top when the language changes, so every t() call
        // reads the new catalog.
        home: KeyedSubtree(
          key: ValueKey(currentLocale),
          child: const AppShell(),
        ),
        builder: (context, child) => Stack(
          children: [child ?? const SizedBox.shrink(), const BusyScrim()],
        ),
      ),
    );
  }
}
