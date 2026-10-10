import 'package:flutter/material.dart';
import 'package:url_launcher/url_launcher.dart';

import '../ui/common.dart' show confirm;
import 'account.dart';
import 'i18n.dart';
import 'library.dart';
import 'settings_page.dart';
import 'sign_in_screen.dart';
import 'theme.dart';
import 'widgets.dart';

/// Where people manage their TensorActivity account.
const accountPage = 'https://accounts.tensoractivity.com/account/';

/// "Sign in", or the signed-in account's badge.
class AccountButton extends StatelessWidget {
  const AccountButton({super.key});

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return ListenableBuilder(
      listenable: AccountStore.instance,
      builder: (context, _) {
        final store = AccountStore.instance;
        final account = store.account;
        if (store.signedIn && account != null) {
          return Material(
            color: p.accent,
            shape: const CircleBorder(),
            child: InkWell(
              customBorder: const CircleBorder(),
              onTap: () => AccountSheet.show(context),
              child: SizedBox.square(
                dimension: 44,
                child: Center(
                  child: Text(
                    account.initial,
                    style: TextStyle(
                      color: p.onAccent,
                      fontWeight: FontWeight.w700,
                      fontSize: 18,
                    ),
                  ),
                ),
              ),
            ),
          );
        }
        if (!store.canSignIn) return const SizedBox.shrink();
        return OutlinedButton(
          style: OutlinedButton.styleFrom(
            padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 10),
            minimumSize: const Size(0, 44),
          ),
          onPressed: () => SignInScreen.open(context),
          child: Text(t('Sign in')),
        );
      },
    );
  }
}

/// The signed-in account: who, how much of its storage OnePDF uses, and the
/// ways out.
class AccountSheet extends StatelessWidget {
  const AccountSheet({super.key});

  static Future<void> show(BuildContext context) {
    AccountStore.instance.refreshUsage();
    return showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (_) => const AccountSheet(),
    );
  }

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return ListenableBuilder(
      listenable: AccountStore.instance,
      builder: (context, _) {
        final store = AccountStore.instance;
        final account = store.account;
        if (account == null) return const SizedBox(height: 120);
        final usage = store.usage;
        return SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(20, 0, 20, 12),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  children: [
                    CircleAvatar(
                      radius: 26,
                      backgroundColor: p.accent,
                      child: Text(
                        account.initial,
                        style: TextStyle(
                          color: p.onAccent,
                          fontSize: 22,
                          fontWeight: FontWeight.w700,
                        ),
                      ),
                    ),
                    const SizedBox(width: 14),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            account.displayName,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w700),
                          ),
                          if (account.email.isNotEmpty)
                            Text(
                              account.email,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(color: p.n700),
                            ),
                        ],
                      ),
                    ),
                  ],
                ),
                if (usage != null) ...[
                  const SizedBox(height: 18),
                  Text(
                    usage.allowance == null
                        ? t('{used} used', {'used': decimalSize(usage.used)})
                        : t('{used} of {allowance} used', {
                            'used': decimalSize(usage.used),
                            'allowance': decimalSize(usage.allowance!),
                          }),
                    style: TextStyle(color: p.n800, fontWeight: FontWeight.w500),
                  ),
                  if ((usage.allowance ?? 0) > 0) ...[
                    const SizedBox(height: 8),
                    ClipRRect(
                      borderRadius: BorderRadius.circular(4),
                      child: LinearProgressIndicator(
                        minHeight: 8,
                        value: (usage.used / usage.allowance!).clamp(0, 1).toDouble(),
                      ),
                    ),
                  ],
                ],
                const SizedBox(height: 12),
                const Divider(),
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  leading: const Icon(Icons.manage_accounts_outlined),
                  title: Text(t('Manage your account')),
                  trailing: const Icon(Icons.open_in_new_rounded, size: 18),
                  onTap: () => launchUrl(
                    Uri.parse(accountPage),
                    mode: LaunchMode.externalApplication,
                  ),
                ),
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  leading: const Icon(Icons.settings_outlined),
                  title: Text(t('Settings')),
                  onTap: () {
                    Navigator.pop(context);
                    SettingsPage.open(context);
                  },
                ),
                if (usage != null && usage.used > 0)
                  ListTile(
                    contentPadding: EdgeInsets.zero,
                    leading: Icon(Icons.delete_sweep_outlined, color: p.danger),
                    title: Text(
                      t('Delete all my OnePDF files'),
                      style: TextStyle(color: p.danger),
                    ),
                    onTap: () => _deleteAll(context),
                  ),
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  leading: const Icon(Icons.logout_rounded),
                  title: Text(t('Sign out')),
                  onTap: () async {
                    Navigator.pop(context);
                    await AccountStore.instance.signOut();
                  },
                ),
              ],
            ),
          ),
        );
      },
    );
  }

  Future<void> _deleteAll(BuildContext context) async {
    final sure = await confirm(
      context,
      title: t('Delete all my OnePDF files'),
      confirmLabel: t('Delete'),
      destructive: true,
    );
    if (!sure || !context.mounted) return;
    final done = await AccountStore.instance.deleteAllFiles();
    if (!context.mounted) return;
    if (done) {
      await Library.instance.forgetAccountList();
    } else {
      toast(
        context,
        t('No connection'),
      );
    }
  }
}
