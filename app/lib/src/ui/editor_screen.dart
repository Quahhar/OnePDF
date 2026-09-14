import 'dart:async';

import 'package:flutter/material.dart';

import '../ads.dart';
import '../files.dart';
import '../pdf_ocr.dart';
import '../recents.dart';
import '../recovery.dart';
import '../rust/api/document.dart' as doc;
import '../rust/api/pdf_canvas.dart' as pdf;
import '../session.dart';
import 'common.dart';
import 'page_canvas.dart';
import 'reader.dart';
import 'settings_screen.dart';
import 'tools.dart';

/// The editor: one page, the paragraphs on it, and the text in them.
///
/// The app does text editing and nothing else for now — `REMOVED_FEATURES.md`
/// lists what came out, and the engine call still behind each one. What is
/// left is the thing the app exists for: open a document, change its words,
/// save it.
///
/// No PDF knowledge lives on this side of the bridge. Every action below is
/// one call into the engine.
class EditorScreen extends StatefulWidget {
  const EditorScreen({super.key, required this.session, this.recoveredFrom});

  final PdfSession session;

  /// The recovery snapshot this document came back from, if it did.
  ///
  /// The editor adopts that snapshot rather than minting a new one, and keeps
  /// it until a real save supersedes it. Recovered work is *clean* the instant
  /// it opens — the session was opened from exactly those bytes — so without
  /// this the guards would all read "nothing outstanding" and closing the
  /// document would lose it a second time.
  final String? recoveredFrom;

  @override
  State<EditorScreen> createState() => _EditorScreenState();
}

class _EditorScreenState extends State<EditorScreen> {
  late final PdfSession _session = widget.session;
  final _canvasKey = GlobalKey<PageCanvasState>();
  final _readerKey = GlobalKey<ReaderViewState>();

  Tool _tool = Tool.select;
  Set<int> _selection = {};
  int _pageIndex = 0;

  /// Box the paragraphs that can be edited.
  bool _showOutlines = true;

  /// Read or edit. The app opens into reading, because most of what anyone
  /// does with a PDF is read it.
  bool _reading = true;

  /// Scanned pages — no text layer of their own — that have not been through
  /// recognition yet. A scan has nothing to edit until its text has been read.
  late int _scannedPages = _countScannedPages();
  bool _recognising = false;

  /// This open document's snapshot, for the whole time it is open.
  late final String _recoveryId =
      widget.recoveredFrom ?? 'r${DateTime.now().microsecondsSinceEpoch}';
  Timer? _autosave;

  /// True until this document has been written to a file the user chose.
  late bool _neverSaved = widget.recoveredFrom != null;

  /// Work that exists only in memory or in a crash snapshot.
  bool get _unwritten => _session.dirty || _neverSaved;

  /// The size new text is added at. Existing paragraphs keep their own.
  static const _newTextSize = 12.0;

  @override
  void initState() {
    super.initState();
    _session.addListener(_onSession);
    _startAutosave();
  }

  // -------------------------------------------------------------- autosave

  void _startAutosave() {
    doc.documentSetAutosaveIntervalSeconds(
      id: _session.id,
      seconds: BigInt.from(Recovery.interval.inSeconds),
    );
    _autosave?.cancel();
    _autosave = Timer.periodic(Recovery.pollInterval, (_) => _snapshot());
  }

  Future<void> _snapshot() async {
    final session = _session;
    final now = BigInt.from(DateTime.now().millisecondsSinceEpoch ~/ 1000);
    try {
      if (!doc.documentAutosaveDue(id: session.id, now: now)) return;
      final snapshot = await doc.documentAutosaveSnapshot(
        id: session.id,
        now: now,
      );
      if (snapshot == null) return;
      await Recovery.instance.write(_recoveryId, session.fileName, snapshot);
    } catch (error) {
      // A failed snapshot is not worth interrupting an edit over. The next
      // tick tries again, and a real save is always still available.
      debugPrint('Autosave skipped: $error');
    }
  }

  /// Drop the snapshot once a real save has superseded it — the engine decides
  /// that, not the fact that a file dialog closed.
  Future<void> _retireSnapshot() async {
    try {
      if (!doc.documentAutosaveSnapshotIsStale(id: _session.id)) return;
    } catch (error) {
      debugPrint('Autosave staleness unknown: $error');
      return;
    }
    await Recovery.instance.retire(_recoveryId);
  }

  void _onSession() {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    _autosave?.cancel();
    final outstanding = _unwritten;
    _session.removeListener(_onSession);
    _session.dispose();
    if (!outstanding) unawaited(Recovery.instance.retire(_recoveryId));
    super.dispose();
  }

  // --------------------------------------------------------------- the text

  /// Rewrite a paragraph.
  ///
  /// The engine re-wraps the text inside the block's own frame, so a sentence
  /// added in the middle pushes the rest of the paragraph along instead of
  /// running off the end of the line it was on. The block's runs are replaced,
  /// so the ids the selection held no longer exist.
  ///
  /// Returns whether the engine took it. A refusal has already been shown.
  bool _replaceBlock(List<int> elementIds, String text) {
    final outcome = guardSync(
      context,
      () => pdf.replacePdfCanvasTextBlock(
        id: _session.id,
        elementIds: elementIds,
        text: text,
      ),
    );
    if (outcome == null) return false;
    setState(() => _selection = {});
    _session.applyBatch(outcome);
    return true;
  }

  /// Finish whatever paragraph is open. False when the engine refused it, in
  /// which case the paragraph is still open and whatever was about to happen
  /// next — a save, a page turn — should not.
  bool _finishTyping() => _canvasKey.currentState?.commitEdit() ?? true;

  /// Move a paragraph, or re-wrap it into a new frame. The same call either
  /// way: a block is its frame, and a narrower one is a re-wrap.
  void _setBlockBounds(List<int> elementIds, pdf.TitanPdfCanvasBounds bounds) {
    final outcome = guardSync(
      context,
      () => pdf.movePdfCanvasTextBlock(
        id: _session.id,
        elementIds: elementIds,
        bounds: bounds,
      ),
    );
    if (outcome == null) return;
    setState(() => _selection = {});
    _session.applyBatch(outcome);
  }

  /// A new paragraph, in a box drawn on the page.
  Future<void> _addText(pdf.TitanPdfCanvasBounds bounds) async {
    final text = await promptText(context, title: 'Text', multiline: true);
    if (text == null || text.isEmpty || !mounted) return;
    if (!pdf.pdfCanWriteText(id: _session.id, text: text)) {
      // The standard faces cover Latin text. Anything else needs a font, and
      // asking for one beats writing boxes where the characters should be.
      final font = await Files.pickFont();
      if (font == null || !mounted) return;
      await guard(
        context,
        () => pdf.registerPdfFont(id: _session.id, bytes: font.bytes),
      );
      if (!mounted) return;
    }
    final outcome = guardSync(
      context,
      () => pdf.addPdfCanvasText(
        id: _session.id,
        pageIndex: _pageIndex,
        bounds: bounds,
        text: text,
        fontSize: _newTextSize,
        rotationDegrees: 0,
      ),
    );
    if (outcome == null) return;
    setState(() => _tool = Tool.select);
    _session.applyOutcome(outcome);
  }

  void _tell(String message) {
    if (!mounted) return;
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(SnackBar(content: Text(message)));
  }

  // --------------------------------------------------------------- scanning

  int _countScannedPages() {
    try {
      return pdf.pdfOcrPlan(id: _session.id).pages.length;
    } catch (error) {
      debugPrint('OCR plan unavailable: $error');
      return 0;
    }
  }

  /// Latin always, and the device's own script too when it is one the
  /// recogniser reads. Every script is a full recognition pass over every
  /// page, so asking for all five made recognition five times slower for no
  /// gain on most documents.
  Set<PdfOcrScript> _ocrScripts() {
    final language = Localizations.localeOf(context).languageCode;
    return {
      PdfOcrScript.latin,
      if (language == 'zh') PdfOcrScript.chinese,
      if (language == 'ja') PdfOcrScript.japanese,
      if (language == 'ko') PdfOcrScript.korean,
      if (const {'hi', 'mr', 'ne', 'sa'}.contains(language))
        PdfOcrScript.devanagari,
    };
  }

  /// Read the text of the scanned pages with the device's own recognition
  /// engine, so they can be searched and their text reached.
  ///
  /// The engine applies recognition only to the exact bytes that were opened,
  /// and says so if the document has changed since; that refusal is shown
  /// like any other.
  Future<void> _recognise() async {
    if (_recognising || !_finishTyping()) return;
    final scripts = _ocrScripts();
    setState(() => _recognising = true);
    final bytes = await _session.bytes();
    if (!mounted) return;
    final result = await guard(
      context,
      () => PdfOcrCoordinator().recognizeScannedPages(
        documentId: _session.id,
        pdfBytes: bytes,
        scripts: scripts,
      ),
    );
    if (!mounted) return;
    _session.invalidate();
    setState(() {
      _recognising = false;
      _scannedPages = _countScannedPages();
    });
    if (result != null) {
      _tell(
        result.wordsAdded == 0
            ? 'No text was found on the scanned pages.'
            : 'Read ${result.wordsAdded} words on ${result.pagesApplied} '
                  '${result.pagesApplied == 1 ? "page" : "pages"}.',
      );
    }
  }

  /// A scan has no text to edit until it has been read, so say so where the
  /// page is, with the one thing that fixes it.
  Widget _scanBanner() {
    final scheme = Theme.of(context).colorScheme;
    return Material(
      color: scheme.secondaryContainer,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 6, 8, 6),
        child: Row(
          children: [
            Icon(
              Icons.document_scanner_outlined,
              color: scheme.onSecondaryContainer,
            ),
            const SizedBox(width: 12),
            Expanded(
              child: Text(
                _scannedPages == 1
                    ? 'This page is a scan. Recognise its text to search '
                          'and edit it.'
                    : '$_scannedPages pages are scans. Recognise their text '
                          'to search and edit them.',
                style: TextStyle(color: scheme.onSecondaryContainer),
              ),
            ),
            const SizedBox(width: 8),
            if (_recognising)
              const Padding(
                padding: EdgeInsets.all(12),
                child: SizedBox(
                  width: 20,
                  height: 20,
                  child: CircularProgressIndicator(strokeWidth: 2),
                ),
              )
            else
              FilledButton(
                onPressed: _recognise,
                child: const Text('Recognise'),
              ),
          ],
        ),
      ),
    );
  }

  // ------------------------------------------------------------ the document

  /// Put anything the engine refused in front of the user before the bytes go
  /// anywhere. Returns whether to carry on.
  Future<bool> _confirmRefusals() async {
    if (_session.refusals.isEmpty) return true;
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
    return proceed == true;
  }

  Future<void> _save() async {
    if (!_finishTyping()) return;
    final encoded = await guard(context, _session.encode);
    if (encoded == null || !mounted) return;
    if (!await _confirmRefusals() || !mounted) return;

    final path = await Files.save(_session.fileName, encoded.bytes);
    if (path == null) return;
    await _session.confirmSaved(encoded.revision);
    _neverSaved = false;
    await _retireSnapshot();
    unawaited(
      Recents.instance.remember(
        _session.fileName,
        encoded.bytes,
        pageCount: _session.pageCount,
      ),
    );
    if (mounted) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Saved ${_session.fileName}')));
    }
    // Last, and only after the user has been told the save worked.
    await Ads.onTaskFinished();
  }

  /// Hand a copy to another app. A copy: the working document stays here.
  Future<void> _share() async {
    if (!_finishTyping()) return;
    final encoded = await guard(context, _session.encode);
    if (encoded == null || !mounted) return;
    if (!await _confirmRefusals() || !mounted) return;

    final shared = await Files.share(_session.fileName, encoded.bytes);
    if (!mounted || shared) return;
    ScaffoldMessenger.of(context).showSnackBar(
      const SnackBar(content: Text('Nothing on this device can take it.')),
    );
  }

  /// Leaving with work outstanding, deliberately.
  Future<void> _confirmDiscard() async {
    final choice = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Close without saving?'),
        content: Text(
          '${_session.fileName} has changes that have not been written to a '
          'file. A copy is kept for crash recovery, but closing here discards '
          'it.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, 'stay'),
            child: const Text('Keep editing'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, 'discard'),
            child: const Text('Discard'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, 'save'),
            child: const Text('Save'),
          ),
        ],
      ),
    );
    if (!mounted || choice == null || choice == 'stay') return;

    if (choice == 'save') {
      await _save();
      // A save cancelled at the file picker is not permission to close.
      if (!mounted || _unwritten) return;
    } else {
      await Recovery.instance.retire(_recoveryId);
      if (!mounted) return;
    }
    Navigator.of(context).pop();
  }

  // ------------------------------------------------------------- navigation

  void _goToPage(int index) {
    if (index < 0 || index >= _session.pageCount) return;
    if (!_finishTyping()) return;
    setState(() {
      _pageIndex = index;
      _selection = {};
    });
    if (_reading) _readerKey.currentState?.jumpToPage(index);
  }

  Future<void> _promptGoToPage() async {
    final answer = await promptText(
      context,
      title: 'Go to page',
      hint: '1 – ${_session.pageCount}',
      initial: '${_pageIndex + 1}',
      keyboardType: TextInputType.number,
    );
    if (answer == null || !mounted) return;
    final page = int.tryParse(answer.trim());
    if (page == null || page < 1 || page > _session.pageCount) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('There is no page $answer in this document.')),
      );
      return;
    }
    _goToPage(page - 1);
  }

  // ------------------------------------------------------------------ build

  @override
  Widget build(BuildContext context) {
    final pageCount = _session.pageCount;
    final dirty = _unwritten;
    final editingText = _canvasKey.currentState?.editing ?? false;

    return PopScope(
      canPop: !dirty && !editingText,
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) return;
        // Back while typing puts the paragraph down, keeping what was typed,
        // rather than leaving the document from the middle of a sentence.
        if (editingText) {
          _finishTyping();
          return;
        }
        _confirmDiscard();
      },
      child: Scaffold(
        appBar: AppBar(
          title: InkWell(
            onTap: _promptGoToPage,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(_session.fileName, overflow: TextOverflow.ellipsis),
                Text(
                  'Page ${_pageIndex + 1} of $pageCount'
                  '${dirty ? " · unsaved" : ""}',
                  style: Theme.of(context).textTheme.labelSmall,
                ),
              ],
            ),
          ),
          actions: [
            if (!_reading) ...[
              IconButton(
                icon: const Icon(Icons.undo),
                tooltip: 'Undo',
                onPressed: _session.canUndo
                    ? () {
                        _canvasKey.currentState?.cancelEdit();
                        setState(() => _selection = {});
                        _session.undo();
                      }
                    : null,
              ),
              IconButton(
                icon: const Icon(Icons.redo),
                tooltip: 'Redo',
                onPressed: _session.canRedo
                    ? () {
                        _canvasKey.currentState?.cancelEdit();
                        setState(() => _selection = {});
                        _session.redo();
                      }
                    : null,
              ),
            ],
            IconButton(
              icon: const Icon(Icons.save_outlined),
              tooltip: 'Save',
              onPressed: _save,
            ),
            _ModeToggle(
              reading: _reading,
              onChanged: (reading) {
                if (!_finishTyping()) return;
                setState(() {
                  _reading = reading;
                  _tool = Tool.select;
                  _selection = {};
                });
                // A scan has no text to edit until it is read, and asking to
                // edit it is asking for that. The banner shows it happening.
                if (!reading && _scannedPages > 0 && !_recognising) {
                  _recognise();
                }
              },
            ),
            PopupMenuButton<String>(
              onSelected: (value) => switch (value) {
                'outlines' => setState(() => _showOutlines = !_showOutlines),
                'share' => _share(),
                'settings' => Navigator.of(context).push(
                  MaterialPageRoute(
                    builder: (context) => const SettingsScreen(),
                  ),
                ),
                _ => null,
              },
              itemBuilder: (context) => [
                if (!_reading)
                  PopupMenuItem(
                    value: 'outlines',
                    child: Text(
                      _showOutlines
                          ? 'Hide paragraph boxes'
                          : 'Show paragraph boxes',
                    ),
                  ),
                const PopupMenuItem(value: 'share', child: Text('Share a copy')),
                const PopupMenuItem(value: 'settings', child: Text('Settings')),
              ],
            ),
          ],
        ),
        body: Column(
          children: [
            if (!_reading && _scannedPages > 0) _scanBanner(),
            Expanded(
              child: _reading
                  ? ReaderView(
                      key: _readerKey,
                      session: _session,
                      initialPage: _pageIndex,
                      onPageChanged: (index) =>
                          setState(() => _pageIndex = index),
                    )
                  : ColoredBox(
                      color: Theme.of(context).colorScheme.surfaceContainerHigh,
                      child: Padding(
                        padding: const EdgeInsets.all(6),
                        child: PageCanvas(
                          key: _canvasKey,
                          session: _session,
                          pageIndex: _pageIndex,
                          tool: _tool,
                          selection: _selection,
                          showOutlines: _showOutlines,
                          onSelectionChanged: (selection) =>
                              setState(() => _selection = selection),
                          onReplaceBlock: _replaceBlock,
                          onBlockBounds: _setBlockBounds,
                          onAddText: _addText,
                          onRefusal: _tell,
                          // The bottom bar reads whether a paragraph is open,
                          // so it has to hear when that changes.
                          onEditingChanged: () {
                            if (mounted) setState(() {});
                          },
                        ),
                      ),
                    ),
            ),
            if (!_reading) _bottomBar(editingText, pageCount),
          ],
        ),
      ),
    );
  }

  /// One row, because the page needs the rest of the screen.
  ///
  /// While a paragraph is open it says how to finish; otherwise it is the two
  /// things this app does and the way between pages — which has to be a button
  /// now that the page itself does not move.
  Widget _bottomBar(bool editingText, int pageCount) {
    final scheme = Theme.of(context).colorScheme;
    return Material(
      color: scheme.surfaceContainer,
      child: SafeArea(
        top: false,
        child: SizedBox(
          height: 52,
          child: editingText
              ? Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  children: [
                    TextButton(
                      onPressed: () => _canvasKey.currentState?.cancelEdit(),
                      child: const Text('Cancel'),
                    ),
                    const SizedBox(width: 8),
                    FilledButton.icon(
                      onPressed: _finishTyping,
                      icon: const Icon(Icons.check, size: 18),
                      label: const Text('Done'),
                    ),
                    const SizedBox(width: 12),
                  ],
                )
              : Row(
                  children: [
                    const SizedBox(width: 4),
                    _ToolButton(
                      tool: Tool.select,
                      selected: _tool == Tool.select,
                      onPressed: () => setState(() => _tool = Tool.select),
                    ),
                    _ToolButton(
                      tool: Tool.text,
                      selected: _tool == Tool.text,
                      onPressed: () => setState(() {
                        _tool = Tool.text;
                        _selection = {};
                      }),
                    ),
                    const Spacer(),
                    IconButton(
                      icon: const Icon(Icons.chevron_left),
                      tooltip: 'Previous page',
                      onPressed: _pageIndex > 0
                          ? () => _goToPage(_pageIndex - 1)
                          : null,
                    ),
                    InkWell(
                      onTap: _promptGoToPage,
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 6),
                        child: Text('${_pageIndex + 1} / $pageCount'),
                      ),
                    ),
                    IconButton(
                      icon: const Icon(Icons.chevron_right),
                      tooltip: 'Next page',
                      onPressed: _pageIndex < pageCount - 1
                          ? () => _goToPage(_pageIndex + 1)
                          : null,
                    ),
                    const SizedBox(width: 4),
                  ],
                ),
        ),
      ),
    );
  }
}

/// Read or edit, as one control rather than two.
class _ModeToggle extends StatelessWidget {
  const _ModeToggle({required this.reading, required this.onChanged});

  final bool reading;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 8),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: scheme.surfaceContainerHighest,
          borderRadius: BorderRadius.circular(20),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            _segment(
              context,
              icon: Icons.menu_book_outlined,
              label: 'Read',
              selected: reading,
              onTap: () => onChanged(true),
            ),
            _segment(
              context,
              icon: Icons.edit_outlined,
              label: 'Edit',
              selected: !reading,
              onTap: () => onChanged(false),
            ),
          ],
        ),
      ),
    );
  }

  Widget _segment(
    BuildContext context, {
    required IconData icon,
    required String label,
    required bool selected,
    required VoidCallback onTap,
  }) {
    final scheme = Theme.of(context).colorScheme;
    return InkWell(
      onTap: selected ? null : onTap,
      borderRadius: BorderRadius.circular(20),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 160),
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 7),
        decoration: BoxDecoration(
          color: selected ? scheme.primary : Colors.transparent,
          borderRadius: BorderRadius.circular(20),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              icon,
              size: 16,
              color: selected ? scheme.onPrimary : scheme.onSurfaceVariant,
            ),
            const SizedBox(width: 5),
            Text(
              label,
              style: TextStyle(
                fontSize: 12,
                fontWeight: FontWeight.w600,
                color: selected ? scheme.onPrimary : scheme.onSurfaceVariant,
              ),
            ),
          ],
        ),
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
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 3, vertical: 6),
      child: InkWell(
        onTap: onPressed,
        borderRadius: BorderRadius.circular(10),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 10),
          decoration: BoxDecoration(
            color: selected ? scheme.primaryContainer : null,
            borderRadius: BorderRadius.circular(10),
          ),
          child: Row(
            children: [
              Icon(
                tool.icon,
                size: 18,
                color: selected ? scheme.onPrimaryContainer : null,
              ),
              const SizedBox(width: 6),
              Text(
                tool.label,
                style: TextStyle(
                  fontSize: 12,
                  fontWeight: selected ? FontWeight.w600 : FontWeight.w400,
                  color: selected ? scheme.onPrimaryContainer : null,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
