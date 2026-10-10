import 'package:flutter/material.dart';

import '../../rust/api/pdf_canvas.dart' as pdf;
import '../../session.dart';
import '../common.dart';
import '../../app/i18n.dart';

/// Optional-content layers, the tag tree, and the alt text a screen reader
/// reads. The structure session keeps its own undo stack, like forms.
class AccessibilityPanel extends StatefulWidget {
  const AccessibilityPanel({super.key, required this.session});

  final PdfSession session;

  @override
  State<AccessibilityPanel> createState() => _AccessibilityPanelState();
}

class _AccessibilityPanelState extends State<AccessibilityPanel> {
  /// Which page's reading order is being edited.
  ///
  /// `setPdfPageReadingOrder` takes a whole page's content at once: it must
  /// contain every meaningful operation on the page exactly once, so the
  /// Content tab works a page at a time rather than showing the document flat.
  int _contentPage = 0;

  void _run(VoidCallback action) {
    action();
    widget.session.invalidate();
    setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    return DefaultTabController(
      length: 3,
      child: Scaffold(
        appBar: AppBar(
          title: Text(t('Accessibility')),
          bottom: TabBar(
            tabs: [
              Tab(text: t('Layers')),
              Tab(text: t('Tags')),
              Tab(text: t('Content')),
            ],
          ),
          actions: [
            IconButton(
              icon: const Icon(Icons.undo),
              tooltip: t('Undo structure edit'),
              onPressed: () => _run(() => guardSync(
                    context,
                    () => pdf.undoPdfStructure(id: widget.session.id),
                  )),
            ),
            IconButton(
              icon: const Icon(Icons.redo),
              tooltip: t('Redo structure edit'),
              onPressed: () => _run(() => guardSync(
                    context,
                    () => pdf.redoPdfStructure(id: widget.session.id),
                  )),
            ),
          ],
        ),
        body: TabBarView(
          children: [_layers(context), _tags(context), _content(context)],
        ),
      ),
    );
  }

  Widget _layers(BuildContext context) {
    final layers = pdf.pdfLayers(id: widget.session.id);
    if (layers.isEmpty) {
      return EmptyState(
        t('No layers'),
        icon: Icons.layers_outlined,
      );
    }
    return ListView(
      children: [
        for (final layer in layers)
          SwitchListTile(
            title: Text(layer.name),
            subtitle: Text(layer.locked ? 'locked' : 'visible in the viewer'),
            value: layer.visible,
            onChanged: layer.locked
                ? null
                : (visible) => _run(() => guardSync(
                      context,
                      () => pdf.setPdfLayerVisible(
                        id: widget.session.id,
                        layerId: layer.id,
                        visible: visible,
                      ),
                    )),
          ),
      ],
    );
  }

  Widget _tags(BuildContext context) {
    final nodes = pdf.pdfStructureNodes(id: widget.session.id);
    if (nodes.isEmpty) {
      return EmptyState(
        t('Not tagged'),
        icon: Icons.account_tree_outlined,
      );
    }
    return ListView.builder(
      itemCount: nodes.length,
      itemBuilder: (context, index) {
        final node = nodes[index];
        return ListTile(
          leading: const Icon(Icons.account_tree_outlined),
          title: Text('${node.role} · ${node.mappedRole}'),
          subtitle: Text(
            node.altText ?? node.actualText ?? node.title ?? 'no alt text',
          ),
          trailing: node.editable
              ? PopupMenuButton<String>(
                  onSelected: (value) => _tagAction(value, nodes, node),
                  itemBuilder: (context) => [
                    PopupMenuItem(
                      value: 'alt',
                      child: Text(t('Alt text…')),
                    ),
                    // The tag tree is the order a screen reader announces
                    // structure in, and it was previously read-only.
                    if (node.siblingIndex > 0)
                      PopupMenuItem(
                        value: 'up',
                        child: Text(t('Move up')),
                      ),
                    if (!_isLastSibling(nodes, node))
                      PopupMenuItem(
                        value: 'down',
                        child: Text(t('Move down')),
                      ),
                  ],
                )
              : null,
          onTap: node.editable ? () => _tagAction('alt', nodes, node) : null,
        );
      },
    );
  }

  Future<void> _tagAction(
    String action,
    List<pdf.TitanPdfStructureNode> nodes,
    pdf.TitanPdfStructureNode node,
  ) async {
    switch (action) {
      case 'alt':
        final alt = await promptText(
          context,
          title: t('Alt text'),
          initial: node.altText ?? '',
          multiline: true,
        );
        if (alt == null || !mounted) return;
        _run(() => guardSync(
              context,
              () => pdf.setPdfStructureNodeAltText(
                id: widget.session.id,
                nodeId: node.id,
                altText: alt.isEmpty ? null : alt,
              ),
            ));
      case 'up':
      case 'down':
        _run(() => guardSync(
              context,
              () => pdf.reorderPdfStructureNode(
                id: widget.session.id,
                nodeId: node.id,
                parentId: node.parentId,
                siblingIndex: node.siblingIndex + (action == 'up' ? -1 : 1),
              ),
            ));
    }
  }

  /// Whether anything follows this node under the same parent.
  static bool _isLastSibling(
    List<pdf.TitanPdfStructureNode> all,
    pdf.TitanPdfStructureNode node,
  ) => !all.any(
    (other) =>
        other.parentId == node.parentId &&
        other.siblingIndex > node.siblingIndex,
  );

  /// The order a screen reader will follow, and the alt text it will read.
  ///
  /// Drag a row to change the order. The engine is handed the page's complete
  /// list on every move rather than a "moved x to y" instruction, which is
  /// what its contract asks for and what makes a partial reorder impossible to
  /// express.
  Widget _content(BuildContext context) {
    final all = pdf.pdfStructuredContent(id: widget.session.id);
    if (all.isEmpty) {
      return EmptyState(
        t('No tagged content'),
        icon: Icons.text_fields,
      );
    }

    final pages = {for (final item in all) item.pageIndex}.toList()..sort();
    final page = pages.contains(_contentPage) ? _contentPage : pages.first;
    final items =
        [for (final item in all) if (item.pageIndex == page) item]
          ..sort((a, b) => a.readingIndex.compareTo(b.readingIndex));

    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
          child: Row(
            children: [
              const Icon(Icons.reorder, size: 18),
              const SizedBox(width: 12),
              const Spacer(),
              if (pages.length > 1)
                DropdownButton<int>(
                  value: page,
                  underline: const SizedBox.shrink(),
                  items: [
                    for (final index in pages)
                      DropdownMenuItem(
                        value: index,
                        child: Text(t('Page {n}', {'n': index + 1})),
                      ),
                  ],
                  onChanged: (value) =>
                      setState(() => _contentPage = value ?? page),
                ),
            ],
          ),
        ),
        const Divider(height: 1),
        Expanded(
          child: ReorderableListView.builder(
            itemCount: items.length,
            onReorderItem: (from, to) =>
                _reorderContent(page, items, from, to),
            itemBuilder: (context, index) {
              final item = items[index];
              return ListTile(
                key: ValueKey(item.id),
                dense: true,
                leading: Text('${index + 1}'),
                title: Text(item.kind.name),
                subtitle: Text(item.altText ?? item.resourceName ?? 'None'),
                trailing: const Icon(Icons.drag_handle),
                onTap: () => _editContentAltText(item),
              );
            },
          ),
        ),
      ],
    );
  }

  void _reorderContent(
    int page,
    List<pdf.TitanPdfStructuredContent> items,
    int from,
    int to,
  ) {
    final ids = [for (final item in items) item.id];
    // `onReorderItem` reports the destination already adjusted for the removal,
    // unlike the `onReorder` it replaced.
    ids.insert(to, ids.removeAt(from));
    _run(() => guardSync(
          context,
          () => pdf.setPdfPageReadingOrder(
            id: widget.session.id,
            pageIndex: page,
            contentIds: ids,
          ),
        ));
  }

  Future<void> _editContentAltText(pdf.TitanPdfStructuredContent item) async {
    final alt = await promptText(
      context,
      title: t('Alt text'),
      initial: item.altText ?? '',
      multiline: true,
    );
    if (alt == null || !mounted) return;
    _run(() => guardSync(
          context,
          () => pdf.setPdfContentAltText(
            id: widget.session.id,
            contentId: item.id,
            altText: alt.isEmpty ? null : alt,
          ),
        ));
  }
}
