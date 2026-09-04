import 'package:flutter/material.dart';

import 'src/ads.dart';
import 'src/billing.dart';
import 'src/rust/frb_generated.dart';
import 'src/ui/home_screen.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();

  // The engine first: nothing in the UI can run without it.
  await RustLib.init();

  // Both of these degrade to nothing when their keys are not configured, so a
  // build without them is a complete editor rather than a broken one.
  await Billing.instance.init();
  await Ads.init();

  runApp(const OnePdfApp());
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
