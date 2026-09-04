import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../ads.dart';
import '../billing.dart';
import '../files.dart';
import '../rust/api/document.dart' as doc;
import '../rust/api/pdf_canvas.dart' as pdf;
import '../session.dart';
import 'common.dart';
import 'inspector.dart';
import 'page_canvas.dart';
import 'panels/accessibility_panel.dart';
import 'panels/document_panel.dart';
import 'panels/forms_panel.dart';
import 'panels/ocr_panel.dart';
import 'panels/outline_panel.dart';
import 'panels/pages_panel.dart';
import 'panels/search_panel.dart';
import 'panels/security_panel.dart';
import 'paywall.dart';
import 'settings_screen.dart';
import 'tools.dart';

/// The editor.
///
/// A page view, a tool rail, a properties sheet and a tool centre — and under
/// all of it exactly one open document in the engine. No PDF knowledge lives
/// on this side of the bridge: every action below is one call.
class EditorScreen extends StatefulWidget {
  const EditorScreen({super.key, required this.session});

  final PdfSession session;

  @override
  State<EditorScreen> createState() => _EditorScreenState();
}

class _EditorScreenState extends State<EditorScreen> {
  late PdfSession _session = widget.session;
  final _pageController = PageController();

  Tool _tool = Tool.select;
  Set<int> _selection = {};
  int _pageIndex = 0;
  bool _showThumbnails = false;
  bool _showOutlines = true;

  Color _color = const Color(0xFFFFEB3B);
  double _strokeWidth = 3;
  double _fontSize = 12;

  final List<doc.TitanPdfRedactionRegion> _redactions = [];

  @override
  void initState() {
    super.initState();
    _session.addListener(_onSession);
    Ads.preloadInterstitial();
  }

  void _onSession() {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    _session.removeListener(_onSession);
    _session.dispose();
    _pageController.dispose();
    super.dispose();
  }

  pdf.TitanPdfAnnotationStyle get _annotationStyle => pdf.TitanPdfAnnotationStyle(
    color: fromColor(_color),
    opacity: 1,
    borderWidth: _strokeWidth,
    fontSize: _fontSize,
  );

  // ------------------------------------------------------------- document

  /// Swap in a document produced by a bytes-to-bytes operation — merge, crop,
  /// optimise, redact, security. The old session is closed and a new one opened
  /// so the engine, not this screen, stays the source of truth.
  Future<void> _replaceBytes(Uint8List bytes, String reason) async {
    final name = _session.fileName;
    final password = _session.password;
    final replacement = await guard(
      context,
      () => PdfSession.open(bytes, name, password: password),
    );
    if (replacement == null || !mounted) return;
    final old = _session;
    old.removeListener(_onSession);
    setState(() {
      _session = replacement..addListener(_onSession);
      _selection = {};
      _redactions.clear();
    });
    old.dispose();
    if (mounted) {
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(reason)));
    }
  }

  Future<void> _save() async {
    final encoded = await guard(context, _session.encode);
    if (encoded == null || !mounted) return;

    if (_session.refusals.isNotEmpty) {
      final proceed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const Text('The engine refused part of this save'),
          content: SingleChildScrollView(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final refusal in _session.refusals)
                  ListTile(
                    leading: Icon(
                      refusal.blocking ? Icons.block : Icons.info_outline,
                    ),
                    title: Text(refusal.message),
                    subtitle: Text(refusal.subject ?? refusal.slug),
                  ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            if (!_session.refusals.any((refusal) => refusal.blocking))
              FilledButton(
                onPressed: () => Navigator.pop(context, true),
                child: const Text('Save anyway'),
              ),
          ],
        ),
      );
      if (proceed != true) return;
    }

    final path = await Files.save(_session.fileName, encoded.bytes);
    if (path == null) return;
    await _session.confirmSaved(encoded.revision);
    await Ads.onTaskFinished();
    if (mounted) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Saved ${_session.fileName}')));
    }
  }

  // ---------------------------------------------------------------- editing

  void _apply(pdf.TitanPdfCanvasEditOutcome Function() call) {
    final outcome = guardSync(context, call);
    if (outcome != null) _session.applyOutcome(outcome);
  }

  Future<void> _onGesture(Tool tool, PageGesture gesture) async {
    final page = _pageIndex;
    final rect = gesture.rect;
    final bounds = rect == null
        ? null
        : pdf.TitanPdfCanvasBounds(
            left: rect.left,
            top: rect.top,
            width: rect.width,
            height: rect.height,
          );

    switch (tool) {
      case Tool.text:
        final text = await promptText(context, title: 'Text', multiline: true);
        if (text == null || text.isEmpty || !mounted || bounds == null) return;
        if (!pdf.pdfCanWriteText(id: _session.id, text: text)) {
          final font = await Files.pickFont();
          if (font == null || !mounted) return;
          await guard(
            context,
            () => pdf.registerPdfFont(id: _session.id, bytes: font.bytes),
          );
          if (!mounted) return;
        }
        _apply(
          () => pdf.addPdfCanvasText(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            text: text,
            fontSize: _fontSize,
            rotationDegrees: 0,
          ),
        );

      case Tool.textBox:
        final text = await promptText(context, title: 'Text box', multiline: true);
        if (text == null || !mounted || bounds == null) return;
        _apply(
          () => pdf.addPdfCanvasTextBox(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            text: text,
            callout: const [],
            style: _annotationStyle,
            author: 'Me',
          ),
        );

      case Tool.ink:
        _apply(
          () => pdf.addPdfCanvasInk(
            id: _session.id,
            pageIndex: page,
            strokes: [
              for (final stroke in gesture.strokes)
                [
                  for (final point in stroke)
                    pdf.TitanPdfCanvasPoint(x: point.dx, y: point.dy),
                ],
            ],
            width: _strokeWidth,
            color: fromColor(_color),
          ),
        );

      case Tool.highlight:
      case Tool.underline:
      case Tool.strikeOut:
      case Tool.squiggly:
        if (bounds == null) return;
        _apply(
          () => pdf.addPdfCanvasMarkup(
            id: _session.id,
            pageIndex: page,
            kind: switch (tool) {
              Tool.underline => pdf.TitanPdfMarkupKind.underline,
              Tool.strikeOut => pdf.TitanPdfMarkupKind.strikeOut,
              Tool.squiggly => pdf.TitanPdfMarkupKind.squiggly,
              _ => pdf.TitanPdfMarkupKind.highlight,
            },
            regions: [bounds],
            style: _annotationStyle,
            contents: '',
            author: 'Me',
          ),
        );

      case Tool.note:
        final point = gesture.point;
        if (point == null) return;
        final contents = await promptText(
          context,
          title: 'Note',
          multiline: true,
        );
        if (contents == null || !mounted) return;
        _apply(
          () => pdf.addPdfCanvasNote(
            id: _session.id,
            pageIndex: page,
            at: pdf.TitanPdfCanvasPoint(x: point.dx, y: point.dy),
            style: _annotationStyle,
            contents: contents,
            author: 'Me',
          ),
        );

      case Tool.rectangle:
      case Tool.ellipse:
      case Tool.line:
      case Tool.arrow:
        if (rect == null) return;
        _apply(
          () => pdf.addPdfCanvasShape(
            id: _session.id,
            pageIndex: page,
            kind: switch (tool) {
              Tool.ellipse => pdf.TitanPdfShapeKind.ellipse,
              Tool.line => pdf.TitanPdfShapeKind.line,
              Tool.arrow => pdf.TitanPdfShapeKind.arrow,
              _ => pdf.TitanPdfShapeKind.rectangle,
            },
            from: pdf.TitanPdfCanvasPoint(x: rect.left, y: rect.top),
            to: pdf.TitanPdfCanvasPoint(x: rect.right, y: rect.bottom),
            style: _annotationStyle,
            contents: '',
            author: 'Me',
          ),
        );

      case Tool.polygon:
        final points = gesture.strokes.isEmpty ? null : gesture.strokes.first;
        if (points == null || points.length < 2) return;
        _apply(
          () => pdf.addPdfCanvasPolygon(
            id: _session.id,
            pageIndex: page,
            closed: true,
            points: [
              for (final point in points)
                pdf.TitanPdfCanvasPoint(x: point.dx, y: point.dy),
            ],
            style: _annotationStyle,
            contents: '',
            author: 'Me',
          ),
        );

      case Tool.stamp:
        if (bounds == null) return;
        final label = await promptText(
          context,
          title: 'Stamp',
          initial: 'Approved',
        );
        if (label == null || label.isEmpty || !mounted) return;
        _apply(
          () => pdf.addPdfCanvasStamp(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            label: label,
            style: _annotationStyle,
            author: 'Me',
          ),
        );

      case Tool.image:
        if (bounds == null) return;
        final picked = await Files.pickImage();
        if (picked == null || !mounted) return;
        final outcome = await guard(
          context,
          () => pdf.addPdfCanvasImage(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            bytes: picked.bytes,
            rotationDegrees: 0,
          ),
        );
        if (outcome != null) _session.applyOutcome(outcome);

      case Tool.link:
        if (bounds == null) return;
        final url = await promptText(
          context,
          title: 'Link URL',
          hint: 'https://…',
        );
        if (url == null || url.isEmpty || !mounted) return;
        _apply(
          () => pdf.addPdfCanvasUrlLink(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            url: url,
          ),
        );

      case Tool.redact:
        if (rect == null) return;
        setState(() {
          _redactions.add(
            doc.TitanPdfRedactionRegion(
              pageIndex: page,
              left: rect.left,
              top: rect.top,
              width: rect.width,
              height: rect.height,
            ),
          );
        });
        if (!mounted) return;
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text('${_redactions.length} regions marked'),
            action: SnackBarAction(
              label: 'Apply',
              onPressed: () => _openPanel(_Panel.protect),
            ),
          ),
        );

      case Tool.select:
        break;
    }
  }

  void _move(Offset delta) {
    if (_selection.isEmpty) return;
    final outcome = guardSync(
      context,
      () => pdf.snapPdfCanvasElements(
        id: _session.id,
        elementIds: _selection.toList(),
        deltaX: delta.dx,
        deltaY: delta.dy,
        tolerance: 4,
      ),
    );
    if (outcome != null) _session.applyBatch(outcome);
  }

  // ----------------------------------------------------------------- panels

  Future<void> _openPanel(_Panel panel) async {
    if (panel.isPro && !await requirePro(context)) return;
    if (!mounted) return;
    final widgetBuilder = switch (panel) {
      _Panel.pages => (BuildContext context) =>
          PagesPanel(session: _session, onReplaceBytes: _replaceBytes),
      _Panel.comment => (BuildContext context) => _CommentsPanel(
        session: _session,
        onGoToPage: _goToPage,
        onSelect: (id, page) {
          _goToPage(page);
          setState(() => _selection = {id});
        },
      ),
      _Panel.forms => (BuildContext context) => FormsPanel(session: _session),
      _Panel.navigation => (BuildContext context) =>
          OutlinePanel(session: _session, onGoToPage: _goToPage),
      _Panel.document => (BuildContext context) =>
          DocumentPanel(session: _session, onReplaceBytes: _replaceBytes),
      _Panel.protect => (BuildContext context) => SecurityPanel(
        session: _session,
        onReplaceBytes: _replaceBytes,
        redactionRegions: _redactions,
      ),
      _Panel.accessibility => (BuildContext context) =>
          AccessibilityPanel(session: _session),
      _Panel.ocr => (BuildContext context) => OcrPanel(session: _session),
      _Panel.search => (BuildContext context) =>
          SearchPanel(session: _session, onGoToPage: _goToPage),
    };
    if (!mounted) return;
    await Navigator.of(context).push(
      MaterialPageRoute(builder: widgetBuilder),
    );
    if (mounted) setState(() {});
  }

  void _goToPage(int index) {
    if (index < 0 || index >= _session.pageCount) return;
    setState(() => _pageIndex = index);
    if (_pageController.hasClients) {
      _pageController.jumpToPage(index);
    }
  }

  void _openToolCentre() {
    showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      builder: (context) => SafeArea(
        child: GridView.count(
          shrinkWrap: true,
          crossAxisCount: 3,
          padding: const EdgeInsets.all(16),
          children: [
            for (final panel in _Panel.values)
              InkWell(
                onTap: () {
                  Navigator.pop(context);
                  _openPanel(panel);
                },
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: [
                    Badge(
                      isLabelVisible: panel.isPro && !Billing.instance.isPro,
                      label: const Text('PRO'),
                      child: Icon(panel.icon, size: 30),
                    ),
                    const SizedBox(height: 8),
                    Text(panel.label, textAlign: TextAlign.center),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }

  void _openInspector() {
    showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      builder: (context) => DraggableScrollableSheet(
        expand: false,
        initialChildSize: 0.6,
        maxChildSize: 0.95,
        builder: (context, controller) => StatefulBuilder(
          builder: (context, setSheetState) => Inspector(
            session: _session,
            selection: _selection,
            pageIndex: _pageIndex,
            onChanged: () {
              setSheetState(() {});
              setState(() {});
            },
          ),
        ),
      ),
    );
  }

  // ------------------------------------------------------------------ build

  @override
  Widget build(BuildContext context) {
    final pageCount = _session.pageCount;

    return Scaffold(
      appBar: AppBar(
        title: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(_session.fileName, overflow: TextOverflow.ellipsis),
            Text(
              'Page ${_pageIndex + 1} of $pageCount'
              '${_session.dirty ? " · unsaved" : ""}',
              style: Theme.of(context).textTheme.labelSmall,
            ),
          ],
        ),
        actions: [
          IconButton(
            icon: const Icon(Icons.undo),
            onPressed: _session.canUndo ? _session.undo : null,
          ),
          IconButton(
            icon: const Icon(Icons.redo),
            onPressed: _session.canRedo ? _session.redo : null,
          ),
          IconButton(icon: const Icon(Icons.save_outlined), onPressed: _save),
          PopupMenuButton<String>(
            onSelected: (value) => switch (value) {
              'thumbnails' => setState(() => _showThumbnails = !_showThumbnails),
              'outlines' => setState(() => _showOutlines = !_showOutlines),
              'search' => _openPanel(_Panel.search),
              'pro' => Paywall.show(context),
              'settings' => Navigator.of(context).push(
                MaterialPageRoute(builder: (context) => const SettingsScreen()),
              ),
              _ => null,
            },
            itemBuilder: (context) => [
              PopupMenuItem(
                value: 'thumbnails',
                child: Text(_showThumbnails ? 'Hide pages pane' : 'Show pages pane'),
              ),
              PopupMenuItem(
                value: 'outlines',
                child: Text(_showOutlines ? 'Hide object outlines' : 'Show object outlines'),
              ),
              const PopupMenuItem(value: 'search', child: Text('Find & replace')),
              if (!Billing.instance.isPro)
                const PopupMenuItem(value: 'pro', child: Text('Go Pro')),
              const PopupMenuItem(value: 'settings', child: Text('Settings')),
            ],
          ),
        ],
      ),
      body: Column(
        children: [
          Expanded(
            child: Row(
              children: [
                if (_showThumbnails)
                  _ThumbnailRail(
                    session: _session,
                    current: _pageIndex,
                    onSelected: _goToPage,
                  ),
                Expanded(
                  child: ColoredBox(
                    color: Theme.of(context).colorScheme.surfaceContainerHighest,
                    child: PageView.builder(
                      controller: _pageController,
                      itemCount: pageCount,
                      physics: _tool == Tool.select
                          ? const PageScrollPhysics()
                          : const NeverScrollableScrollPhysics(),
                      onPageChanged: (index) => setState(() {
                        _pageIndex = index;
                        _selection = {};
                      }),
                      itemBuilder: (context, index) => Padding(
                        padding: const EdgeInsets.all(8),
                        child: PageCanvas(
                          key: ValueKey('page-$index-${_session.id}'),
                          session: _session,
                          pageIndex: index,
                          tool: _tool,
                          selection: _selection,
                          showOutlines: _showOutlines,
                          onSelectionChanged: (selection) {
                            setState(() => _selection = selection);
                            if (selection.isNotEmpty) _openInspector();
                          },
                          onGesture: _onGesture,
                          onMove: _move,
                          onReplaceText: (elementId, text) => _apply(
                            () => pdf.replacePdfCanvasText(
                              id: _session.id,
                              elementId: elementId,
                              text: text,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
          if (_tool != Tool.select) _toolOptions(),
          _toolRail(),
          const AdBanner(),
        ],
      ),
      bottomNavigationBar: BottomAppBar(
        height: 56,
        padding: EdgeInsets.zero,
        child: Row(
          mainAxisAlignment: MainAxisAlignment.spaceEvenly,
          children: [
            _BarButton(
              icon: Icons.grid_view,
              label: 'Tools',
              onPressed: _openToolCentre,
            ),
            _BarButton(
              icon: Icons.auto_awesome_mosaic_outlined,
              label: 'Pages',
              onPressed: () => _openPanel(_Panel.pages),
            ),
            _BarButton(
              icon: Icons.comment_outlined,
              label: 'Comment',
              onPressed: () => _openPanel(_Panel.comment),
            ),
            _BarButton(
              icon: Icons.tune,
              label: 'Properties',
              onPressed: _selection.isEmpty ? null : _openInspector,
            ),
          ],
        ),
      ),
    );
  }

  Widget _toolOptions() {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      color: Theme.of(context).colorScheme.surfaceContainer,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          ColorRow(
            selected: _color,
            onChanged: (color) => setState(() => _color = color),
          ),
          Row(
            children: [
              const Icon(Icons.line_weight, size: 18),
              Expanded(
                child: Slider(
                  value: _strokeWidth,
                  min: 0.5,
                  max: 24,
                  onChanged: (value) => setState(() => _strokeWidth = value),
                ),
              ),
              const Icon(Icons.format_size, size: 18),
              Expanded(
                child: Slider(
                  value: _fontSize,
                  min: 6,
                  max: 72,
                  onChanged: (value) => setState(() => _fontSize = value),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _toolRail() {
    return Container(
      height: 62,
      color: Theme.of(context).colorScheme.surfaceContainerLow,
      child: ListView(
        scrollDirection: Axis.horizontal,
        padding: const EdgeInsets.symmetric(horizontal: 8),
        children: [
          for (final tool in Tool.values)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 2, vertical: 6),
              child: _ToolButton(
                tool: tool,
                selected: _tool == tool,
                onPressed: () => setState(() {
                  _tool = tool;
                  if (tool != Tool.select) _selection = {};
                }),
              ),
            ),
        ],
      ),
    );
  }
}

class _ToolButton extends StatelessWidget {
  const _ToolButton({
    required this.tool,
    required this.selected,
    required this.onPressed,
  });

  final Tool tool;
  final bool selected;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Tooltip(
      message: tool.label,
      child: InkWell(
        onTap: onPressed,
        borderRadius: BorderRadius.circular(10),
        child: Container(
          width: 56,
          decoration: BoxDecoration(
            color: selected ? scheme.primaryContainer : null,
            borderRadius: BorderRadius.circular(10),
          ),
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              Icon(
                tool.icon,
                size: 20,
                color: selected ? scheme.onPrimaryContainer : null,
              ),
              const SizedBox(height: 2),
              Text(
                tool.label,
                style: TextStyle(
                  fontSize: 9,
                  color: selected ? scheme.onPrimaryContainer : null,
                ),
                overflow: TextOverflow.ellipsis,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _BarButton extends StatelessWidget {
  const _BarButton({required this.icon, required this.label, this.onPressed});

  final IconData icon;
  final String label;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onPressed,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 20, color: onPressed == null ? Theme.of(context).disabledColor : null),
            Text(label, style: const TextStyle(fontSize: 10)),
          ],
        ),
      ),
    );
  }
}

class _ThumbnailRail extends StatelessWidget {
  const _ThumbnailRail({
    required this.session,
    required this.current,
    required this.onSelected,
  });

  final PdfSession session;
  final int current;
  final ValueChanged<int> onSelected;

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 96,
      color: Theme.of(context).colorScheme.surfaceContainer,
      child: ListView.builder(
        itemCount: session.pageCount,
        itemBuilder: (context, index) => GestureDetector(
          onTap: () => onSelected(index),
          child: Container(
            margin: const EdgeInsets.all(6),
            decoration: BoxDecoration(
              border: Border.all(
                color: index == current
                    ? Theme.of(context).colorScheme.primary
                    : Colors.transparent,
                width: 2,
              ),
            ),
            child: Column(
              children: [
                AspectRatio(
                  aspectRatio: 0.72,
                  child: FutureBuilder<Uint8List>(
                    future: session.render(index, 0.25),
                    builder: (context, snapshot) => snapshot.hasData
                        ? Image.memory(snapshot.data!, fit: BoxFit.contain)
                        : const ColoredBox(color: Colors.white),
                  ),
                ),
                Text('${index + 1}', style: const TextStyle(fontSize: 10)),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Every mark in the document, as a list. The comment pane.
class _CommentsPanel extends StatelessWidget {
  const _CommentsPanel({
    required this.session,
    required this.onGoToPage,
    required this.onSelect,
  });

  final PdfSession session;
  final ValueChanged<int> onGoToPage;
  final void Function(int elementId, int pageIndex) onSelect;

  @override
  Widget build(BuildContext context) {
    final marks = <pdf.TitanPdfCanvasElement>[];
    for (var index = 0; index < session.pageCount; index++) {
      for (final element in session.page(index).elements) {
        if (element.annotationKind != null) marks.add(element);
      }
    }
    return Scaffold(
      appBar: AppBar(title: Text('Comments (${marks.length})')),
      body: marks.isEmpty
          ? const EmptyState(
              'No comments yet. Use the highlight, note or drawing tools.',
              icon: Icons.comment_outlined,
            )
          : ListView.builder(
              itemCount: marks.length,
              itemBuilder: (context, index) {
                final mark = marks[index];
                return ListTile(
                  leading: mark.annotationStyle == null
                      ? const Icon(Icons.comment_outlined)
                      : CircleAvatar(
                          backgroundColor: toColor(mark.annotationStyle!.color),
                          radius: 12,
                        ),
                  title: Text(mark.annotationKind ?? 'Mark'),
                  subtitle: Text(
                    mark.text?.isNotEmpty == true
                        ? mark.text!
                        : 'Page ${mark.pageIndex + 1}',
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                  ),
                  trailing: mark.replyTo != null
                      ? const Icon(Icons.subdirectory_arrow_right, size: 16)
                      : null,
                  onTap: () {
                    onSelect(mark.id, mark.pageIndex);
                    Navigator.pop(context);
                  },
                );
              },
            ),
    );
  }
}

enum _Panel {
  pages('Organise pages', Icons.auto_awesome_mosaic_outlined, false),
  comment('Comment', Icons.comment_outlined, false),
  forms('Fill & sign', Icons.edit_note_outlined, false),
  navigation('Navigation', Icons.bookmark_outline, false),
  document('Document', Icons.article_outlined, false),
  protect('Protect', Icons.lock_outline, true),
  accessibility('Accessibility', Icons.accessibility_new, false),
  ocr('Scan & OCR', Icons.document_scanner_outlined, true),
  search('Find & replace', Icons.search, false);

  const _Panel(this.label, this.icon, this.isPro);

  final String label;
  final IconData icon;
  final bool isPro;
}
