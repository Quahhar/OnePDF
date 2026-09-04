/// Build-time configuration.
///
/// Nothing here is a secret in the cryptographic sense — a RevenueCat public
/// key and an AdMob unit id both ship inside any built app — but they are
/// per-account values that do not belong in version control, so they arrive
/// through `--dart-define` and default to empty. Every consumer treats empty
/// as "this integration is not configured" and degrades rather than crashing.
///
/// ```
/// flutter build appbundle \
///   --dart-define=REVENUECAT_ANDROID_KEY=goog_xxx \
///   --dart-define=ADMOB_BANNER_ID=ca-app-pub-…/… \
///   --dart-define=ADMOB_INTERSTITIAL_ID=ca-app-pub-…/… \
///   --dart-define=PRIVACY_POLICY_URL=https://… \
///   --dart-define=TERMS_URL=https://…
/// ```
class Config {
  const Config._();

  static const revenueCatAndroidKey = String.fromEnvironment(
    'REVENUECAT_ANDROID_KEY',
  );

  static const revenueCatIosKey = String.fromEnvironment('REVENUECAT_IOS_KEY');

  /// The entitlement that turns the app pro. Must match the identifier
  /// configured in RevenueCat.
  static const entitlement = String.fromEnvironment(
    'REVENUECAT_ENTITLEMENT',
    defaultValue: 'pro',
  );

  static const admobBannerId = String.fromEnvironment('ADMOB_BANNER_ID');

  static const admobInterstitialId = String.fromEnvironment(
    'ADMOB_INTERSTITIAL_ID',
  );

  static const privacyPolicyUrl = String.fromEnvironment('PRIVACY_POLICY_URL');

  static const termsUrl = String.fromEnvironment('TERMS_URL');

  static const supportEmail = String.fromEnvironment(
    'SUPPORT_EMAIL',
    defaultValue: '',
  );

  static bool get hasBilling =>
      revenueCatAndroidKey.isNotEmpty || revenueCatIosKey.isNotEmpty;

  static bool get hasAds =>
      admobBannerId.isNotEmpty || admobInterstitialId.isNotEmpty;
}
