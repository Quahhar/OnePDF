import 'package:flutter/material.dart';

import '../../rust/api/pdf_canvas.dart' as pdf;
import '../../session.dart';
import '../common.dart';

/// Optional-content layers, the tag tree, and the alt text a screen reader
/// reads. The structure session keeps its own undo stack, like forms.
class AccessibilityPanel extends StatefulWidget {
  const AccessibilityPanel({super.key, required this.session});

  final PdfSession session;

  @override
  State<AccessibilityPanel> createState() => _AccessibilityPanelState();
}

class _AccessibilityPanelState extends State<AccessibilityPanel> {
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
          title: const Text('Layers & structure'),
          bottom: const TabBar(
            tabs: [
              Tab(text: 'Layers'),
              Tab(text: 'Tags'),
              Tab(text: 'Content'),
            ],
          ),
          actions: [
            IconButton(
              icon: const Icon(Icons.undo),
              tooltip: 'Undo structure edit',
              onPressed: () => _run(() => guardSync(
                    context,
                    () => pdf.undoPdfStructure(id: widget.session.id),
                  )),
            ),
            IconButton(
              icon: const Icon(Icons.redo),
              tooltip: 'Redo structure edit',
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
      return const EmptyState(
        'This document has no optional-content layers.',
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
      return const EmptyState(
        'This document is not tagged, so there is no reading structure to edit.',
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
          trailing: node.editable ? const Icon(Icons.edit_outlined) : null,
          onTap: node.editable
              ? () async {
                  final alt = await promptText(
                    context,
                    title: 'Alt text',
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
                }
              : null,
        );
      },
    );
  }

  Widget _content(BuildContext context) {
    final content = pdf.pdfStructuredContent(id: widget.session.id);
    if (content.isEmpty) {
      return const EmptyState(
        'Nothing on these pages carries structured content.',
        icon: Icons.text_fields,
      );
    }
    return ListView.builder(
      itemCount: content.length,
      itemBuilder: (context, index) {
        final item = content[index];
        return ListTile(
          dense: true,
          leading: Text('${item.pageIndex + 1}'),
          title: Text('${item.kind.name} · reading order ${item.readingIndex}'),
          subtitle: Text(item.altText ?? item.resourceName ?? '—'),
          onTap: () async {
            final alt = await promptText(
              context,
              title: 'Alt text',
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
          },
        );
      },
    );
  }
}
