import 'dart:ui' show PlatformDispatcher;

import 'package:flutter/material.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'i18n.dart';

/// What the person has chosen about the app itself: light or dark, and the
/// language. Kept on the device, and nowhere else.
class AppSettings extends ChangeNotifier {
  AppSettings._();

  static final instance = AppSettings._();

  static const _themeKey = 'settings.theme';
  static const _languageKey = 'settings.language';

  ThemeMode _theme = ThemeMode.system;

  /// Null follows the device.
  AppLocale? _language;

  ThemeMode get theme => _theme;
  AppLocale? get language => _language;

  /// The language in use: the chosen one, else the device's when OnePDF
  /// speaks it, else English.
  AppLocale get effectiveLanguage =>
      _language ?? AppLocale.fromDevice(PlatformDispatcher.instance.locales);

  Future<void> load() async {
    try {
      final prefs = await SharedPreferences.getInstance();
      _theme = switch (prefs.getString(_themeKey)) {
        'light' => ThemeMode.light,
        'dark' => ThemeMode.dark,
        _ => ThemeMode.system,
      };
      _language = AppLocale.fromCode(prefs.getString(_languageKey));
    } catch (_) {
      // Defaults: the device's theme and language.
    }
    setLocale(effectiveLanguage);
  }

  Future<void> setTheme(ThemeMode mode) async {
    _theme = mode;
    notifyListeners();
    final prefs = await SharedPreferences.getInstance();
    await prefs.setString(_themeKey, mode.name);
  }

  Future<void> setLanguage(AppLocale? language) async {
    _language = language;
    setLocale(effectiveLanguage);
    notifyListeners();
    final prefs = await SharedPreferences.getInstance();
    if (language == null) {
      await prefs.remove(_languageKey);
    } else {
      await prefs.setString(_languageKey, language.code);
    }
  }

  /// The device's own language changed while OnePDF follows it.
  void deviceLocalesChanged() {
    if (_language != null) return;
    setLocale(effectiveLanguage);
    notifyListeners();
  }
}
