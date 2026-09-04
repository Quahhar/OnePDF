import 'package:flutter/material.dart';

import '../../rust/api/pdf_canvas.dart' as pdf;
import '../../session.dart';
import '../common.dart';

/// Bookmarks and named destinations — the document's navigation.
class OutlinePanel extends StatefulWidget {
  const OutlinePanel({super.key, required this.session, required this.onGoToPage});

  final PdfSession session;
  final ValueChanged<int> onGoToPage;

  @override
  State<OutlinePanel> createState() => _OutlinePanelState();
}

class _OutlinePanelState extends State<OutlinePanel> {
  @override
  Widget build(BuildContext context) {
    return DefaultTabController(
      length: 2,
      child: Scaffold(
        appBar: AppBar(
          title: const Text('Navigation'),
          bottom: const TabBar(
            tabs: [Tab(text: 'Bookmarks'), Tab(text: 'Destinations')],
          ),
        ),
        body: TabBarView(children: [_bookmarks(context), _destinations(context)]),
      ),
    );
  }

  Widget _bookmarks(BuildContext context) {
    final bookmarks = pdf.pdfBookmarks(id: widget.session.id);
    return Scaffold(
      body: bookmarks.isEmpty
          ? const EmptyState('No bookmarks yet.', icon: Icons.bookmark_border)
          : ListView.builder(
              itemCount: bookmarks.length,
              itemBuilder: (context, index) {
                final bookmark = bookmarks[index];
                final depth = _depth(bookmarks, bookmark);
                return ListTile(
                  contentPadding: EdgeInsets.only(left: 16.0 + depth * 20, right: 8),
                  leading: const Icon(Icons.bookmark_outline),
                  title: Text(bookmark.title),
                  subtitle: Text(_targetLabel(bookmark.target)),
                  onTap: () {
                    final page = bookmark.target?.pageIndex;
                    if (page != null) widget.onGoToPage(page);
                  },
                  trailing: PopupMenuButton<String>(
                    onSelected: (value) => _bookmarkAction(context, value, bookmark),
                    itemBuilder: (context) => const [
                      PopupMenuItem(value: 'rename', child: Text('Rename…')),
                      PopupMenuItem(value: 'target', child: Text('Set page…')),
                      PopupMenuItem(value: 'toggle', child: Text('Open/close')),
                      PopupMenuItem(value: 'delete', child: Text('Delete')),
                    ],
                  ),
                );
              },
            ),
      floatingActionButton: FloatingActionButton.extended(
        onPressed: () async {
          final title = await promptText(context, title: 'Bookmark title');
          if (title == null || title.isEmpty || !context.mounted) return;
          guardSync(
            context,
            () => pdf.addPdfBookmark(
              id: widget.session.id,
              siblingIndex: bookmarks.length,
              title: title,
              target: const pdf.TitanPdfLinkTarget(pageIndex: 0),
              open: true,
            ),
          );
          setState(() {});
        },
        icon: const Icon(Icons.add),
        label: const Text('Bookmark'),
      ),
    );
  }

  Future<void> _bookmarkAction(
    BuildContext context,
    String action,
    pdf.TitanPdfBookmark bookmark,
  ) async {
    switch (action) {
      case 'rename':
        final title = await promptText(
          context,
          title: 'Rename',
          initial: bookmark.title,
        );
        if (title == null || !context.mounted) return;
        guardSync(
          context,
          () => pdf.renamePdfBookmark(
            id: widget.session.id,
            bookmarkId: bookmark.id,
            title: title,
          ),
        );
      case 'target':
        final page = await promptText(
          context,
          title: 'Page number',
          initial: '${(bookmark.target?.pageIndex ?? 0) + 1}',
          keyboardType: TextInputType.number,
        );
        final parsed = int.tryParse(page ?? '');
        if (parsed == null || !context.mounted) return;
        guardSync(
          context,
          () => pdf.setPdfBookmarkTarget(
            id: widget.session.id,
            bookmarkId: bookmark.id,
            target: pdf.TitanPdfLinkTarget(pageIndex: parsed - 1),
          ),
        );
      case 'toggle':
        guardSync(
          context,
          () => pdf.setPdfBookmarkOpen(
            id: widget.session.id,
            bookmarkId: bookmark.id,
            open: !bookmark.open,
          ),
        );
      case 'delete':
        guardSync(
          context,
          () => pdf.deletePdfBookmark(
            id: widget.session.id,
            bookmarkId: bookmark.id,
          ),
        );
    }
    widget.session.invalidate();
    if (mounted) setState(() {});
  }

  Widget _destinations(BuildContext context) {
    final destinations = pdf.pdfNamedDestinations(id: widget.session.id);
    return Scaffold(
      body: destinations.isEmpty
          ? const EmptyState('No named destinations.', icon: Icons.place_outlined)
          : ListView.builder(
              itemCount: destinations.length,
              itemBuilder: (context, index) {
                final destination = destinations[index];
                return ListTile(
                  leading: const Icon(Icons.place_outlined),
                  title: Text(destination.name),
                  subtitle: Text(
                    destination.pageIndex == null
                        ? 'unresolved'
                        : 'Page ${destination.pageIndex! + 1}',
                  ),
                  onTap: () {
                    final page = destination.pageIndex;
                    if (page != null) widget.onGoToPage(page);
                  },
                  trailing: IconButton(
                    icon: const Icon(Icons.delete_outline),
                    onPressed: () {
                      guardSync(
                        context,
                        () => pdf.deletePdfNamedDestination(
                          id: widget.session.id,
                          name: destination.name,
                        ),
                      );
                      widget.session.invalidate();
                      setState(() {});
                    },
                  ),
                );
              },
            ),
      floatingActionButton: FloatingActionButton.extended(
        onPressed: () async {
          final name = await promptText(context, title: 'Destination name');
          if (name == null || name.isEmpty || !context.mounted) return;
          guardSync(
            context,
            () => pdf.addPdfNamedDestination(
              id: widget.session.id,
              name: name,
              pageIndex: 0,
            ),
          );
          widget.session.invalidate();
          setState(() {});
        },
        icon: const Icon(Icons.add),
        label: const Text('Destination'),
      ),
    );
  }

  static int _depth(List<pdf.TitanPdfBookmark> all, pdf.TitanPdfBookmark bookmark) {
    var depth = 0;
    var parent = bookmark.parentId;
    while (parent != null && depth < 8) {
      depth++;
      parent = all.where((item) => item.id == parent).firstOrNull?.parentId;
    }
    return depth;
  }

  static String _targetLabel(pdf.TitanPdfLinkTarget? target) {
    if (target == null) return 'no target';
    if (target.url != null) return target.url!;
    if (target.pageIndex != null) return 'Page ${target.pageIndex! + 1}';
    return target.namedDestination ?? 'no target';
  }
}

extension _FirstOrNull<T> on Iterable<T> {
  T? get firstOrNull => isEmpty ? null : first;
}
