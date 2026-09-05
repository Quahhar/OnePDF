import 'package:flutter/material.dart';
import 'package:purchases_flutter/purchases_flutter.dart';
import 'package:url_launcher/url_launcher.dart';

import '../billing.dart';
import '../config.dart';
import '../pro.dart';
import 'common.dart';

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
      appBar: AppBar(title: const Text('OnePDF Pro')),
      body: AnimatedBuilder(
        animation: Billing.instance,
        builder: (context, _) => ListView(
          padding: const EdgeInsets.all(24),
          children: [
            Text(
              widget.highlight == null
                  ? 'Everything in the editor, unlocked'
                  : '${widget.highlight!.title} is part of OnePDF Pro',
              style: Theme.of(context).textTheme.headlineSmall,
            ),
            const SizedBox(height: 20),

            for (final feature in _features)
              ListTile(
                contentPadding: EdgeInsets.zero,
                leading: Icon(
                  feature.icon,
                  color: feature == widget.highlight
                      ? Theme.of(context).colorScheme.primary
                      : null,
                ),
                title: Text(
                  feature.title,
                  style: feature == widget.highlight
                      ? const TextStyle(fontWeight: FontWeight.w700)
                      : null,
                ),
                subtitle: Text(feature.subtitle),
              ),
            if (Config.hasAds)
              const ListTile(
                contentPadding: EdgeInsets.zero,
                leading: Icon(Icons.block),
                title: Text('No ads'),
                subtitle: Text('The occasional full-screen ad stops entirely'),
              ),

            const SizedBox(height: 16),
            ..._purchaseSection(context),

            const Divider(height: 32),
            if (Config.privacyPolicyUrl.isNotEmpty)
              TextButton(
                onPressed: () => _open(Config.privacyPolicyUrl),
                child: const Text('Privacy policy'),
              ),
            if (Config.termsUrl.isNotEmpty)
              TextButton(
                onPressed: () => _open(Config.termsUrl),
                child: const Text('Terms of use'),
              ),
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 12),
              child: Text(
                'Subscriptions renew automatically until cancelled. Manage or '
                'cancel in the Play Store at any time.',
                style: TextStyle(fontSize: 12),
              ),
            ),
          ],
        ),
      ),
    );
  }

  /// The highlighted feature first, then the rest in their declared order.
  List<ProFeature> get _features {
    final highlight = widget.highlight;
    if (highlight == null) return ProFeature.values;
    return [highlight, ...ProFeature.values.where((f) => f != highlight)];
  }

  List<Widget> _purchaseSection(BuildContext context) {
    final billing = Billing.instance;

    if (!billing.configured) {
      return const [
        Card(
          child: Padding(
            padding: EdgeInsets.all(16),
            child: Text(
              'Purchases are not configured in this build, so every feature '
              'above is already available and nothing is being charged for.',
            ),
          ),
        ),
      ];
    }

    if (billing.isPro) {
      return const [
        Card(
          child: ListTile(
            leading: Icon(Icons.workspace_premium),
            title: Text('You have OnePDF Pro'),
            subtitle: Text('Every tool is unlocked.'),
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
                Text(
                  billing.offeringsError ??
                      'Subscriptions could not be loaded.',
                  style: Theme.of(context).textTheme.bodyMedium,
                ),
                const SizedBox(height: 12),
                FilledButton.tonalIcon(
                  onPressed: billing.refreshOfferings,
                  icon: const Icon(Icons.refresh),
                  label: const Text('Try again'),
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
    child: const Text('Restore purchases'),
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
        const SnackBar(content: Text('No active subscription found.')),
      );
    }
  }

  static Future<void> _open(String url) =>
      launchUrl(Uri.parse(url), mode: LaunchMode.externalApplication);
}

/// Ask for a subscription before running a pro feature.
///
/// Returns true when the caller may proceed — which is always the case in a
/// build with no billing configured, and true after a purchase that lands
/// while the paywall is open.
Future<bool> requirePro(BuildContext context, ProFeature feature) async {
  if (Pro.allows(feature)) return true;
  await Paywall.show(context, highlight: feature);
  return Pro.allows(feature);
}
