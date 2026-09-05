import 'package:flutter/foundation.dart';
import 'package:google_mobile_ads/google_mobile_ads.dart';

import 'billing.dart';
import 'config.dart';
import 'consent.dart';

/// AdMob, for the free tier only, and on terms a reader would accept.
///
/// One format: an interstitial between tasks. Never during one, never over a
/// page being edited, and never often — the pacing rules below are the whole
/// policy.
///
/// There is deliberately no banner. A strip pinned under a document is the one
/// placement that is always in the way: it takes height from the page on every
/// screen, it sits between the page and the controls beneath it, and ads
/// wedged between two rows of tap targets are how an AdMob account gets closed
/// for invalid traffic.
///
/// Every ad is gated on [Consent], and the SDK is not even initialised until
/// consent permits an ad request.
class Ads {
  const Ads._();

  // ------------------------------------------------------------ the pacing
  //
  // These four rules are the whole policy, and they compose: an interstitial
  // has to clear all of them.

  /// Nothing at all until the user has finished this many tasks. A new user
  /// spends their first minutes deciding whether to keep the app, and an ad
  /// in that window costs more than it earns.
  static const _tasksBeforeFirstAd = 3;

  /// Nothing in the first minutes of a session either, however many tasks got
  /// finished in them.
  static const _launchGrace = Duration(minutes: 2);

  /// Nothing within this long of the previous one. Two ads in quick succession
  /// is what people remember about an app.
  static const _minimumGap = Duration(minutes: 3);

  /// And a hard ceiling, so a long working session cannot turn into a stream
  /// of them.
  static const _maximumPerSession = 3;

  // ------------------------------------------------------------------ state

  static bool _initialized = false;
  static Future<void>? _starting;

  static final DateTime _sessionStart = DateTime.now();
  static DateTime? _lastInterstitial;
  static int _completedTasks = 0;
  static int _shownThisSession = 0;

  static InterstitialAd? _interstitial;

  /// True when an ad could be shown right now: the SDK is up, consent allows
  /// it, and the user is not a subscriber.
  static bool get enabled =>
      _initialized &&
      Config.hasAds &&
      Consent.canRequestAds &&
      !Billing.instance.isPro;

  /// Bring the ad stack up, if this build has ads and the user is not already
  /// a subscriber. Shows nothing; safe to call more than once, and safe to
  /// leave unawaited.
  static Future<void> start() => _starting ??= _start();

  static Future<void> _start() async {
    if (!Config.hasAds) return;
    // A purchase mid-session should not leave a loaded ad sitting in memory
    // waiting for a task that will now never show it.
    Billing.instance.addListener(_onBillingChanged);
    if (Billing.instance.isPro) return;
    await Consent.prepare();
    if (!Consent.canRequestAds) return;
    await _initialize();
  }

  static Future<void> _initialize() async {
    if (_initialized) return;
    await MobileAds.instance.initialize();
    await MobileAds.instance.updateRequestConfiguration(
      RequestConfiguration(
        // A PDF editor is a tool people use at work and hand to their
        // children. Ads rated above "suitable for general audiences" have no
        // business in it, whatever they pay.
        maxAdContentRating: MaxAdContentRating.g,
      ),
    );
    _initialized = true;
    _preload();
  }

  /// The SDK is only started once consent allows it, so the first ad of a
  /// session may need the form shown first. That happens here — at the moment
  /// an ad is genuinely due — rather than at launch.
  static Future<bool> _ready() async {
    if (Billing.instance.isPro || !Config.hasAds) return false;
    if (enabled) return true;
    if (!await Consent.ensure()) return false;
    await _initialize();
    return enabled;
  }

  static void _preload() {
    if (!enabled || _interstitial != null) return;
    InterstitialAd.load(
      adUnitId: Config.admobInterstitialId,
      request: const AdRequest(),
      adLoadCallback: InterstitialAdLoadCallback(
        onAdLoaded: (ad) => _interstitial = ad,
        onAdFailedToLoad: (error) {
          _interstitial = null;
          debugPrint('Interstitial failed to load: ${error.message}');
        },
      ),
    );
  }

  /// Whether the pacing rules would allow an interstitial now.
  ///
  /// Split out from [onTaskFinished] so the rules read as one list, and so
  /// checking them has no side effect.
  static bool _due(DateTime now) {
    if (_completedTasks < _tasksBeforeFirstAd) return false;
    if (_shownThisSession >= _maximumPerSession) return false;
    if (now.difference(_sessionStart) < _launchGrace) return false;
    final last = _lastInterstitial;
    if (last != null && now.difference(last) < _minimumGap) return false;
    return true;
  }

  /// Call when the user has finished something — a save, an export — and is
  /// between tasks rather than inside one.
  ///
  /// Counts the task always; shows an ad only when every rule above allows it,
  /// which for most sessions is never.
  static Future<void> onTaskFinished() async {
    if (!Config.hasAds || Billing.instance.isPro) return;
    _completedTasks++;
    final now = DateTime.now();
    if (!_due(now)) return;
    if (!await _ready()) return;

    final ad = _interstitial;
    if (ad == null) {
      _preload();
      return;
    }
    _interstitial = null;
    _lastInterstitial = now;
    _shownThisSession++;
    ad.fullScreenContentCallback = FullScreenContentCallback(
      onAdDismissedFullScreenContent: (ad) {
        ad.dispose();
        _preload();
      },
      onAdFailedToShowFullScreenContent: (ad, error) {
        ad.dispose();
        debugPrint('Interstitial failed to show: ${error.message}');
        _preload();
      },
    );
    await ad.show();
  }

  static void _onBillingChanged() {
    if (Billing.instance.isPro) discard();
  }

  /// Drop everything held. A subscriber should not be carrying a loaded ad
  /// around, and neither should a build that just found out it has one.
  static void discard() {
    _interstitial?.dispose();
    _interstitial = null;
  }
}
