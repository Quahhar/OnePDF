import 'package:flutter/material.dart';
import 'package:purchases_flutter/purchases_flutter.dart';
import 'package:url_launcher/url_launcher.dart';

import '../billing.dart';
import '../config.dart';
import 'common.dart';

const kProFeatures = <(IconData, String, String)>[
  (Icons.block_flipped, 'Redaction', 'Remove content permanently, not just cover it'),
  (Icons.lock_outline, 'Passwords & permissions', 'Encrypt, and control what a reader may do'),
  (Icons.document_scanner_outlined, 'Unlimited OCR', 'Recognise every scanned page in a document'),
  (Icons.compress, 'Optimise', 'Rebuild files smaller, with font subsetting'),
  (Icons.call_merge, 'Merge & split', 'Combine documents and pull pages out'),
  (Icons.block, 'No ads', 'The banner and interstitials disappear'),
];

/// The subscription screen, and the place the store links legally have to live.
class Paywall extends StatefulWidget {
  const Paywall({super.key});

  static Future<void> show(BuildContext context) => Navigator.of(context).push(
    MaterialPageRoute(builder: (context) => const Paywall(), fullscreenDialog: true),
  );

  @override
  State<Paywall> createState() => _PaywallState();
}

class _PaywallState extends State<Paywall> {
  bool _busy = false;

  @override
  Widget build(BuildContext context) {
    final billing = Billing.instance;
    final packages = billing.offerings?.current?.availablePackages ?? const <Package>[];

    return Scaffold(
      appBar: AppBar(title: const Text('OnePDF Pro')),
      body: ListView(
        padding: const EdgeInsets.all(24),
        children: [
          Text(
            'Everything in the editor, unlocked',
            style: Theme.of(context).textTheme.headlineSmall,
          ),
          const SizedBox(height: 20),
          for (final (icon, title, subtitle) in kProFeatures)
            ListTile(
              contentPadding: EdgeInsets.zero,
              leading: Icon(icon),
              title: Text(title),
              subtitle: Text(subtitle),
            ),
          const SizedBox(height: 16),

          if (!billing.configured)
            const Card(
              child: Padding(
                padding: EdgeInsets.all(16),
                child: Text(
                  'Purchases are not configured in this build, so every '
                  'feature above is already available and nothing is being '
                  'charged for.',
                ),
              ),
            )
          else if (packages.isEmpty)
            const Center(child: CircularProgressIndicator())
          else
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
          if (billing.configured)
            TextButton(
              onPressed: _busy ? null : _restore,
              child: const Text('Restore purchases'),
            ),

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
    );
  }

  Future<void> _buy(Package package) async {
    setState(() => _busy = true);
    final purchased = await guard(context, () => Billing.instance.purchase(package));
    if (!mounted) return;
    setState(() => _busy = false);
    if (purchased == true) Navigator.pop(context);
  }

  Future<void> _restore() async {
    setState(() => _busy = true);
    final restored = await guard(context, () => Billing.instance.restore());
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

/// Ask for a subscription before running a pro feature. Returns true when the
/// caller may proceed — which is always the case in an unconfigured build.
Future<bool> requirePro(BuildContext context) async {
  if (!Billing.instance.configured || Billing.instance.isPro) return true;
  await Paywall.show(context);
  return Billing.instance.isPro;
}
