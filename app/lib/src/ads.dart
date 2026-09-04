import 'package:flutter/material.dart';
import 'package:google_mobile_ads/google_mobile_ads.dart';

import 'billing.dart';
import 'config.dart';

/// AdMob, for the free tier only.
///
/// Ads never appear over the page while it is being edited: the banner sits in
/// its own strip at the bottom of the editor, and the interstitial is shown
/// between tasks — after an export — rather than interrupting one.
class Ads {
  const Ads._();

  static bool _initialized = false;

  static Future<void> init() async {
    if (!Config.hasAds || _initialized) return;
    await MobileAds.instance.initialize();
    _initialized = true;
  }

  static bool get enabled =>
      _initialized && Config.hasAds && !Billing.instance.isPro;

  static InterstitialAd? _interstitial;
  static int _completedTasks = 0;

  static void preloadInterstitial() {
    if (!enabled || Config.admobInterstitialId.isEmpty) return;
    InterstitialAd.load(
      adUnitId: Config.admobInterstitialId,
      request: const AdRequest(),
      adLoadCallback: InterstitialAdLoadCallback(
        onAdLoaded: (ad) => _interstitial = ad,
        onAdFailedToLoad: (_) => _interstitial = null,
      ),
    );
  }

  /// Show an interstitial every third finished task, and never mid-edit.
  static Future<void> onTaskFinished() async {
    if (!enabled) return;
    _completedTasks++;
    if (_completedTasks % 3 != 0) return;
    final ad = _interstitial;
    _interstitial = null;
    if (ad == null) {
      preloadInterstitial();
      return;
    }
    ad.fullScreenContentCallback = FullScreenContentCallback(
      onAdDismissedFullScreenContent: (ad) {
        ad.dispose();
        preloadInterstitial();
      },
      onAdFailedToShowFullScreenContent: (ad, _) {
        ad.dispose();
        preloadInterstitial();
      },
    );
    await ad.show();
  }
}

/// The bottom banner. Renders nothing at all when ads are off, so the editor
/// gets the space back the moment someone subscribes.
class AdBanner extends StatefulWidget {
  const AdBanner({super.key});

  @override
  State<AdBanner> createState() => _AdBannerState();
}

class _AdBannerState extends State<AdBanner> {
  BannerAd? _ad;

  @override
  void initState() {
    super.initState();
    Billing.instance.addListener(_onBillingChanged);
    _load();
  }

  void _onBillingChanged() {
    if (Billing.instance.isPro) {
      _ad?.dispose();
      if (mounted) setState(() => _ad = null);
    }
  }

  void _load() {
    if (!Ads.enabled || Config.admobBannerId.isEmpty) return;
    final ad = BannerAd(
      adUnitId: Config.admobBannerId,
      size: AdSize.banner,
      request: const AdRequest(),
      listener: BannerAdListener(
        onAdLoaded: (_) => mounted ? setState(() {}) : null,
        onAdFailedToLoad: (ad, _) {
          ad.dispose();
          if (mounted) setState(() => _ad = null);
        },
      ),
    );
    _ad = ad;
    ad.load();
  }

  @override
  void dispose() {
    Billing.instance.removeListener(_onBillingChanged);
    _ad?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ad = _ad;
    if (ad == null || !Ads.enabled) return const SizedBox.shrink();
    return SizedBox(
      width: ad.size.width.toDouble(),
      height: ad.size.height.toDouble(),
      child: AdWidget(ad: ad),
    );
  }
}
