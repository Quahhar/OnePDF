import 'package:flutter/material.dart';
import 'package:purchases_flutter/purchases_flutter.dart';
import 'package:url_launcher/url_launcher.dart';

import '../billing.dart';
import '../config.dart';
import '../pro.dart';
import 'common.dart';
import '../app/i18n.dart';

/// The subscription screen, and the place the store links legally have to live.
///
/// The feature list is [ProFeature] itself rather than a copy of it, so what is
/// advertised here and what is actually gated cannot drift apart.
class Paywall extends StatefulWidget {
  const Paywall({super.key, this.highlight});

  /// The feature the user just ran into, if they arrived from a gate. Shown
  /// first and called out, so the screen answers the question they asked
  /// rather than opening with a sales pitch.
  final ProFeature? highlight;

  static Future<void> show(BuildContext context, {ProFeature? highlight}) {
    // The catalogue may have failed to load at launch, or never been asked
    // for. Either way this is the moment it is needed.
    if (Billing.instance.offerings == null) {
      Billing.instance.refreshOfferings();
    }
    return Navigator.of(context).push(
      MaterialPageRoute(
        builder: (context) => Paywall(highlight: highlight),
        fullscreenDialog: true,
      ),
    );
  }

  @override
  State<Paywall> createState() => _PaywallState();
}

class _PaywallState extends State<Paywall> {
  bool _busy = false;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(),
      body: AnimatedBuilder(
        animation: Billing.instance,
        builder: (context, _) => ListView(
          padding: const EdgeInsets.all(24),
          children: [
            Icon(Icons.block_rounded, size: 48, color: Theme.of(context).colorScheme.primary),
            const SizedBox(height: 12),
            Text(
              t('Remove ads'),
              textAlign: TextAlign.center,
              style: Theme.of(context).textTheme.headlineSmall,
            ),
            const SizedBox(height: 16),
            ..._purchaseSection(context),

            const Divider(height: 32),
            if (Config.privacyPolicyUrl.isNotEmpty)
              TextButton(
                onPressed: () => _open(Config.privacyPolicyUrl),
                child: Text(t('Privacy policy')),
              ),
            if (Config.termsUrl.isNotEmpty)
              TextButton(
                onPressed: () => _open(Config.termsUrl),
                child: Text(t('Terms of use')),
              ),
            // The stores require the renewal terms in the purchase flow.
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 12),
              child: Text(
                t('Renews automatically. Cancel anytime in your store.'),
                textAlign: TextAlign.center,
                style: const TextStyle(fontSize: 12),
              ),
            ),
          ],
        ),
      ),
    );
  }

  List<Widget> _purchaseSection(BuildContext context) {
    final billing = Billing.instance;

    if (!billing.configured) {
      return const [];
    }

    if (billing.isPro) {
      return [
        Card(
          child: ListTile(
            leading: Icon(Icons.workspace_premium),
            title: Text(t('No ads')),
          ),
        ),
      ];
    }

    if (billing.loadingOfferings) {
      return const [
        Padding(
          padding: EdgeInsets.symmetric(vertical: 32),
          child: Center(child: CircularProgressIndicator()),
        ),
      ];
    }

    final packages =
        billing.offerings?.current?.availablePackages ?? const <Package>[];

    // A failed catalogue fetch used to leave a spinner turning over a request
    // that was never coming back. Say what happened, and offer the retry.
    if (packages.isEmpty) {
      return [
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                FilledButton.tonalIcon(
                  onPressed: billing.refreshOfferings,
                  icon: const Icon(Icons.refresh),
                  label: Text(t('Try again')),
                ),
              ],
            ),
          ),
        ),
        _restoreButton(),
      ];
    }

    return [
      for (final package in packages)
        Card(
          child: ListTile(
            title: Text(package.storeProduct.title),
            subtitle: Text(package.storeProduct.description),
            trailing: Text(
              package.storeProduct.priceString,
              style: Theme.of(context).textTheme.titleMedium,
            ),
            onTap: _busy ? null : () => _buy(package),
          ),
        ),
      const SizedBox(height: 8),
      _restoreButton(),
    ];
  }

  Widget _restoreButton() => TextButton(
    onPressed: _busy ? null : _restore,
    child: Text(t('Restore purchases')),
  );

  Future<void> _buy(Package package) async {
    setState(() => _busy = true);
    final purchased = await guard(
      context,
      () => Billing.instance.purchase(package),
    );
    if (!mounted) return;
    setState(() => _busy = false);
    if (purchased == true) Navigator.pop(context);
  }

  Future<void> _restore() async {
    setState(() => _busy = true);
    final restored = await guard(context, Billing.instance.restore);
    if (!mounted) return;
    setState(() => _busy = false);
    if (restored == true) {
      Navigator.pop(context);
    } else {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(t('No active subscription found.'))),
      );
    }
  }

  static Future<void> _open(String url) =>
      launchUrl(Uri.parse(url), mode: LaunchMode.externalApplication);
}

/// Ask for a subscription before running a pro feature.
///
/// Returns true when the caller may proceed, which is always the case in a
/// build with no billing configured, and true after a purchase that lands
/// while the paywall is open.
Future<bool> requirePro(BuildContext context, ProFeature feature) async {
  if (Pro.allows(feature)) return true;
  await Paywall.show(context, highlight: feature);
  return Pro.allows(feature);
}
