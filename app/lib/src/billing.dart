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

  bool get configured => _configured;

  /// True when the pro entitlement is active. Without billing configured the
  /// app does not pretend to be pro — it simply never asks for money.
  bool get isPro => _pro;

  Offerings? get offerings => _offerings;

  Future<void> init() async {
    final key = Platform.isIOS ? Config.revenueCatIosKey : Config.revenueCatAndroidKey;
    if (key.isEmpty) return;
    try {
      await Purchases.setLogLevel(LogLevel.warn);
      await Purchases.configure(PurchasesConfiguration(key));
      _configured = true;
      Purchases.addCustomerInfoUpdateListener(_onCustomerInfo);
      _onCustomerInfo(await Purchases.getCustomerInfo());
      _offerings = await Purchases.getOfferings();
      notifyListeners();
    } catch (error) {
      debugPrint('Billing unavailable: $error');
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
