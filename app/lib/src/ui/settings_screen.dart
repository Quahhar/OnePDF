import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';

import '../billing.dart';
import '../config.dart';
import '../consent.dart';
import '../diagnostics.dart';
import '../pro.dart';
import '../recents.dart';
import '../recovery.dart';
import 'common.dart';
import 'paywall.dart';

/// Settings: the subscription, what the app is keeping on the device, the ad
/// privacy choices, and the legal links a store listing requires.
class SettingsScreen extends StatefulWidget {
  const SettingsScreen({super.key});

  @override
  State<SettingsScreen> createState() => _SettingsScreenState();
}

class _SettingsScreenState extends State<SettingsScreen> {
  @override
  void initState() {
    super.initState();
    Recents.instance.load();
    Recovery.instance.load();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('Settings')),
      body: AnimatedBuilder(
        animation: Listenable.merge([
          Billing.instance,
          Recents.instance,
          Recovery.instance,
        ]),
        builder: (context, _) => ListView(
          children: [
            const SectionHeader('Subscription'),
            ListTile(
              leading: Icon(
                Pro.subscribed ? Icons.workspace_premium : Icons.lock_open,
              ),
              title: Text(Pro.subscribed ? 'OnePDF Pro' : 'Free'),
              subtitle: Text(
                Pro.selling
                    ? (Pro.subscribed
                          ? 'Every tool is unlocked, and ads are off.'
                          : 'Upgrade to unlock protection, OCR, optimising '
                                'and merging.')
                    : 'Purchases are not configured in this build, so every tool '
                          'is available.',
              ),
              trailing: Pro.subscribed || !Pro.selling
                  ? null
                  : FilledButton(
                      onPressed: () => Paywall.show(context),
                      child: const Text('Upgrade'),
                    ),
            ),
            if (Pro.selling && !Pro.subscribed)
              ListTile(
                leading: const Icon(Icons.restore),
                title: const Text('Restore purchases'),
                onTap: () => guard(
                  context,
                  Billing.instance.restore,
                  success: 'Restore finished',
                ),
              ),

            const SectionHeader('On this device'),
            ListTile(
              leading: const Icon(Icons.history),
              title: const Text('Recent files'),
              subtitle: Text(_recentsSummary),
              trailing: Recents.instance.entries.isEmpty
                  ? null
                  : TextButton(
                      onPressed: _clearRecents,
                      child: const Text('Clear'),
                    ),
            ),

            ListTile(
              leading: const Icon(Icons.restore_page_outlined),
              title: const Text('Recovered work'),
              subtitle: Text(_recoverySummary),
              trailing: Recovery.instance.pending.isEmpty
                  ? null
                  : TextButton(
                      onPressed: _clearRecovery,
                      child: const Text('Discard'),
                    ),
            ),

            if (Diagnostics.configured)
              SwitchListTile(
                secondary: const Icon(Icons.bug_report_outlined),
                title: const Text('Send crash reports'),
                subtitle: const Text(
                  'A stack trace, your device model and the app version, when '
                  'something breaks. Never a screenshot and never any part of '
                  'a document.',
                ),
                value: Diagnostics.enabled,
                onChanged: (value) async {
                  await Diagnostics.setEnabled(value);
                  if (mounted) setState(() {});
                },
              ),

            if (Config.hasAds && Consent.privacyOptionsRequired)
              ListTile(
                leading: const Icon(Icons.ads_click),
                title: const Text('Ad privacy'),
                subtitle: const Text(
                  'Review or change what advertising data you consented to',
                ),
                onTap: () async {
                  await Consent.showPrivacyOptions();
                  if (mounted) setState(() {});
                },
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
                'read, edited and written locally, and no part of one is ever '
                'uploaded: not to edit it, not to recover it, and not in a '
                'crash report.',
              ),
            ),
            const ListTile(
              leading: Icon(Icons.memory),
              title: Text('Engine'),
              subtitle: Text(
                'one_pdf, a Rust PDF engine. Unchanged files are handed back '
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

  /// What the recents list is actually costing, stated rather than implied.
  ///
  /// The store keeps a copy of each document so a row can be reopened without
  /// the original file, which is worth saying out loud on the screen that can
  /// delete them.
  String get _recentsSummary {
    final entries = Recents.instance.entries;
    if (entries.isEmpty) {
      return 'Nothing kept. Documents you open are copied here so they reopen '
          'instantly, and never leave the device.';
    }
    final limit = formatByteCount(Recents.documentSizeLimit);
    return '${entries.length} document${entries.length == 1 ? "" : "s"}, '
        '${formatByteCount(Recents.instance.storedBytes)} of copies kept on '
        'this device so they reopen instantly. Anything over $limit is not '
        'copied.';
  }

  /// What crash recovery is holding. Worth its own line even when it is empty,
  /// because "the app takes a snapshot of what you are editing" is something
  /// someone should be able to find out without crashing first.
  String get _recoverySummary {
    final pending = Recovery.instance.pending;
    if (pending.isEmpty) {
      return 'Nothing waiting. While a document is open, a snapshot of it is '
          'kept every ${Recovery.interval.inSeconds} seconds so a crash does '
          'not cost the work, and dropped once you save.';
    }
    return '${pending.length} snapshot${pending.length == 1 ? "" : "s"} '
        'waiting to be restored or discarded, offered on the home screen.';
  }

  Future<void> _clearRecovery() async {
    if (!await confirm(
      context,
      title: 'Discard recovered work?',
      message:
          'Every snapshot waiting to be restored is deleted from this device. '
          'This cannot be undone.',
      confirmLabel: 'Discard',
      destructive: true,
    )) {
      return;
    }
    await Recovery.instance.discardAll();
  }

  Future<void> _clearRecents() async {
    if (!await confirm(
      context,
      title: 'Clear recent files?',
      message:
          'The list and the copies behind it are deleted from this device. '
          'The original documents are untouched.',
      confirmLabel: 'Clear',
      destructive: true,
    )) {
      return;
    }
    await Recents.instance.clear();
  }

  static Future<void> _open(String url) =>
      launchUrl(Uri.parse(url), mode: LaunchMode.externalApplication);
}
