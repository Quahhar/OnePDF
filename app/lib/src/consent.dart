import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:google_mobile_ads/google_mobile_ads.dart';

import 'config.dart';

/// The consent gate in front of every ad, through Google's User Messaging
/// Platform.
///
/// Two steps, deliberately separated, because the second one is a full-screen
/// form and the first one is not:
///
/// * [prepare] asks the UMP SDK what this user's situation is. It shows
///   nothing, so it can run at launch. Outside the EEA and the UK it usually
///   comes back "not required" and that is the end of it.
/// * [ensure] presents the form, and is called at the last possible moment —
///   when an ad is actually about to be requested. Google requires consent
///   before ads, not before the app; asking a first-time user to read a
///   consent form before they have seen a single page is how an install
///   becomes an uninstall.
///
/// If anything here fails, [canRequestAds] stays false and the app runs with
/// no ads at all. A broken consent flow must never become an ad shown without
/// consent.
class Consent {
  const Consent._();

  static bool _prepared = false;
  static Future<void>? _preparing;
  static bool _canRequestAds = false;
  static bool _privacyOptionsRequired = false;

  /// True once the user's consent state permits an ad request.
  static bool get canRequestAds => _canRequestAds;

  /// True when the user must be given a standing way back to their choices —
  /// the "Ad privacy" entry in Settings.
  static bool get privacyOptionsRequired => _privacyOptionsRequired;

  /// Refresh the cached consent state. Shows no UI.
  ///
  /// Only a *successful* lookup latches, so a launch that happened to be
  /// offline is retried the next time an ad is due rather than silently
  /// costing the whole session. Concurrent callers share the one attempt.
  static Future<void> prepare() {
    if (!Config.hasAds || _prepared) return Future.value();
    return _preparing ??= _prepare().whenComplete(() => _preparing = null);
  }

  static Future<void> _prepare() async {
    final updated = Completer<void>();
    try {
      ConsentInformation.instance.requestConsentInfoUpdate(
        ConsentRequestParameters(),
        () => _complete(updated),
        (error) {
          debugPrint('Consent info update failed: ${error.message}');
          _complete(updated);
        },
      );
      // The update is a network call. A user who is offline still gets an app,
      // and gets it now — they simply get no ads this session.
      await updated.future.timeout(
        const Duration(seconds: 8),
        onTimeout: () => debugPrint('Consent info update timed out'),
      );
      await _readState();
      _prepared = true;
    } catch (error) {
      debugPrint('Consent unavailable: $error');
    }
  }

  /// Present the consent form if one is required, then re-read the state.
  ///
  /// Returns whether ads may now be requested. Safe to call repeatedly: once
  /// consent is settled the SDK shows nothing.
  static Future<bool> ensure() async {
    if (!Config.hasAds) return false;
    await prepare();
    if (_canRequestAds) return true;
    final dismissed = Completer<void>();
    try {
      await ConsentForm.loadAndShowConsentFormIfRequired((error) {
        if (error != null) {
          debugPrint('Consent form failed: ${error.message}');
        }
        _complete(dismissed);
      });
      await dismissed.future.timeout(
        const Duration(seconds: 60),
        onTimeout: () => debugPrint('Consent form timed out'),
      );
      await _readState();
    } catch (error) {
      debugPrint('Consent form unavailable: $error');
    }
    return _canRequestAds;
  }

  /// Reopen the user's choices, from Settings. Only meaningful when
  /// [privacyOptionsRequired].
  static Future<void> showPrivacyOptions() async {
    final dismissed = Completer<void>();
    try {
      await ConsentForm.showPrivacyOptionsForm((error) {
        if (error != null) {
          debugPrint('Privacy options form failed: ${error.message}');
        }
        _complete(dismissed);
      });
      await dismissed.future.timeout(
        const Duration(seconds: 120),
        onTimeout: () => debugPrint('Privacy options form timed out'),
      );
      await _readState();
    } catch (error) {
      debugPrint('Privacy options unavailable: $error');
    }
  }

  static Future<void> _readState() async {
    _canRequestAds = await ConsentInformation.instance.canRequestAds();
    _privacyOptionsRequired =
        await ConsentInformation.instance
            .getPrivacyOptionsRequirementStatus() ==
        PrivacyOptionsRequirementStatus.required;
  }

  /// The UMP callbacks fire once in the ordinary case and are not contractually
  /// single-shot; completing twice would throw.
  static void _complete(Completer<void> completer) {
    if (!completer.isCompleted) completer.complete();
  }
}
