import 'package:flutter/material.dart';

import '../../rust/api/pdf_canvas.dart' as pdf;
import '../../session.dart';
import '../common.dart';

/// Bookmarks and named destinations: the document's navigation.
class OutlinePanel extends StatefulWidget {
  const OutlinePanel({
    super.key,
    required this.session,
    required this.onGoToPage,
  });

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
            tabs: [
              Tab(text: 'Bookmarks'),
              Tab(text: 'Destinations'),
            ],
          ),
        ),
        body: TabBarView(
          children: [_bookmarks(context), _destinations(context)],
        ),
      ),
    );
  }

  Widget _bookmarks(BuildContext context) {
    final bookmarks = pdf.pdfBookmarks(id: widget.session.id);
    return Scaffold(
      body: bookmarks.isEmpty
          ? const EmptyState('No bookmarks yet.', icon: Icons.bookmark_border)
          : ListView.builder(
              // One row past the list, for the note at the top saying what
              // these are. They read like the page's own headings and are not:
              // deleting one takes the entry out of the contents and leaves
              // every word of the document where it was.
              itemCount: bookmarks.length + 1,
              itemBuilder: (context, index) {
                if (index == 0) {
                  return Padding(
                    padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
                    child: Text(
                      'Bookmarks are a table of contents: each one jumps to a '
                      'place in the document. Deleting one removes the entry, '
                      'not the text it points at. To change the words, close '
                      'this and tap them on the page.',
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  );
                }
                final bookmark = bookmarks[index - 1];
                final depth = _depth(bookmarks, bookmark);
                return ListTile(
                  contentPadding: EdgeInsets.only(
                    left: 16.0 + depth * 20,
                    right: 8,
                  ),
                  leading: const Icon(Icons.bookmark_outline),
                  title: Text(bookmark.title),
                  subtitle: Text(_targetLabel(bookmark.target)),
                  onTap: () {
                    final page = bookmark.target?.pageIndex;
                    if (page != null) widget.onGoToPage(page);
                  },
                  trailing: PopupMenuButton<String>(
                    onSelected: (value) =>
                        _bookmarkAction(context, value, bookmark),
                    itemBuilder: (context) => [
                      const PopupMenuItem(
                        value: 'rename',
                        child: Text('Rename…'),
                      ),
                      const PopupMenuItem(
                        value: 'target',
                        child: Text('Set page…'),
                      ),
                      const PopupMenuItem(
                        value: 'toggle',
                        child: Text('Open/close'),
                      ),
                      // An outline whose entries cannot be moved is an outline
                      // you have to delete and retype to reorder.
                      if (bookmark.siblingIndex > 0)
                        const PopupMenuItem(
                          value: 'up',
                          child: Text('Move up'),
                        ),
                      if (!_isLastSibling(bookmarks, bookmark))
                        const PopupMenuItem(
                          value: 'down',
                          child: Text('Move down'),
                        ),
                      const PopupMenuItem(
                        value: 'delete',
                        child: Text('Delete'),
                      ),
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
          widget.session.refreshAfterEdit();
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
      case 'up':
      case 'down':
        // Among its own siblings only: promoting an entry to another level is
        // a different gesture, and doing it by accident from a menu would be
        // worse than not offering it.
        guardSync(
          context,
          () => pdf.reorderPdfBookmark(
            id: widget.session.id,
            bookmarkId: bookmark.id,
            parentId: bookmark.parentId,
            siblingIndex: bookmark.siblingIndex + (action == 'up' ? -1 : 1),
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
    widget.session.refreshAfterEdit();
    if (mounted) setState(() {});
  }

  Widget _destinations(BuildContext context) {
    final destinations = pdf.pdfNamedDestinations(id: widget.session.id);
    return Scaffold(
      body: destinations.isEmpty
          ? const EmptyState(
              'No named destinations.',
              icon: Icons.place_outlined,
            )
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
                  trailing: PopupMenuButton<String>(
                    onSelected: (value) =>
                        _destinationAction(context, value, destination),
                    itemBuilder: (context) => const [
                      PopupMenuItem(value: 'rename', child: Text('Rename…')),
                      PopupMenuItem(value: 'page', child: Text('Set page…')),
                      PopupMenuItem(value: 'delete', child: Text('Delete')),
                    ],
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

  /// A named destination is referred to *by its name*, from links inside this
  /// document and from URLs outside it, so renaming one is the engine's job
  /// rather than a delete and an add, which would break every reference.
  Future<void> _destinationAction(
    BuildContext context,
    String action,
    pdf.TitanPdfNamedDestination destination,
  ) async {
    switch (action) {
      case 'rename':
        final name = await promptText(
          context,
          title: 'Rename destination',
          initial: destination.name,
        );
        if (name == null || name.isEmpty || !context.mounted) return;
        guardSync(
          context,
          () => pdf.renamePdfNamedDestination(
            id: widget.session.id,
            oldName: destination.name,
            newName: name,
          ),
        );
      case 'page':
        final page = await promptText(
          context,
          title: 'Page number',
          initial: '${(destination.pageIndex ?? 0) + 1}',
          keyboardType: TextInputType.number,
        );
        final parsed = int.tryParse(page ?? '');
        if (parsed == null || !context.mounted) return;
        guardSync(
          context,
          () => pdf.setPdfNamedDestinationPage(
            id: widget.session.id,
            name: destination.name,
            pageIndex: parsed - 1,
          ),
        );
      case 'delete':
        guardSync(
          context,
          () => pdf.deletePdfNamedDestination(
            id: widget.session.id,
            name: destination.name,
          ),
        );
    }
    widget.session.invalidate();
    if (mounted) setState(() {});
  }

  /// Whether anything follows this bookmark under the same parent.
  static bool _isLastSibling(
    List<pdf.TitanPdfBookmark> all,
    pdf.TitanPdfBookmark bookmark,
  ) => !all.any(
    (other) =>
        other.parentId == bookmark.parentId &&
        other.siblingIndex > bookmark.siblingIndex,
  );

  static int _depth(
    List<pdf.TitanPdfBookmark> all,
    pdf.TitanPdfBookmark bookmark,
  ) {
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
