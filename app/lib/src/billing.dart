import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:purchases_flutter/purchases_flutter.dart';

import 'config.dart';

/// Subscription state, through RevenueCat.
///
/// A build with no key configured runs as a complete, unrestricted editor:
/// [isPro] is false, nothing is gated behind a purchase that cannot be made,
/// and the paywall says so rather than showing an empty product list.
class Billing extends ChangeNotifier {
  Billing._();

  static final Billing instance = Billing._();

  bool _configured = false;
  bool _pro = false;
  Offerings? _offerings;
  bool _loadingOfferings = false;
  String? _offeringsError;

  bool get configured => _configured;

  /// True when the pro entitlement is active. Without billing configured the
  /// app does not pretend to be pro — it simply never asks for money.
  bool get isPro => _pro;

  Offerings? get offerings => _offerings;

  /// A fetch is in flight. The paywall shows a spinner for this and only this.
  bool get loadingOfferings => _loadingOfferings;

  /// Why the last fetch failed, if it did.
  ///
  /// The products come over the network, and a network fails. Recording the
  /// reason is what lets the paywall offer a retry instead of spinning
  /// forever on a request that is never coming back.
  String? get offeringsError => _offeringsError;

  Future<void> init() async {
    final key = Platform.isIOS
        ? Config.revenueCatIosKey
        : Config.revenueCatAndroidKey;
    if (key.isEmpty) return;
    try {
      await Purchases.setLogLevel(LogLevel.warn);
      await Purchases.configure(PurchasesConfiguration(key));
      _configured = true;
      Purchases.addCustomerInfoUpdateListener(_onCustomerInfo);
      _onCustomerInfo(await Purchases.getCustomerInfo());
      notifyListeners();
    } catch (error) {
      debugPrint('Billing unavailable: $error');
      return;
    }
    // Deliberately after the state above is published: the offerings are for
    // the paywall, and everything else — including whether this user is
    // already a subscriber — must not wait on a product catalogue.
    await refreshOfferings();
  }

  /// Fetch the product catalogue, recording failure rather than swallowing it.
  Future<void> refreshOfferings() async {
    if (!_configured || _loadingOfferings) return;
    _loadingOfferings = true;
    _offeringsError = null;
    notifyListeners();
    try {
      _offerings = await Purchases.getOfferings();
      if (_offerings?.current?.availablePackages.isEmpty ?? true) {
        _offeringsError =
            'No subscriptions are available for this account right now.';
      }
    } catch (error) {
      _offeringsError = '$error';
      debugPrint('Offerings unavailable: $error');
    } finally {
      _loadingOfferings = false;
      notifyListeners();
    }
  }

  void _onCustomerInfo(CustomerInfo info) {
    final active = info.entitlements.all[Config.entitlement]?.isActive ?? false;
    if (active == _pro) return;
    _pro = active;
    notifyListeners();
  }

  Future<bool> purchase(Package package) async {
    try {
      final result = await Purchases.purchase(PurchaseParams.package(package));
      _onCustomerInfo(result.customerInfo);
      return _pro;
    } on PlatformException catch (error) {
      final code = PurchasesErrorHelper.getErrorCode(error);
      if (code == PurchasesErrorCode.purchaseCancelledError) return false;
      rethrow;
    }
  }

  Future<bool> restore() async {
    final info = await Purchases.restorePurchases();
    _onCustomerInfo(info);
    return _pro;
  }
}
