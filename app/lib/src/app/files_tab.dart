import 'dart:io';

import 'package:flutter/material.dart';

import '../recovery.dart';
import '../ui/common.dart' show confirm, promptText;
import 'account.dart';
import 'catalog.dart';
import 'i18n.dart';
import 'library.dart';
import 'opener.dart';
import 'shell.dart';
import 'theme.dart';
import 'widgets.dart';

/// The files opened before, newest first: this device's, or the account's.
class FilesTab extends StatefulWidget {
  const FilesTab({super.key, required this.onShowTools});

  final VoidCallback onShowTools;

  @override
  State<FilesTab> createState() => _FilesTabState();
}

class _FilesTabState extends State<FilesTab> {
  var _filter = LibraryFilter.recent;
  final _search = TextEditingController();
  var _query = '';

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: Listenable.merge([
        Library.instance,
        Recovery.instance,
        AccountStore.instance,
      ]),
      builder: (context, _) {
        final query = _query.trim().toLowerCase();
        final files = Library.instance.entries
            .where((e) => matchesFilter(e, _filter))
            .where((e) => query.isEmpty || e.name.toLowerCase().contains(query))
            .toList();
        final jobs = query.isEmpty
            ? const <ToolJob>[]
            : [...featuredJobs, ...toolJobs]
                  .where((j) => score(query, j.label, [j.english]) > 0)
                  .take(4)
                  .toList();
        final recovered = Recovery.instance.pending;

        return RefreshIndicator(
          onRefresh: Library.instance.refresh,
          child: CustomScrollView(
            slivers: [
              const SliverToBoxAdapter(child: ShellHeader(title: 'OnePDF')),
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(16, 4, 16, 0),
                  child: TextField(
                    controller: _search,
                    onChanged: (value) => setState(() => _query = value),
                    textInputAction: TextInputAction.search,
                    decoration: InputDecoration(
                      hintText: t('Search files or tools'),
                      prefixIcon: const Icon(Icons.search_rounded),
                      suffixIcon: _query.isEmpty
                          ? null
                          : IconButton(
                              tooltip: t('Clear'),
                              icon: const Icon(Icons.close_rounded),
                              onPressed: () => setState(() {
                                _search.clear();
                                _query = '';
                              }),
                            ),
                      border: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(28),
                      ),
                      enabledBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(28),
                        borderSide: BorderSide(color: Palette.of(context).n300),
                      ),
                    ),
                  ),
                ),
              ),
              SliverToBoxAdapter(child: _filters()),
              if (jobs.isNotEmpty)
                SliverPadding(
                  padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
                  sliver: SliverToBoxAdapter(
                    child: TileGrid(
                      children: [
                        for (final job in jobs)
                          RowTile(
                            icon: job.icon,
                            label: job.label,
                            onTap: () => job.input == Input.none
                                ? widget.onShowTools()
                                : Opener.runJob(context, job),
                          ),
                      ],
                    ),
                  ),
                ),
              for (final snapshot in recovered)
                SliverToBoxAdapter(child: _RecoveryCard(snapshot: snapshot)),
              if (files.isEmpty)
                SliverFillRemaining(
                  hasScrollBody: false,
                  child: _Empty(filter: _filter, searching: query.isNotEmpty),
                )
              else
                SliverPadding(
                  padding: const EdgeInsets.fromLTRB(8, 4, 8, 24),
                  sliver: SliverList.builder(
                    itemCount: files.length,
                    itemBuilder: (context, index) => _FileRow(entry: files[index]),
                  ),
                ),
            ],
          ),
        );
      },
    );
  }

  Widget _filters() {
    String label(LibraryFilter filter) => switch (filter) {
      LibraryFilter.recent => t('Recent'),
      LibraryFilter.starred => t('Starred'),
      LibraryFilter.scanned => t('Scans'),
      LibraryFilter.signed => t('Signed'),
    };
    return SizedBox(
      height: 64,
      child: ListView(
        scrollDirection: Axis.horizontal,
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
        children: [
          for (final filter in LibraryFilter.values) ...[
            ChoiceChip(
              label: Text(label(filter)),
              selected: _filter == filter,
              onSelected: (_) => setState(() => _filter = filter),
            ),
            const SizedBox(width: 8),
          ],
        ],
      ),
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty({required this.filter, required this.searching});

  final LibraryFilter filter;
  final bool searching;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    final (icon, title) = searching
        ? (Icons.search_off_rounded, t('No matches.'))
        : switch (filter) {
            LibraryFilter.recent => (Icons.schedule_rounded, t('No files yet')),
            LibraryFilter.starred => (Icons.star_outline_rounded, t('No starred files')),
            LibraryFilter.scanned => (Icons.document_scanner_outlined, t('No scans')),
            LibraryFilter.signed => (Icons.draw_outlined, t('No signed files')),
          };
    return Padding(
      padding: const EdgeInsets.fromLTRB(24, 32, 24, 48),
      child: Column(
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          Container(
            width: 64,
            height: 64,
            decoration: BoxDecoration(
              color: p.accent100,
              borderRadius: BorderRadius.circular(18),
            ),
            child: Icon(icon, size: 30, color: p.accent700),
          ),
          const SizedBox(height: 16),
          Text(
            title,
            style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w700),
          ),
          if (filter == LibraryFilter.recent && !searching) ...[
            const SizedBox(height: 20),
            FilledButton.icon(
              onPressed: () => Opener.openPicked(context),
              icon: const Icon(Icons.file_upload_outlined, size: 20),
              label: Text(t('Open a PDF')),
            ),
          ],
        ],
      ),
    );
  }
}

class _FileRow extends StatelessWidget {
  const _FileRow({required this.entry});

  final LibraryEntry entry;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    final facts = [
      whenOpened(entry.openedAt),
      if (entry.pages > 0) tn('{n} page', '{n} pages', entry.pages),
      sizeOf(entry.size),
    ].join(' · ');
    return InkWell(
      borderRadius: BorderRadius.circular(16),
      onTap: () => Opener.openEntry(context, entry),
      onLongPress: () => _menu(context),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(8, 8, 0, 8),
        child: Row(
          children: [
            _Thumb(entry: entry),
            const SizedBox(width: 14),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    entry.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(fontSize: 16, fontWeight: FontWeight.w600),
                  ),
                  const SizedBox(height: 3),
                  Row(
                    children: [
                      if (entry.cloud != null) ...[
                        _CloudMark(entry: entry),
                        const SizedBox(width: 6),
                      ],
                      Flexible(
                        child: Text(
                          facts,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(fontSize: 13, color: p.n700),
                        ),
                      ),
                    ],
                  ),
                ],
              ),
            ),
            IconButton(
              tooltip: entry.starred ? t('Unstar') : t('Star'),
              icon: Icon(
                entry.starred ? Icons.star_rounded : Icons.star_outline_rounded,
                color: entry.starred ? p.accent : p.n600,
              ),
              onPressed: () =>
                  Library.instance.setStarred(entry.id, !entry.starred),
            ),
            IconButton(
              tooltip: t('More'),
              icon: Icon(Icons.more_vert_rounded, color: p.n700),
              onPressed: () => _menu(context),
            ),
          ],
        ),
      ),
    );
  }

  Future<void> _menu(BuildContext context) async {
    final inAccount = entry.owner != null && entry.cloud != null;
    final choice = await showModalBottomSheet<String>(
      context: context,
      builder: (context) => SafeArea(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(24, 0, 24, 8),
              child: Text(
                entry.name,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                textAlign: TextAlign.center,
                style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 16),
              ),
            ),
            if (entry.cloudProblem != null)
              Padding(
                padding: const EdgeInsets.fromLTRB(24, 0, 24, 8),
                child: Text(
                  entry.cloudProblem!,
                  textAlign: TextAlign.center,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              ),
            ListTile(
              leading: const Icon(Icons.open_in_new_rounded),
              title: Text(t('Open')),
              onTap: () => Navigator.pop(context, 'open'),
            ),
            ListTile(
              leading: const Icon(Icons.drive_file_rename_outline_rounded),
              title: Text(t('Rename')),
              onTap: () => Navigator.pop(context, 'rename'),
            ),
            ListTile(
              leading: Icon(
                entry.starred ? Icons.star_rounded : Icons.star_outline_rounded,
              ),
              title: Text(entry.starred ? t('Unstar') : t('Star')),
              onTap: () => Navigator.pop(context, 'star'),
            ),
            ListTile(
              leading: Icon(
                Icons.delete_outline_rounded,
                color: Theme.of(context).colorScheme.error,
              ),
              title: Text(
                inAccount ? t('Delete from account') : t('Remove'),
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
              onTap: () => Navigator.pop(context, 'delete'),
            ),
          ],
        ),
      ),
    );
    if (!context.mounted || choice == null) return;
    switch (choice) {
      case 'open':
        await Opener.openEntry(context, entry);
      case 'rename':
        final name = await promptText(
          context,
          title: t('Rename'),
          initial: entry.name.replaceAll(RegExp(r'\.pdf$', caseSensitive: false), ''),
        );
        if (name != null && name.trim().isNotEmpty) {
          await Library.instance.rename(entry.id, name);
        }
      case 'star':
        await Library.instance.setStarred(entry.id, !entry.starred);
      case 'delete':
        if (inAccount &&
            !await confirm(
              context,
              title: t('Delete {name}?', {'name': entry.name}),
              confirmLabel: t('Delete'),
              destructive: true,
            )) {
          return;
        }
        final done = await Library.instance.forget(entry.id);
        if (!done && context.mounted) {
          toast(context, t('No connection'));
        }
    }
  }
}

class _CloudMark extends StatelessWidget {
  const _CloudMark({required this.entry});

  final LibraryEntry entry;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    final (icon, color, tip) = switch (entry.cloud!) {
      CloudState.saved => (Icons.cloud_done_outlined, p.sage800, t('In your account')),
      CloudState.saving => (Icons.cloud_upload_outlined, p.n600, t('Saving to your account…')),
      CloudState.failed => (
        Icons.cloud_off_outlined,
        Theme.of(context).colorScheme.error,
        entry.cloudProblem ?? t('Not uploaded yet'),
      ),
    };
    return Tooltip(message: tip, child: Icon(icon, size: 16, color: color));
  }
}

class _Thumb extends StatefulWidget {
  const _Thumb({required this.entry});

  final LibraryEntry entry;

  @override
  State<_Thumb> createState() => _ThumbState();
}

class _ThumbState extends State<_Thumb> {
  File? _file;
  int _stamp = 0;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(_Thumb old) {
    super.didUpdateWidget(old);
    if (old.entry.id != widget.entry.id || _file == null) _load();
  }

  Future<void> _load() async {
    final file = await Library.instance.thumbnailOf(widget.entry.id);
    if (!mounted) return;
    final stamp = file == null ? 0 : (await file.lastModified()).millisecondsSinceEpoch;
    if (!mounted) return;
    setState(() {
      _file = file;
      _stamp = stamp;
    });
  }

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Container(
      width: 48,
      height: 60,
      decoration: BoxDecoration(
        color: p.n100,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: p.n300),
      ),
      clipBehavior: Clip.antiAlias,
      child: _file == null
          ? Icon(Icons.picture_as_pdf_outlined, color: p.accent700, size: 24)
          : Image.file(
              _file!,
              key: ValueKey('${_file!.path}$_stamp'),
              fit: BoxFit.cover,
              alignment: Alignment.topCenter,
              errorBuilder: (_, _, _) =>
                  Icon(Icons.picture_as_pdf_outlined, color: p.accent700),
            ),
    );
  }
}

class _RecoveryCard extends StatelessWidget {
  const _RecoveryCard({required this.snapshot});

  final RecoverySnapshot snapshot;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
      child: Material(
        color: p.accent100,
        borderRadius: BorderRadius.circular(16),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 10, 6, 10),
          child: Row(
            children: [
              Icon(Icons.restore_rounded, color: p.accent700),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(t('Unsaved work'), style: TextStyle(fontSize: 13, color: p.accent800)),
                    Text(
                      snapshot.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontWeight: FontWeight.w600),
                    ),
                  ],
                ),
              ),
              TextButton(
                onPressed: () => Recovery.instance.discard(snapshot),
                child: Text(t('Discard')),
              ),
              FilledButton(
                onPressed: () async {
                  final bytes = await Recovery.instance.restore(snapshot);
                  if (!context.mounted) return;
                  if (bytes == null) {
                    toast(context, t('That copy couldn’t be restored.'));
                    return;
                  }
                  await Opener.openBytes(
                    context,
                    bytes,
                    snapshot.name,
                    recoveredFrom: snapshot.id,
                  );
                },
                child: Text(t('Restore')),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
