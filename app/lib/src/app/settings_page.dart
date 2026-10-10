import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';

import '../billing.dart';
import '../config.dart';
import '../consent.dart';
import '../diagnostics.dart';
import '../pro.dart';
import '../ui/common.dart' show guard;
import '../ui/paywall.dart';
import 'i18n.dart';
import 'settings.dart';
import 'widgets.dart';

/// Light or dark, the language, the subscription, and the legal links.
class SettingsPage extends StatelessWidget {
  const SettingsPage({super.key});

  static Future<void> open(BuildContext context) => Navigator.of(context).push(
    MaterialPageRoute(builder: (_) => const SettingsPage()),
  );

  static Future<void> _open(String url) =>
      launchUrl(Uri.parse(url), mode: LaunchMode.externalApplication);

  @override
  Widget build(BuildContext context) {
    final settings = AppSettings.instance;
    return ListenableBuilder(
      listenable: Listenable.merge([settings, Billing.instance]),
      builder: (context, _) => Scaffold(
        appBar: AppBar(title: Text(t('Settings'))),
        body: ListView(
          padding: const EdgeInsets.fromLTRB(16, 0, 16, 32),
          children: [
            SectionLabel(t('Appearance')),
            SegmentedButton<ThemeMode>(
              showSelectedIcon: false,
              segments: [
                ButtonSegment(
                  value: ThemeMode.system,
                  icon: const Icon(Icons.brightness_auto_outlined),
                  label: Text(t('Auto')),
                ),
                ButtonSegment(
                  value: ThemeMode.light,
                  icon: const Icon(Icons.light_mode_outlined),
                  label: Text(t('Light')),
                ),
                ButtonSegment(
                  value: ThemeMode.dark,
                  icon: const Icon(Icons.dark_mode_outlined),
                  label: Text(t('Dark')),
                ),
              ],
              selected: {settings.theme},
              onSelectionChanged: (value) => settings.setTheme(value.first),
            ),
            SectionLabel(t('Language')),
            Choices<AppLocale?>(
              values: const [null, ...AppLocale.values],
              chosen: settings.language,
              label: (locale) => locale?.label ?? t('Device language'),
              onChanged: settings.setLanguage,
            ),
            if (Pro.selling) ...[
              SectionLabel(t('Subscription')),
              Card(
                child: Column(
                  children: [
                    ListTile(
                      leading: Icon(
                        Pro.subscribed
                            ? Icons.workspace_premium_outlined
                            : Icons.block_outlined,
                      ),
                      title: Text(Pro.subscribed ? t('No ads') : t('Remove ads')),
                      trailing: Pro.subscribed
                          ? null
                          : FilledButton(
                              onPressed: () => Paywall.show(context),
                              child: Text(t('Upgrade')),
                            ),
                    ),
                    if (!Pro.subscribed)
                      ListTile(
                        leading: const Icon(Icons.restore_rounded),
                        title: Text(t('Restore purchases')),
                        onTap: () => guard(context, Billing.instance.restore),
                      ),
                  ],
                ),
              ),
            ],
            SectionLabel(t('Privacy')),
            Card(
              child: Column(
                children: [
                  if (Diagnostics.configured)
                    _CrashReports(),
                  if (Config.hasAds && Consent.privacyOptionsRequired)
                    ListTile(
                      leading: const Icon(Icons.ads_click_outlined),
                      title: Text(t('Ad privacy')),
                      onTap: Consent.showPrivacyOptions,
                    ),
                  if (Config.privacyPolicyUrl.isNotEmpty)
                    ListTile(
                      leading: const Icon(Icons.privacy_tip_outlined),
                      title: Text(t('Privacy policy')),
                      trailing: const Icon(Icons.open_in_new_rounded, size: 18),
                      onTap: () => _open(Config.privacyPolicyUrl),
                    ),
                  if (Config.termsUrl.isNotEmpty)
                    ListTile(
                      leading: const Icon(Icons.gavel_outlined),
                      title: Text(t('Terms')),
                      trailing: const Icon(Icons.open_in_new_rounded, size: 18),
                      onTap: () => _open(Config.termsUrl),
                    ),
                  if (Config.supportEmail.isNotEmpty)
                    ListTile(
                      leading: const Icon(Icons.mail_outline_rounded),
                      title: Text(t('Contact')),
                      onTap: () => _open('mailto:${Config.supportEmail}'),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _CrashReports extends StatefulWidget {
  @override
  State<_CrashReports> createState() => _CrashReportsState();
}

class _CrashReportsState extends State<_CrashReports> {
  @override
  Widget build(BuildContext context) => SwitchListTile(
    secondary: const Icon(Icons.bug_report_outlined),
    title: Text(t('Send crash reports')),
    value: Diagnostics.enabled,
    onChanged: (value) async {
      await Diagnostics.setEnabled(value);
      if (mounted) setState(() {});
    },
  );
}
