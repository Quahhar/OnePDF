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
///   --dart-define=ADMOB_INTERSTITIAL_ID=ca-app-pub-…/… \
///   --dart-define=SENTRY_DSN=https://…@…ingest.sentry.io/… \
///   --dart-define=PRIVACY_POLICY_URL=https://… \
///   --dart-define=TERMS_URL=https://…
/// ```
///
/// The interstitial is the only ad format here. There is deliberately no
/// banner unit: a banner strip in a document editor sits between the page and
/// the controls under it, which is both the most intrusive place on the screen
/// and the one most likely to collect accidental clicks. The free tier is paid
/// for by an occasional interstitial between tasks, and by nothing else.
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

  /// Shown between finished tasks, never during one. See `ads.dart` for the
  /// pacing rules that decide when one is allowed.
  static const admobInterstitialId = String.fromEnvironment(
    'ADMOB_INTERSTITIAL_ID',
  );

  /// Sentry's DSN, for crash reports.
  ///
  /// Empty means the app reports nothing at all — see `diagnostics.dart` for
  /// what a configured build does and does not send.
  static const sentryDsn = String.fromEnvironment('SENTRY_DSN');

  /// The published policy, and a default rather than a blank.
  ///
  /// Play and AdMob both require a reachable privacy policy, and a build that
  /// forgot one `--dart-define` should not ship a store listing whose policy
  /// link is missing from the app itself. Overridable all the same.
  static const privacyPolicyUrl = String.fromEnvironment(
    'PRIVACY_POLICY_URL',
    defaultValue: 'https://www.tensoractivity.com/onepdf/privacy',
  );

  static const termsUrl = String.fromEnvironment('TERMS_URL');

  static const supportEmail = String.fromEnvironment(
    'SUPPORT_EMAIL',
    defaultValue: '',
  );

  static bool get hasBilling =>
      revenueCatAndroidKey.isNotEmpty || revenueCatIosKey.isNotEmpty;

  static bool get hasAds => admobInterstitialId.isNotEmpty;
}
