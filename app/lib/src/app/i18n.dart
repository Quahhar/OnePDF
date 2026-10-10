import 'package:flutter/widgets.dart';

import 'catalogs.g.dart';

/// The languages OnePDF speaks: the web's five.
///
/// Words are written in English where they are used and shown through [t]:
/// `t('Open file')`. The English is the key, exactly as on the web, so the
/// catalogs are the web's own (`OnePDFWeb/web/src/i18n/ui/*.ts`) plus the few
/// words only the app uses (`i18n/app.json`), generated into
/// `catalogs.g.dart` by `tool/i18n.mjs`.
enum AppLocale {
  en('English'),
  es('Español'),
  pt('Português'),
  fr('Français'),
  de('Deutsch');

  const AppLocale(this.label);

  /// The language's name in itself.
  final String label;

  Locale get locale => this == pt ? const Locale('pt', 'BR') : Locale(code);

  String get code => name;

  static AppLocale? fromCode(String? code) {
    for (final value in values) {
      if (value.code == code) return value;
    }
    return null;
  }

  /// The language a device is set to, when it is one of these.
  static AppLocale fromDevice(List<Locale> preferred) {
    for (final locale in preferred) {
      final match = fromCode(locale.languageCode);
      if (match != null) return match;
    }
    return en;
  }
}

AppLocale _current = AppLocale.en;
Map<String, String> _words = const {};

AppLocale get currentLocale => _current;

void setLocale(AppLocale locale) {
  _current = locale;
  _words = catalogs[locale.code] ?? const {};
}

String _fill(String text, Map<String, Object>? values) => values == null
    ? text
    : text.replaceAllMapped(RegExp(r'\{(\w+)\}'), (match) {
        final value = values[match[1]];
        return value == null ? match[0]! : '$value';
      });

/// `text` in the language in use, with `{name}`s filled from [values].
String t(String text, [Map<String, Object>? values]) =>
    _fill(_words[text] ?? text, values);

/// Text that depends on a count: `tn('{n} page', '{n} pages', count)`.
///
/// French and Brazilian Portuguese say "0 page", as Intl's rules do; the
/// others use the singular for exactly one.
String tn(String one, String other, int n, [Map<String, Object>? values]) {
  final singular = switch (_current) {
    AppLocale.fr || AppLocale.pt => n == 0 || n == 1,
    _ => n == 1,
  };
  return t(singular ? one : other, {'n': n, ...?values});
}
