import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:sentry_flutter/sentry_flutter.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'config.dart';

/// Crash reporting, on terms that do not contradict the rest of the app.
///
/// OnePDF's claim is that a document is read, edited and written on the device
/// and never uploaded. Crash reporting sends *something* off the device, so
/// what it sends has to be drawn tightly enough that the claim still holds:
///
/// * **Screenshots and view hierarchies are off.** For this app either one
///   would photograph the open document, which is the one thing that must
///   never leave it.
/// * **No PII.** `sendDefaultPii` stays false, so no device name, no IP.
/// * **No session tracking.** Knowing that a crash happened is the point;
///   knowing how long someone read for is not.
/// * **The user can turn it off**, from Settings, and `beforeSend` drops
///   everything the moment they do.
///
/// What is left is a stack trace, the device model and OS version, and the app
/// version. With no DSN configured none of it runs at all.
class Diagnostics {
  const Diagnostics._();

  static const _preference = 'diagnostics.crashReports';

  static bool _enabled = true;

  /// Whether this build reports crashes at all.
  static bool get configured => Config.sentryDsn.isNotEmpty;

  /// Whether the user has left it on. Meaningless unless [configured].
  static bool get enabled => _enabled;

  /// Run the app, with crash reporting around it when a DSN was supplied.
  ///
  /// Everything the app does at startup goes inside, so a crash while opening
  /// the engine is reported like any other.
  static Future<void> run(FutureOr<void> Function() body) async {
    if (!configured) {
      await body();
      return;
    }
    _enabled = await _readPreference();
    try {
      await SentryFlutter.init((options) {
        options.dsn = Config.sentryDsn;

        // See the class comment: these are the difference between a crash
        // report and a copy of someone's document.
        //
        // `attachViewHierarchy` is deliberately not set here even though it
        // matters as much as the rest: it is still an experimental option in
        // this version, and it defaults to off. If it is ever turned on for
        // this app it will photograph the open document's widget tree, so the
        // answer stays no.
        options.attachScreenshot = false;
        options.sendDefaultPii = false;
        options.enableAutoSessionTracking = false;

        options.environment = kReleaseMode ? 'release' : 'debug';
        options.debug = kDebugMode;

        // The kill switch. Checked per event rather than at startup, so
        // turning it off in Settings takes effect immediately rather than at
        // the next launch.
        options.beforeSend = (event, hint) => _enabled ? event : null;
      }, appRunner: body);
    } catch (error) {
      // A reporting tool that stops the app from starting is worse than no
      // reporting tool.
      debugPrint('Crash reporting unavailable: $error');
      await body();
    }
  }

  static Future<void> setEnabled(bool value) async {
    _enabled = value;
    try {
      final preferences = await SharedPreferences.getInstance();
      await preferences.setBool(_preference, value);
    } catch (error) {
      debugPrint('Crash reporting preference not saved: $error');
    }
  }

  /// Report something the app caught and handled but should not have had to.
  ///
  /// For the failures that are otherwise silent — a snapshot that could not be
  /// written is invisible until someone loses an afternoon to it.
  static void record(Object error, StackTrace? stack) {
    debugPrint('$error');
    if (!configured || !_enabled) return;
    unawaited(
      Sentry.captureException(
        error,
        stackTrace: stack,
      ).catchError((Object _) => const SentryId.empty()),
    );
  }

  static Future<bool> _readPreference() async {
    try {
      final preferences = await SharedPreferences.getInstance();
      return preferences.getBool(_preference) ?? true;
    } catch (error) {
      debugPrint('Crash reporting preference unreadable: $error');
      return true;
    }
  }
}
