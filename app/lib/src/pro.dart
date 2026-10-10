import 'package:flutter/material.dart';

import 'billing.dart';

/// What a subscription actually buys.
///
/// One list, used for two jobs that must never disagree: the paywall is built
/// from it, and every gate in the app names a member of it. A feature that is
/// advertised here but not checked anywhere is a feature sold and given away;
/// a gate that names no member is a wall with nothing behind it. Keeping both
/// sides on the same enum is what stops those drifting apart.
enum ProFeature {
  redact(
    'Redaction',
    'Remove content permanently, not just cover it',
    Icons.block_flipped,
  ),
  protect(
    'Passwords & permissions',
    'Encrypt, and control what a reader may do',
    Icons.lock_outline,
  ),
  ocr(
    'Scan & OCR',
    'Recognise the text on every scanned page',
    Icons.document_scanner_outlined,
  ),
  optimise(
    'Optimise',
    'Rebuild files smaller, with font subsetting',
    Icons.compress,
  ),
  mergeSplit(
    'Merge, split & extract',
    'Combine documents and pull pages out',
    Icons.call_merge,
  );

  const ProFeature(this.title, this.subtitle, this.icon);

  final String title;
  final String subtitle;
  final IconData icon;
}

/// Who may run a pro feature, and why.
///
/// Two ways in:
///
/// 1. **The build does not sell anything.** With no RevenueCat key configured
///    there is no purchase to make, so gating would only withhold work from
///    someone who has no way to pay for it. Everything is open.
/// 2. **A subscription.** The entitlement is active.
///
/// There is no third way, and in particular no ad-for-a-feature trade: the
/// only ad this app shows is an occasional interstitial between tasks, and it
/// buys the user nothing because it asks them for nothing.
class Pro {
  const Pro._();

  /// Whether this build gates anything at all.
  static bool get selling => Billing.instance.configured;

  static bool get subscribed => Billing.instance.isPro;

  /// The question every gate asks.
  ///
  /// [feature] does not change the answer today: a subscription is all or
  /// nothing, but every call site naming what it is gating is what lets the
  /// paywall open on the right feature, and what would make a per-feature rule
  /// a change in one place rather than thirty.
  ///
  /// Every tool is free, as the Pricing page says (OnePDFWeb/web/src/site/
  /// pages.ts): the subscription removes ads and gates nothing.
  static bool allows(ProFeature feature) => true;

  /// True when the feature should be badged as pro in the UI: the build sells
  /// it and this user has not bought it.
  static bool locked(ProFeature feature) => !allows(feature);
}
