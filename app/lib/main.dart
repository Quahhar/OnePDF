import 'dart:async';

import 'package:flutter/material.dart';

import 'src/ads.dart';
import 'src/billing.dart';
import 'src/diagnostics.dart';
import 'src/rust/frb_generated.dart';
import 'src/ui/home_screen.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();

  // Everything else runs inside this, so a crash while bringing the engine up
  // is reported like any other. With no DSN configured it is a plain call.
  await Diagnostics.run(() async {
    // The engine first: nothing in the UI can run without it.
    await RustLib.init();

    // Billing decides what the first screen may offer, so it is worth the
    // wait. It degrades to "nothing is for sale" when no key is configured,
    // which makes the app a complete editor rather than a broken one.
    await Billing.instance.init();

    // Ads are not. Starting the ad stack means a consent lookup over the
    // network, and no part of opening a document depends on the answer — so it
    // runs behind the first frame, and the app is usable while it does.
    unawaited(Ads.start());

    runApp(const OnePdfApp());
  });
}

class OnePdfApp extends StatelessWidget {
  const OnePdfApp({super.key});

  static const _seed = Color(0xFFB4262A);

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'OnePDF',
      debugShowCheckedModeBanner: false,
      theme: _theme(Brightness.light),
      darkTheme: _theme(Brightness.dark),
      home: const HomeScreen(),
    );
  }

  static ThemeData _theme(Brightness brightness) {
    final scheme = ColorScheme.fromSeed(
      seedColor: _seed,
      brightness: brightness,
    );
    return ThemeData(
      colorScheme: scheme,
      useMaterial3: true,
      appBarTheme: AppBarTheme(
        backgroundColor: scheme.surface,
        surfaceTintColor: scheme.surfaceTint,
        elevation: 0,
        scrolledUnderElevation: 2,
      ),
      listTileTheme: const ListTileThemeData(dense: false),
      snackBarTheme: const SnackBarThemeData(
        behavior: SnackBarBehavior.floating,
      ),
    );
  }
}
