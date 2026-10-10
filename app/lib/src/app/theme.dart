import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

/// OnePDF's look, the web app's tokens (OnePDFWeb/web/src/app/styles.css) as a
/// Flutter theme: warm paper neutrals, a clay accent for what acts, sage for
/// what is done, Fraunces for headings and Inter for everything else.
class Palette {
  const Palette._({
    required this.n100,
    required this.n200,
    required this.n300,
    required this.n400,
    required this.n500,
    required this.n600,
    required this.n700,
    required this.n800,
    required this.n900,
    required this.bg,
    required this.surface,
    required this.text,
    required this.accent,
    required this.accent100,
    required this.accent200,
    required this.accent300,
    required this.accent700,
    required this.accent800,
    required this.onAccent,
    required this.sage200,
    required this.sage800,
    required this.danger,
    required this.danger100,
    required this.scrim,
  });

  final Color n100, n200, n300, n400, n500, n600, n700, n800, n900;
  final Color bg, surface, text;
  final Color accent, accent100, accent200, accent300, accent700, accent800;
  final Color onAccent;
  final Color sage200, sage800;
  final Color danger, danger100;
  final Color scrim;

  static const light = Palette._(
    n100: Color(0xFFFFFDF9),
    n200: Color(0xFFF6F1E8),
    n300: Color(0xFFEBE3D6),
    n400: Color(0xFFD9CFBE),
    n500: Color(0xFFB6AB98),
    n600: Color(0xFF8E8474),
    n700: Color(0xFF6B6255),
    n800: Color(0xFF4A4339),
    n900: Color(0xFF2A251F),
    bg: Color(0xFFFAF6EF),
    surface: Color(0xFFF1EBE0),
    text: Color(0xFF2A251F),
    accent: Color(0xFFB0522A),
    accent100: Color(0xFFF9EDE5),
    accent200: Color(0xFFF3DACB),
    accent300: Color(0xFFE5B89D),
    accent700: Color(0xFF903F1C),
    accent800: Color(0xFF733317),
    onAccent: Color(0xFFFFFFFF),
    sage200: Color(0xFFDDE8D2),
    sage800: Color(0xFF3D5930),
    danger: Color(0xFFB3261E),
    danger100: Color(0xFFFBE8E5),
    scrim: Color(0x6B1C1610),
  );

  static const dark = Palette._(
    n100: Color(0xFF2B2722),
    n200: Color(0xFF23201B),
    n300: Color(0xFF3A342D),
    n400: Color(0xFF4B443B),
    n500: Color(0xFF6D6558),
    n600: Color(0xFF918777),
    n700: Color(0xFFB4AB9B),
    n800: Color(0xFFD7CFC0),
    n900: Color(0xFFF3EEE5),
    bg: Color(0xFF1B1915),
    surface: Color(0xFF211E1A),
    text: Color(0xFFF1EBE1),
    accent: Color(0xFFE38C63),
    accent100: Color(0xFF33241B),
    accent200: Color(0xFF4A2F21),
    accent300: Color(0xFF6F422B),
    accent700: Color(0xFFF0B091),
    accent800: Color(0xFFF6C9B0),
    onAccent: Color(0xFF1B1915),
    sage200: Color(0xFF29361F),
    sage800: Color(0xFFC5D9B6),
    danger: Color(0xFFFFA197),
    danger100: Color(0xFF3C1F1B),
    scrim: Color(0x8C000000),
  );

  static Palette of(BuildContext context) =>
      Theme.of(context).brightness == Brightness.dark ? dark : light;
}

const kHeadingFont = 'Fraunces';
const kBodyFont = 'Inter';

/// Corner radii, as the web uses them.
class Radii {
  static const card = 16.0;
  static const field = 14.0;
  static const tile = 16.0;
  static const sheet = 24.0;
}

ThemeData buildTheme(Brightness brightness) {
  final p = brightness == Brightness.dark ? Palette.dark : Palette.light;
  final scheme = ColorScheme(
    brightness: brightness,
    primary: p.accent,
    onPrimary: p.onAccent,
    primaryContainer: p.accent200,
    onPrimaryContainer: p.accent800,
    secondary: p.n700,
    onSecondary: p.n100,
    secondaryContainer: p.accent100,
    onSecondaryContainer: p.accent800,
    tertiary: p.sage800,
    onTertiary: p.n100,
    tertiaryContainer: p.sage200,
    onTertiaryContainer: p.sage800,
    error: p.danger,
    onError: p.n100,
    errorContainer: p.danger100,
    onErrorContainer: p.danger,
    surface: p.bg,
    onSurface: p.text,
    onSurfaceVariant: p.n700,
    surfaceDim: p.n300,
    surfaceBright: p.n100,
    surfaceContainerLowest: p.n100,
    surfaceContainerLow: p.n200,
    surfaceContainer: p.surface,
    surfaceContainerHigh: p.n300,
    surfaceContainerHighest: p.n400,
    outline: p.n500,
    outlineVariant: p.n300,
    shadow: const Color(0xFF42301C),
    scrim: p.scrim,
    inverseSurface: p.n900,
    onInverseSurface: p.n100,
    inversePrimary: p.accent300,
    surfaceTint: Colors.transparent,
  );

  final base = ThemeData(
    useMaterial3: true,
    brightness: brightness,
    colorScheme: scheme,
    fontFamily: kBodyFont,
  );
  final text = base.textTheme.apply(
    bodyColor: p.text,
    displayColor: p.text,
  );
  TextStyle heading(TextStyle? style, double size) =>
      (style ?? const TextStyle()).copyWith(
        fontFamily: kHeadingFont,
        fontSize: size,
        fontWeight: FontWeight.w500,
        letterSpacing: -0.3,
        height: 1.15,
      );

  final pill = WidgetStatePropertyAll<OutlinedBorder>(const StadiumBorder());
  const buttonPadding = WidgetStatePropertyAll<EdgeInsetsGeometry>(
    EdgeInsets.symmetric(horizontal: 20, vertical: 12),
  );
  const buttonText = WidgetStatePropertyAll<TextStyle>(
    TextStyle(fontFamily: kBodyFont, fontSize: 15, fontWeight: FontWeight.w600),
  );

  return base.copyWith(
    scaffoldBackgroundColor: p.bg,
    canvasColor: p.bg,
    textTheme: text.copyWith(
      displaySmall: heading(text.displaySmall, 34),
      headlineLarge: heading(text.headlineLarge, 32),
      headlineMedium: heading(text.headlineMedium, 28),
      headlineSmall: heading(text.headlineSmall, 24),
      titleLarge: heading(text.titleLarge, 22),
      titleMedium: text.titleMedium?.copyWith(
        fontWeight: FontWeight.w600,
        fontSize: 16,
      ),
      titleSmall: text.titleSmall?.copyWith(fontWeight: FontWeight.w600),
      bodyLarge: text.bodyLarge?.copyWith(fontSize: 16, height: 1.4),
      bodyMedium: text.bodyMedium?.copyWith(fontSize: 15, height: 1.4),
      bodySmall: text.bodySmall?.copyWith(fontSize: 13, color: p.n700),
      labelLarge: text.labelLarge?.copyWith(
        fontSize: 15,
        fontWeight: FontWeight.w600,
      ),
      labelMedium: text.labelMedium?.copyWith(
        fontSize: 13,
        fontWeight: FontWeight.w500,
      ),
      labelSmall: text.labelSmall?.copyWith(
        fontSize: 12,
        fontWeight: FontWeight.w700,
        letterSpacing: 1.2,
        color: p.n700,
      ),
    ),
    appBarTheme: AppBarTheme(
      backgroundColor: p.bg,
      foregroundColor: p.text,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      scrolledUnderElevation: 0,
      centerTitle: false,
      titleSpacing: 16,
      titleTextStyle: TextStyle(
        fontFamily: kHeadingFont,
        fontSize: 22,
        fontWeight: FontWeight.w500,
        color: p.text,
      ),
      systemOverlayStyle: brightness == Brightness.dark
          ? SystemUiOverlayStyle.light.copyWith(
              statusBarColor: Colors.transparent,
            )
          : SystemUiOverlayStyle.dark.copyWith(
              statusBarColor: Colors.transparent,
            ),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: ButtonStyle(
        shape: pill,
        padding: buttonPadding,
        textStyle: buttonText,
        backgroundColor: WidgetStateProperty.resolveWith(
          (states) => states.contains(WidgetState.disabled)
              ? p.accent.withValues(alpha: 0.45)
              : p.accent,
        ),
        foregroundColor: WidgetStatePropertyAll(p.onAccent),
        overlayColor: WidgetStatePropertyAll(p.accent800.withValues(alpha: .12)),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: ButtonStyle(
        shape: pill,
        padding: buttonPadding,
        textStyle: buttonText,
        backgroundColor: WidgetStatePropertyAll(p.n100),
        foregroundColor: WidgetStatePropertyAll(p.text),
        side: WidgetStatePropertyAll(BorderSide(color: p.n300)),
      ),
    ),
    textButtonTheme: TextButtonThemeData(
      style: ButtonStyle(
        shape: pill,
        textStyle: buttonText,
        foregroundColor: WidgetStatePropertyAll(p.accent700),
      ),
    ),
    iconButtonTheme: IconButtonThemeData(
      style: ButtonStyle(foregroundColor: WidgetStateProperty.resolveWith(
        (states) => states.contains(WidgetState.disabled) ? p.n500 : p.text,
      )),
    ),
    chipTheme: ChipThemeData(
      backgroundColor: p.n100,
      selectedColor: p.accent200,
      disabledColor: p.n200,
      side: BorderSide(color: p.n300),
      shape: const StadiumBorder(),
      showCheckmark: false,
      labelStyle: TextStyle(
        fontFamily: kBodyFont,
        fontSize: 15,
        color: p.text,
      ),
      secondaryLabelStyle: TextStyle(
        fontFamily: kBodyFont,
        fontSize: 15,
        fontWeight: FontWeight.w600,
        color: p.accent800,
      ),
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: p.n100,
      hintStyle: TextStyle(color: p.n600),
      contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
      border: OutlineInputBorder(
        borderRadius: BorderRadius.circular(Radii.field),
        borderSide: BorderSide(color: p.n300),
      ),
      enabledBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(Radii.field),
        borderSide: BorderSide(color: p.n300),
      ),
      focusedBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(Radii.field),
        borderSide: BorderSide(color: p.accent, width: 1.6),
      ),
      errorBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(Radii.field),
        borderSide: BorderSide(color: p.danger),
      ),
    ),
    cardTheme: CardThemeData(
      color: p.n100,
      surfaceTintColor: Colors.transparent,
      elevation: 0,
      margin: EdgeInsets.zero,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Radii.card),
        side: BorderSide(color: p.n300),
      ),
    ),
    dividerTheme: DividerThemeData(color: p.n300, thickness: 1, space: 1),
    listTileTheme: ListTileThemeData(
      iconColor: p.n700,
      titleTextStyle: TextStyle(
        fontFamily: kBodyFont,
        fontSize: 16,
        fontWeight: FontWeight.w500,
        color: p.text,
      ),
      subtitleTextStyle: TextStyle(
        fontFamily: kBodyFont,
        fontSize: 13,
        color: p.n700,
      ),
    ),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: p.surface,
      surfaceTintColor: Colors.transparent,
      modalBackgroundColor: p.surface,
      showDragHandle: true,
      dragHandleColor: p.n500,
      dragHandleSize: const Size(40, 5),
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(Radii.sheet)),
      ),
      clipBehavior: Clip.antiAlias,
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: p.n100,
      surfaceTintColor: Colors.transparent,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(24)),
      titleTextStyle: TextStyle(
        fontFamily: kHeadingFont,
        fontSize: 22,
        fontWeight: FontWeight.w500,
        color: p.text,
      ),
    ),
    snackBarTheme: SnackBarThemeData(
      behavior: SnackBarBehavior.floating,
      backgroundColor: p.n900,
      contentTextStyle: TextStyle(fontFamily: kBodyFont, color: p.n100),
      actionTextColor: p.accent300,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(14)),
    ),
    popupMenuTheme: PopupMenuThemeData(
      color: p.n100,
      surfaceTintColor: Colors.transparent,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(16),
        side: BorderSide(color: p.n300),
      ),
      textStyle: TextStyle(fontFamily: kBodyFont, fontSize: 15, color: p.text),
    ),
    switchTheme: SwitchThemeData(
      trackColor: WidgetStateProperty.resolveWith(
        (states) => states.contains(WidgetState.selected) ? p.accent : p.n300,
      ),
      thumbColor: WidgetStatePropertyAll(p.n100),
      trackOutlineColor: const WidgetStatePropertyAll(Colors.transparent),
    ),
    sliderTheme: SliderThemeData(
      activeTrackColor: p.accent,
      inactiveTrackColor: p.n300,
      thumbColor: p.accent,
    ),
    progressIndicatorTheme: ProgressIndicatorThemeData(
      color: p.accent,
      linearTrackColor: p.n300,
    ),
    segmentedButtonTheme: SegmentedButtonThemeData(
      style: ButtonStyle(
        backgroundColor: WidgetStateProperty.resolveWith(
          (states) => states.contains(WidgetState.selected) ? p.accent200 : p.n100,
        ),
        foregroundColor: WidgetStateProperty.resolveWith(
          (states) => states.contains(WidgetState.selected) ? p.accent800 : p.text,
        ),
        side: WidgetStatePropertyAll(BorderSide(color: p.n300)),
        textStyle: const WidgetStatePropertyAll(
          TextStyle(fontFamily: kBodyFont, fontWeight: FontWeight.w600),
        ),
      ),
    ),
    pageTransitionsTheme: const PageTransitionsTheme(
      builders: {
        TargetPlatform.android: PredictiveBackPageTransitionsBuilder(),
        TargetPlatform.iOS: CupertinoPageTransitionsBuilder(),
        TargetPlatform.linux: CupertinoPageTransitionsBuilder(),
      },
    ),
  );
}
