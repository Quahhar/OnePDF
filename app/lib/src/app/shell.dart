import 'dart:async';

import 'package:flutter/material.dart';

import '../files.dart';
import '../recovery.dart';
import 'account.dart';
import 'account_sheet.dart';
import 'files_tab.dart';
import 'i18n.dart';
import 'library.dart';
import 'opener.dart';
import 'settings.dart';
import 'settings_page.dart';
import 'theme.dart';
import 'tools_tab.dart';
import 'widgets.dart';

/// The app's home: Files and Tools, with Open raised between them, as the web
/// is on a phone.
class AppShell extends StatefulWidget {
  const AppShell({super.key});

  @override
  State<AppShell> createState() => _AppShellState();
}

class _AppShellState extends State<AppShell> with WidgetsBindingObserver {
  var _tab = 0;
  StreamSubscription<PickedFile>? _incoming;
  StreamSubscription<String>? _problems;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    unawaited(Library.instance.load());
    unawaited(Recovery.instance.load());
    // A file this launch was started with (someone chose OnePDF to open a
    // PDF in another app), and any sent while it runs.
    unawaited(_takeIncoming());
    _incoming = Files.incomingStream.listen(
      (file) {
        if (mounted) Opener.openFiles(context, [file]);
      },
      onError: (Object _) {},
    );
    _problems = Library.instance.problems.listen((message) {
      if (mounted) toast(context, message);
    });
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _incoming?.cancel();
    _problems?.cancel();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // Back to the app, perhaps after signing out elsewhere or saving on
    // another device.
    if (state == AppLifecycleState.resumed) {
      unawaited(AccountStore.instance.check());
      unawaited(Library.instance.refresh());
    }
  }

  @override
  void didChangeLocales(List<Locale>? locales) =>
      AppSettings.instance.deviceLocalesChanged();

  Future<void> _takeIncoming() async {
    final file = await Files.incoming();
    if (file == null || !mounted) return;
    await Opener.openFiles(context, [file]);
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: SafeArea(
        bottom: false,
        child: IndexedStack(
          index: _tab,
          children: [
            FilesTab(onShowTools: () => setState(() => _tab = 1)),
            const ToolsTab(),
          ],
        ),
      ),
      bottomNavigationBar: _TabBar(
        index: _tab,
        onSelect: (index) => setState(() => _tab = index),
        onOpen: () => Opener.openPicked(context),
      ),
    );
  }
}

/// The header both tabs share: a title, the account, light or dark.
class ShellHeader extends StatelessWidget {
  const ShellHeader({super.key, required this.title, this.serif = true});

  final String title;
  final bool serif;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(20, 8, 12, 8),
      child: Row(
        children: [
          Expanded(
            child: Text(
              title,
              style: TextStyle(
                fontFamily: kHeadingFont,
                fontSize: 28,
                fontWeight: FontWeight.w500,
                color: p.text,
                letterSpacing: -0.4,
              ),
            ),
          ),
          const AccountButton(),
          const SizedBox(width: 6),
          const _SettingsButton(),
        ],
      ),
    );
  }
}

class _SettingsButton extends StatelessWidget {
  const _SettingsButton();

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Material(
      color: p.n100,
      shape: CircleBorder(side: BorderSide(color: p.n300)),
      child: IconButton(
        tooltip: t('Settings'),
        icon: const Icon(Icons.settings_outlined, size: 20),
        onPressed: () => SettingsPage.open(context),
      ),
    );
  }
}

class _TabBar extends StatelessWidget {
  const _TabBar({
    required this.index,
    required this.onSelect,
    required this.onOpen,
  });

  final int index;
  final ValueChanged<int> onSelect;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Container(
      decoration: BoxDecoration(
        color: p.surface,
        border: Border(top: BorderSide(color: p.n300)),
      ),
      child: SafeArea(
        top: false,
        child: SizedBox(
          height: 64,
          child: Row(
            children: [
              Expanded(
                child: _Tab(
                  icon: Icons.insert_drive_file_outlined,
                  label: t('Files'),
                  selected: index == 0,
                  onTap: () => onSelect(0),
                ),
              ),
              Transform.translate(
                offset: const Offset(0, -14),
                child: Container(
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    color: p.bg,
                    boxShadow: [
                      BoxShadow(
                        color: Colors.black.withValues(alpha: 0.12),
                        blurRadius: 12,
                        offset: const Offset(0, 4),
                      ),
                    ],
                  ),
                  padding: const EdgeInsets.all(4),
                  child: Material(
                    color: p.accent,
                    shape: const CircleBorder(),
                    child: InkWell(
                      customBorder: const CircleBorder(),
                      onTap: onOpen,
                      child: SizedBox.square(
                        dimension: 56,
                        child: Tooltip(
                          message: t('Open file'),
                          child: Icon(Icons.add_rounded, size: 32, color: p.onAccent),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
              Expanded(
                child: _Tab(
                  icon: Icons.grid_view_rounded,
                  label: t('Tools'),
                  selected: index == 1,
                  onTap: () => onSelect(1),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Tab extends StatelessWidget {
  const _Tab({
    required this.icon,
    required this.label,
    required this.selected,
    required this.onTap,
  });

  final IconData icon;
  final String label;
  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    final color = selected ? p.accent700 : p.n700;
    return InkWell(
      onTap: onTap,
      child: Column(
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          Icon(icon, color: color, size: 26),
          const SizedBox(height: 2),
          Text(
            label,
            style: TextStyle(
              color: color,
              fontSize: 13,
              fontWeight: FontWeight.w600,
            ),
          ),
        ],
      ),
    );
  }
}

/// Covers the screen while a file is being opened or made. Over every route:
/// the app puts it above the navigator.
class BusyScrim extends StatelessWidget {
  const BusyScrim({super.key});

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return ValueListenableBuilder<String?>(
      valueListenable: Opener.busy,
      builder: (context, message, _) {
        if (message == null) return const SizedBox.shrink();
        return Positioned.fill(
          child: ColoredBox(
            color: p.scrim,
            child: Center(
              child: Material(
                color: p.n100,
                borderRadius: BorderRadius.circular(20),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 24, vertical: 20),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      const SizedBox.square(
                        dimension: 22,
                        child: CircularProgressIndicator(strokeWidth: 2.5),
                      ),
                      const SizedBox(width: 16),
                      ConstrainedBox(
                        constraints: const BoxConstraints(maxWidth: 220),
                        child: Text(message, maxLines: 2, overflow: TextOverflow.ellipsis),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}
