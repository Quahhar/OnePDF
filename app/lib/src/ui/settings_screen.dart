import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';

import '../billing.dart';
import '../config.dart';
import 'common.dart';
import 'paywall.dart';

/// Settings, and the legal links a store listing requires.
class SettingsScreen extends StatelessWidget {
  const SettingsScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('Settings')),
      body: AnimatedBuilder(
        animation: Billing.instance,
        builder: (context, _) => ListView(
          children: [
            const SectionHeader('Subscription'),
            ListTile(
              leading: Icon(
                Billing.instance.isPro ? Icons.workspace_premium : Icons.lock_open,
              ),
              title: Text(Billing.instance.isPro ? 'OnePDF Pro' : 'Free'),
              subtitle: Text(
                Billing.instance.configured
                    ? (Billing.instance.isPro
                          ? 'Every tool is unlocked, and ads are off.'
                          : 'Upgrade to unlock protection, OCR and optimising.')
                    : 'Purchases are not configured in this build — every tool '
                          'is available.',
              ),
              trailing: Billing.instance.isPro || !Billing.instance.configured
                  ? null
                  : FilledButton(
                      onPressed: () => Paywall.show(context),
                      child: const Text('Upgrade'),
                    ),
            ),
            if (Billing.instance.configured && !Billing.instance.isPro)
              ListTile(
                leading: const Icon(Icons.restore),
                title: const Text('Restore purchases'),
                onTap: () => guard(
                  context,
                  Billing.instance.restore,
                  success: 'Restore finished',
                ),
              ),

            const SectionHeader('Legal'),
            if (Config.privacyPolicyUrl.isNotEmpty)
              ListTile(
                leading: const Icon(Icons.privacy_tip_outlined),
                title: const Text('Privacy policy'),
                trailing: const Icon(Icons.open_in_new, size: 16),
                onTap: () => _open(Config.privacyPolicyUrl),
              ),
            if (Config.termsUrl.isNotEmpty)
              ListTile(
                leading: const Icon(Icons.gavel_outlined),
                title: const Text('Terms of use'),
                trailing: const Icon(Icons.open_in_new, size: 16),
                onTap: () => _open(Config.termsUrl),
              ),
            if (Config.supportEmail.isNotEmpty)
              ListTile(
                leading: const Icon(Icons.mail_outline),
                title: const Text('Contact support'),
                subtitle: Text(Config.supportEmail),
                onTap: () => _open('mailto:${Config.supportEmail}'),
              ),

            const SectionHeader('About'),
            const ListTile(
              leading: Icon(Icons.info_outline),
              title: Text('OnePDF'),
              subtitle: Text(
                'A PDF editor that does its work on your device. Documents are '
                'read, edited and written locally — nothing is uploaded to '
                'edit it.',
              ),
            ),
            const ListTile(
              leading: Icon(Icons.memory),
              title: Text('Engine'),
              subtitle: Text(
                'one_pdf — a Rust PDF engine. Unchanged files are handed back '
                'byte for byte, and a file this app did not write is patched '
                'as an append-only update rather than regenerated, so nothing '
                'the model does not represent is lost on save.',
              ),
            ),
          ],
        ),
      ),
    );
  }

  static Future<void> _open(String url) =>
      launchUrl(Uri.parse(url), mode: LaunchMode.externalApplication);
}
