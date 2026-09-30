import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../ads.dart';
import '../files.dart';
import '../font_library.dart';
import '../pdf_ocr.dart';
import '../pro.dart';
import '../recents.dart';
import '../recovery.dart';
import '../rust/api/document.dart' as doc;
import '../rust/api/pdf_canvas.dart' as pdf;
import '../rust/api/text_ops.dart' as text;
import '../session.dart';
import 'collisions.dart';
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
import 'panels/signature_panel.dart';
import 'paywall.dart';
import 'reader.dart';
import 'text_toolbar.dart';
import 'settings_screen.dart';
import 'tools.dart';

/// The editor: one page, the paragraphs on it, and the text in them.
///
/// The app does text editing and nothing else for now: `REMOVED_FEATURES.md`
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
  /// it opens, the session was opened from exactly those bytes, so without
  /// this the guards would all read "nothing outstanding" and closing the
  /// document would lose it a second time.
  final String? recoveredFrom;

  @override
  State<EditorScreen> createState() => _EditorScreenState();
}

class _EditorScreenState extends State<EditorScreen> {
  /// Not `final`: a bytes-to-bytes operation: merge, crop, optimise, redact,
  /// a password change: produces a whole new document, and the way this
  /// screen adopts one is to close the old session and open the new bytes.
  /// See [_replaceBytes].
  late PdfSession _session = widget.session;
  final _canvasKey = GlobalKey<PageCanvasState>();
  final _readerKey = GlobalKey<ReaderViewState>();

  /// For opening the object panel, which on a phone is this scaffold's end
  /// drawer.
  final _scaffold = GlobalKey<ScaffoldState>();

  Tool _tool = Tool.select;
  ToolGroup _group = ToolGroup.edit;
  Set<int> _selection = {};
  int _pageIndex = 0;

  /// Box the paragraphs that can be edited.
  bool _showOutlines = true;

  /// Read or edit. The app opens into reading, because most of what anyone
  /// does with a PDF is read it.
  bool _reading = true;

  /// The search the find panel last ran, so the bar over the page can step
  /// through its matches without reopening the panel.
  text.TitanSearchQuery? _search;
  int _searchCursor = 0;
  int _searchCount = 0;

  /// Regions marked for redaction but not yet applied.
  ///
  /// They are deliberately *not* in the document: redaction is a two-step act:
  /// mark, review, then apply, and a mark that had already changed the file
  /// could not be taken back. Applying them is `redactPdfDocument`, which
  /// rewrites the whole file, which is why it arrives through [_replaceBytes].
  final List<doc.TitanPdfRedactionRegion> _redactions = [];

  /// Those of them that are on the page being shown, for the canvas to draw.
  List<Rect> get _redactionsOnPage => [
    for (final region in _redactions)
      if (region.pageIndex == _pageIndex)
        Rect.fromLTWH(region.left, region.top, region.width, region.height),
  ];

  /// Scanned pages, no text layer of their own, that have not been through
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

  /// What each tool was last set to draw in.
  ///
  /// Per tool rather than one colour for all of them: a highlighter and the
  /// pen beside it are different objects, and a highlighter that came back
  /// red because the last thing drawn was a red arrow is the puzzle, not the
  /// other way round. A tool nobody has chosen a colour for uses its own
  /// ([Tool.defaultColor]) or, having none, the last colour chosen anywhere.
  final Map<Tool, Color> _toolColors = {};
  Color _lastColor = const Color(0xFFF44336);
  double _strokeWidth = 2;
  double _fontSize = 12;

  /// The colour the armed tool draws in.
  Color get _color => _toolColors[_tool] ?? _tool.defaultColor ?? _lastColor;

  void _chooseColor(Color color) => setState(() {
    _toolColors[_tool] = color;
    _lastColor = color;
  });

  /// Whose name goes on a comment.
  ///
  /// A PDF annotation carries an author, and readers show it. Nothing here
  /// knows the user's name, and inventing one would put a stranger's name on
  /// their comment, so it says what is true.
  static const _author = 'OnePDF';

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

  /// Drop the snapshot once a real save has superseded it: the engine decides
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
  bool _replaceBlock(
    List<int> elementIds,
    String text,
    List<pdf.TitanPdfTextFormat> formats,
    pdf.TitanPdfTextLayout? layout,
  ) {
    if (!_libraryFontsReady(elementIds, text, formats)) return false;
    // Where the paragraph was, to tell afterwards what it grew into.
    final ids = elementIds.toSet();
    final before = _session
        .textBlocks(_pageIndex)
        .where((block) => block.elementIds.toSet().containsAll(ids))
        .firstOrNull
        ?.bounds;
    final outcome = guardSync(
      context,
      () => pdf.replacePdfCanvasTextBlockFormatted(
        id: _session.id,
        elementIds: elementIds,
        text: text,
        formats: formats,
        layout: layout,
      ),
    );
    if (outcome == null) return false;
    setState(() => _selection = {});
    _session.applyBatch(outcome);
    if (before != null) {
      final hit = collisions(before, text, _session.textBlocks(_pageIndex));
      if (hit.isNotEmpty) {
        _tell(
          '${named(text)} now runs into '
          '${hit.map((block) => named(block.text)).join(' and ')}. '
          'Shorten it, set it smaller, or drag it where there is room.',
        );
      }
    }
    return true;
  }

  /// Whether the faces of the font library this edit is set in are here.
  ///
  /// Those this device keeps are handed to the engine at once. Any others are
  /// fetched while the paragraph stays open, and it is committed when they
  /// arrive; one that cannot be fetched is not waited for again, and the edit
  /// goes ahead in the faces at hand.
  bool _libraryFontsReady(
    List<int> elementIds,
    String text,
    List<pdf.TitanPdfTextFormat> formats,
  ) {
    final List<pdf.TitanPdfLibraryFace> wanted;
    try {
      wanted = pdf.pdfFontsWanted(
        id: _session.id,
        elementIds: elementIds,
        text: text,
        formats: formats,
      );
    } catch (_) {
      return true;
    }
    final toFetch = FontLibrary.instance.handOverKept(wanted);
    if (toFetch.isEmpty) return true;
    if (!_fetchingFonts) {
      _fetchingFonts = true;
      _tell('Fetching ${toFetch.map((face) => face.family).toSet().join(', ')}…');
      FontLibrary.instance.provide(toFetch).whenComplete(() {
        _fetchingFonts = false;
        if (mounted) _canvasKey.currentState?.commitEdit();
      });
    }
    return false;
  }

  bool _fetchingFonts = false;

  /// The faces text on this document can be set in, for the font control.
  ///
  /// Read from the engine when a paragraph is first opened and again whenever
  /// a font is added, rather than on every rebuild: the list changes only when
  /// the document does.
  List<pdf.TitanPdfFontChoice> _fontChoices = const [];
  bool _fontsAsked = false;

  void _loadFontChoices() {
    _fontsAsked = true;
    try {
      _fontChoices = pdf.pdfCanvasFonts(id: _session.id);
    } catch (_) {
      // A document whose fonts cannot be listed still offers the standard
      // faces through the engine; an empty list only hides the control. Not
      // asked for again, because this runs while the toolbar is being built.
      _fontChoices = const [];
    }
  }

  /// Register a font from the device, so text can be set in it.
  Future<void> _addFont() async {
    final font = await Files.pickFont();
    if (font == null || !mounted) return;
    await guard(
      context,
      () => pdf.registerPdfFont(id: _session.id, bytes: font.bytes),
    );
    if (!mounted) return;
    setState(_loadFontChoices);
  }

  /// What the formatting controls look at: how the text under the caret is
  /// drawn, how the paragraph is set, and the two ways of changing either.
  /// Null when no paragraph is open.
  TextEditingTarget? _textTarget() {
    final canvas = _canvasKey.currentState;
    final formatting = canvas?.formattingNow;
    final layout = canvas?.blockLayoutNow;
    if (canvas == null || formatting == null || layout == null) return null;
    if (!_fontsAsked) _loadFontChoices();
    return TextEditingTarget(
      formatting: formatting,
      uniform: canvas.uniformFormat,
      alignment: layout.alignment,
      lineHeight: layout.lineHeight,
      firstLineIndent: layout.indent,
      blockSize: formatting.fontSize,
      fonts: _fontChoices,
      shows: canvas.showsFormat,
      change: (use) {
        canvas.changeFormat(use);
        setState(() {});
      },
      changeInSheet: (use) {
        canvas.changeFormat(use, refocus: false);
        setState(() {});
      },
      changeLayout: (use) {
        canvas.changeFormat((controller) => controller.setLayout(use));
        setState(() {});
      },
      addFont: _addFont,
    );
  }

  /// Finish whatever paragraph is open. False when the engine refused it, in
  /// which case the paragraph is still open and whatever was about to happen
  /// next, a save, a page turn, should not.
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

  /// Move or resize anything that is not a paragraph.
  ///
  /// The selection is kept, unlike a paragraph's: the panel beside the page is
  /// showing this object, and clearing the selection would close it out from
  /// under the person who just nudged the picture they are working on.
  void _setElementBounds(
    int elementId,
    pdf.TitanPdfCanvasBounds bounds,
    double rotationDegrees,
  ) {
    final outcome = guardSync(
      context,
      () => pdf.transformPdfCanvasElement(
        id: _session.id,
        elementId: elementId,
        bounds: bounds,
        rotationDegrees: rotationDegrees,
      ),
    );
    if (outcome == null) return;
    _session.applyOutcome(outcome);
  }

  /// A mark over the words a drag crossed: a highlighter behind them, or a
  /// pen on them. The engine writes it as an annotation, so it works even on
  /// pages Titan will not redraw and the save appends a few hundred bytes
  /// rather than a second copy of the page.
  /// The colour is the one armed in the row under the page, whatever it is.
  /// It used to be one of two constants written in here, so the twelve
  /// colours that row offers did nothing at all to a highlight.
  void _addMarkup(pdf.TitanPdfMarkupKind kind, List<Rect> regions) {
    final outcome = guardSync(
      context,
      () => pdf.addPdfCanvasMarkup(
        id: _session.id,
        pageIndex: _pageIndex,
        kind: kind,
        regions: regions.map(boundsOfRect).toList(),
        style: pdf.TitanPdfAnnotationStyle(
          color: fromColor(_color),
          // A highlighter lets the words through; a pen mark is solid.
          opacity: _tool.markOpacity,
          borderWidth: 1,
          fontSize: 12,
        ),
        contents: '',
        author: '',
      ),
    );
    if (outcome == null) return;
    _session.applyOutcome(outcome);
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
        fontSize: newTextSize(bounds.height),
        rotationDegrees: 0,
        // The colour under the page, the way every other tool takes it. New
        // text used to be written black whatever the row said, because the
        // engine had nowhere to put a colour.
        color: fromColor(_color),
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

  // -------------------------------------------------------------- the tools

  /// The style every mark this screen adds is drawn in.
  ///
  /// One style for all of them rather than one per tool: the colour row under
  /// the page sets it, and a highlighter that remembered a different colour
  /// from the pen beside it would be a puzzle, not a feature.
  pdf.TitanPdfAnnotationStyle get _annotationStyle =>
      pdf.TitanPdfAnnotationStyle(
        color: fromColor(_color),
        opacity: 1,
        borderWidth: _strokeWidth,
        fontSize: _fontSize,
      );

  /// Run an engine call that makes a mark, reporting a refusal rather than
  /// letting it vanish.
  void _mark(pdf.TitanPdfCanvasEditOutcome Function() call) {
    final outcome = guardSync(context, call);
    if (outcome == null) return;
    _session.invalidate();
    if (mounted) setState(() {});
  }

  /// Something has been put on the page: hand it to the user.
  ///
  /// Placing a picture, a stamp or a box of text is a single act, not a
  /// stroke of a pen, and the next thing anyone does with one is nudge it. So
  /// the tool is put down and the new object selected, which is what shows its
  /// frame, its handles and the panel that can replace or resize it. A picture
  /// used to land on the page and then be unreachable.
  /// [_mark], then hand what it made to the user.
  void _markAndSelect(pdf.TitanPdfCanvasEditOutcome Function() call) {
    final outcome = guardSync(context, call);
    if (outcome == null) return;
    _session.invalidate();
    if (mounted) setState(() {});
    _placed(outcome);
  }

  void _placed(pdf.TitanPdfCanvasEditOutcome outcome) {
    final element = outcome.element;
    if (element == null || !mounted) return;
    setState(() {
      _tool = Tool.select;
      _group = ToolGroup.edit;
      _selection = {element.id};
    });
  }

  /// A tool that needed a drag to say where it goes was used.
  ///
  /// The switch is exhaustive over [Tool], so a tool cannot be added to the
  /// enum without this file being made to say what it does.
  ///
  /// [box] keeps both ends of the drag. Most tools want the rectangle between
  /// them; a line and an arrow want the two ends the way round the finger went:
  /// see the shape case, and [DragBox].
  Future<void> _onDrawRectangle(Tool tool, DragBox box) async {
    final page = _pageIndex;
    final bounds = box.bounds;
    switch (tool) {
      case Tool.text:
        await _addText(bounds);

      case Tool.textBox:
        final body = await promptText(context, title: 'Text box');
        if (body == null || body.isEmpty || !mounted) return;
        _markAndSelect(
          () => pdf.addPdfCanvasTextBox(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            text: body,
            callout: const [],
            style: _annotationStyle,
            author: _author,
          ),
        );

      // The engine takes `from` and `to` as the two ends of a line or an
      // arrow, and draws the head at `to`, so the drag's own ends go
      // straight through. They used to be rebuilt from the sorted box, which
      // is top-left to bottom-right whichever way the finger went, so every
      // arrow this app had ever drawn pointed south-east.
      case Tool.rectangle || Tool.ellipse || Tool.line || Tool.arrow:
        final kind = tool.shape!;
        _mark(
          () => pdf.addPdfCanvasShape(
            id: _session.id,
            pageIndex: page,
            kind: kind,
            from: box.start,
            to: box.end,
            style: _annotationStyle,
            contents: '',
            author: _author,
          ),
        );

      case Tool.stamp:
        final label = await promptText(
          context,
          title: 'Stamp',
          hint: 'APPROVED',
        );
        if (label == null || label.isEmpty || !mounted) return;
        _markAndSelect(
          () => pdf.addPdfCanvasStamp(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            label: label,
            style: _annotationStyle,
            author: _author,
          ),
        );

      case Tool.image:
        final picked = await Files.pickImage();
        if (picked == null || !mounted) return;
        // The engine puts a picture in exactly the box it is given, so a box
        // dragged by hand squashed every photograph that went into it. The
        // picture's own proportions decide the box; the drag decides how big
        // and where. Read from the file's header, not by decoding it.
        final shape = await imageShape(picked.bytes);
        if (!mounted) return;
        final outcome = await guard(
          context,
          () => pdf.addPdfCanvasImage(
            id: _session.id,
            pageIndex: page,
            bounds: shape == null
                ? bounds
                : boundsOfRect(fitWithin(rectOfBounds(bounds), shape)),
            bytes: picked.bytes,
            rotationDegrees: 0,
          ),
        );
        if (outcome == null) return;
        _placed(outcome);
        _session.invalidate();
        if (mounted) setState(() {});

      case Tool.link:
        await _addLink(bounds);

      case Tool.redact:
        setState(() {
          _redactions.add(
            doc.TitanPdfRedactionRegion(
              pageIndex: page,
              left: bounds.left,
              top: bounds.top,
              width: bounds.width,
              height: bounds.height,
            ),
          );
        });
        if (!mounted) return;
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              '${_redactions.length} region'
              '${_redactions.length == 1 ? "" : "s"} marked. Nothing is '
              'removed until you apply them',
            ),
            action: SnackBarAction(
              label: 'Review',
              onPressed: () => _openPanel(_Panel.protect),
            ),
          ),
        );

      // Not dragged tools; the canvas never sends them here.
      case Tool.select ||
          Tool.highlight ||
          Tool.underline ||
          Tool.strikeOut ||
          Tool.squiggly ||
          Tool.note ||
          Tool.ink ||
          Tool.polygon:
        break;
    }
  }

  /// A link over a dragged box: to a web address, or to a page of this file.
  Future<void> _addLink(pdf.TitanPdfCanvasBounds bounds) async {
    final page = _pageIndex;
    final target = await showDialog<String>(
      context: context,
      builder: (context) => SimpleDialog(
        title: const Text('Link to'),
        children: [
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, 'url'),
            child: const Text('A web address'),
          ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, 'page'),
            child: const Text('A page in this document'),
          ),
        ],
      ),
    );
    if (target == null || !mounted) return;

    if (target == 'url') {
      final url = await promptText(
        context,
        title: 'Web address',
        hint: 'https://',
      );
      if (url == null || url.isEmpty || !mounted) return;
      _mark(
        () => pdf.addPdfCanvasUrlLink(
          id: _session.id,
          pageIndex: page,
          bounds: bounds,
          url: url,
        ),
      );
      return;
    }

    final typed = await promptText(
      context,
      title: 'Page number',
      hint: '1 to ${_session.pageCount}',
    );
    final number = int.tryParse(typed ?? '');
    if (number == null || !mounted) return;
    if (number < 1 || number > _session.pageCount) {
      _tell('This document has ${_session.pageCount} pages.');
      return;
    }
    _mark(
      () => pdf.addPdfCanvasPageLink(
        id: _session.id,
        pageIndex: page,
        bounds: bounds,
        targetPageIndex: number - 1,
      ),
    );
  }

  /// A tool that goes where it is tapped was used.
  Future<void> _onTapTool(Tool tool, pdf.TitanPdfCanvasPoint at) async {
    if (tool != Tool.note) return;
    final body = await promptText(context, title: 'Note');
    if (body == null || body.isEmpty || !mounted) return;
    _mark(
      () => pdf.addPdfCanvasNote(
        id: _session.id,
        pageIndex: _pageIndex,
        at: at,
        style: _annotationStyle,
        contents: body,
        author: _author,
      ),
    );
  }

  /// A tool drawn with the finger was used.
  ///
  /// Async only so the canvas can wait on it the way it waits on the dragged
  /// tools: what it is waiting for is the answer to "did anything land?".
  Future<void> _onStroke(
    Tool tool,
    List<pdf.TitanPdfCanvasPoint> points,
  ) async {
    switch (tool) {
      case Tool.ink:
        _mark(
          () => pdf.addPdfCanvasInk(
            id: _session.id,
            pageIndex: _pageIndex,
            strokes: [points],
            width: _strokeWidth,
            color: fromColor(_color),
          ),
        );
      case Tool.polygon:
        _mark(
          () => pdf.addPdfCanvasPolygon(
            id: _session.id,
            pageIndex: _pageIndex,
            closed: true,
            points: points,
            style: _annotationStyle,
            contents: '',
            author: _author,
          ),
        );
      default:
        break;
    }
  }

  /// The row under the page that sets how a mark is drawn.
  ///
  /// Only shown for tools it applies to: a colour row above Select says
  /// nothing about what the next touch will do.
  Widget _styleRow() {
    return SizedBox(
      height: 44,
      child: Row(
        children: [
          const SizedBox(width: 8),
          Expanded(
            child: ColorRow(selected: _color, onChanged: _chooseColor),
          ),
          if (_tool == Tool.ink || _tool.shape != null || _tool == Tool.polygon)
            SizedBox(
              width: 96,
              child: Slider(
                value: _strokeWidth,
                min: 0.5,
                max: 12,
                onChanged: (value) => setState(() => _strokeWidth = value),
              ),
            ),
          if (_tool == Tool.textBox || _tool == Tool.stamp)
            SizedBox(
              width: 96,
              child: Slider(
                value: _fontSize,
                min: 6,
                max: 48,
                onChanged: (value) => setState(() => _fontSize = value),
              ),
            ),
          const SizedBox(width: 8),
        ],
      ),
    );
  }

  // ---------------------------------------------------------- tool centre

  /// Swap in a document produced by a bytes-to-bytes operation.
  ///
  /// Merging, cropping, optimising, redacting and changing a password all
  /// rewrite the whole file rather than appending to it, so they hand back new
  /// bytes instead of editing the open session. The old session is closed and
  /// the new bytes opened, which keeps the engine, not this screen, the
  /// source of truth for what the document now is.
  Future<void> _replaceBytes(Uint8List bytes, String reason) async {
    if (!_finishTyping()) return;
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
      // The marks described regions of the document that no longer exists.
      _redactions.clear();
      _pageIndex = _pageIndex.clamp(0, replacement.pageCount - 1);
      _scannedPages = _countScannedPages();
    });
    old.dispose();
    if (mounted) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(reason)));
    }
  }

  /// Adopt a search the find panel ran, and where it got to.
  void _setSearch(text.TitanSearchQuery query, int cursor, int count) {
    if (!mounted) return;
    setState(() {
      _search = query.pattern.isEmpty ? null : query;
      _searchCursor = cursor;
      _searchCount = count;
    });
  }

  /// Step to the next or previous match, from the bar over the document.
  ///
  /// This is where stepping belongs: the find panel is a full screen and
  /// covers the page, so walking through matches from inside it would mean
  /// closing and reopening it for every one.
  void _stepSearch({required bool forward}) {
    final query = _search;
    if (query == null) return;
    final match = guardSync(
      context,
      () => forward
          ? text.findNext(
              id: _session.id,
              query: query,
              from: _searchCursor,
              wrap: true,
            )
          : text.findPrev(
              id: _session.id,
              query: query,
              before: _searchCursor,
              wrap: true,
            ),
    );
    if (match == null || !mounted) return;
    setState(() => _searchCursor = forward ? match.end : match.start);
    _goToPage(_pageOfOffset(match.start));
  }

  /// Which page a text offset falls on, using each page's own text range.
  int _pageOfOffset(int offset) {
    for (var index = 0; index < _session.pageCount; index++) {
      final page = _session.page(index);
      if (offset >= page.textStart && offset < page.textEnd) return index;
    }
    return _pageIndex;
  }

  /// A strip over the page saying what was searched for and how many matched.
  Widget _searchBar() {
    final scheme = Theme.of(context).colorScheme;
    final search = _search!;
    return Material(
      color: scheme.secondaryContainer,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 2, 4, 2),
        child: Row(
          children: [
            Icon(Icons.search, size: 16, color: scheme.onSecondaryContainer),
            const SizedBox(width: 8),
            Expanded(
              child: Text(
                _searchCount == 0
                    ? 'No matches for “${search.pattern}”'
                    : '${search.pattern} · $_searchCount '
                          'match${_searchCount == 1 ? "" : "es"}',
                style: TextStyle(
                  fontSize: 12,
                  color: scheme.onSecondaryContainer,
                ),
                overflow: TextOverflow.ellipsis,
              ),
            ),
            IconButton(
              icon: const Icon(Icons.keyboard_arrow_up, size: 20),
              tooltip: 'Previous match',
              visualDensity: VisualDensity.compact,
              color: scheme.onSecondaryContainer,
              onPressed: _searchCount == 0
                  ? null
                  : () => _stepSearch(forward: false),
            ),
            IconButton(
              icon: const Icon(Icons.keyboard_arrow_down, size: 20),
              tooltip: 'Next match',
              visualDensity: VisualDensity.compact,
              color: scheme.onSecondaryContainer,
              onPressed: _searchCount == 0
                  ? null
                  : () => _stepSearch(forward: true),
            ),
            IconButton(
              icon: const Icon(Icons.close, size: 18),
              tooltip: 'Clear search',
              visualDensity: VisualDensity.compact,
              color: scheme.onSecondaryContainer,
              onPressed: () => setState(() {
                _search = null;
                _searchCount = 0;
                _searchCursor = 0;
              }),
            ),
          ],
        ),
      ),
    );
  }

  /// Open one of the tool panels as a full screen.
  ///
  /// Full screen rather than a sheet: every one of these is a list the user
  /// works down, and a sheet on a phone leaves room for about three rows.
  Future<void> _openPanel(_Panel panel) async {
    if (!_finishTyping()) return;
    final feature = panel.feature;
    if (feature != null && !await requirePro(context, feature)) return;
    if (!mounted) return;
    final builder = switch (panel) {
      _Panel.pages => (BuildContext context) => PagesPanel(
        session: _session,
        onReplaceBytes: _replaceBytes,
      ),
      _Panel.comment => (BuildContext context) => _CommentsPanel(
        session: _session,
        onSelect: (id, page) {
          _goToPage(page);
          setState(() {
            _reading = false;
            _selection = {id};
          });
        },
      ),
      _Panel.forms => (BuildContext context) => FormsPanel(session: _session),
      _Panel.navigation => (BuildContext context) => OutlinePanel(
        session: _session,
        onGoToPage: _goToPage,
      ),
      _Panel.document => (BuildContext context) => DocumentPanel(
        session: _session,
        onReplaceBytes: _replaceBytes,
      ),
      _Panel.protect => (BuildContext context) => SecurityPanel(
        session: _session,
        onReplaceBytes: _replaceBytes,
        redactionRegions: _redactions,
      ),
      _Panel.sign => (BuildContext context) => SignaturePanel(
        session: _session,
        onReplaceBytes: _replaceBytes,
      ),
      _Panel.accessibility => (BuildContext context) => AccessibilityPanel(
        session: _session,
      ),
      _Panel.ocr => (BuildContext context) => OcrPanel(session: _session),
      _Panel.search => (BuildContext context) => SearchPanel(
        session: _session,
        onGoToPage: _goToPage,
        onSearch: _setSearch,
      ),
    };
    await Navigator.of(context).push(MaterialPageRoute(builder: builder));
    if (mounted) setState(() {});
  }

  /// Every panel, in one sheet.
  ///
  /// Built from `_Panel.values` rather than written out, so a panel cannot be
  /// added without a way to reach it: the same rule the tool row follows, and
  /// the one whose absence left eighteen features unreachable before.
  void _openToolCentre() {
    showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      builder: (context) => SafeArea(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Padding(
              padding: EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: Text('Tools'),
            ),
            Flexible(
              child: SingleChildScrollView(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    for (final panel in _Panel.values)
                      ListTile(
                        leading: Icon(panel.icon),
                        title: Text(panel.label),
                        trailing: panel.locked
                            ? const Icon(Icons.lock_outline, size: 18)
                            : null,
                        onTap: () {
                          Navigator.pop(context);
                          _openPanel(panel);
                        },
                      ),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  // ------------------------------------------------------------------ build

  @override
  Widget build(BuildContext context) {
    final pageCount = _session.pageCount;
    final dirty = _unwritten;
    final editingText = _canvasKey.currentState?.editing ?? false;
    // A phone has no room for a panel beside the page, so there it slides in
    // over it; anything wide enough keeps it open alongside, the way every
    // editor with a properties panel does.
    final roomForPanel = MediaQuery.sizeOf(context).width >= 840;
    final inspecting = !_reading && !editingText && _selection.isNotEmpty;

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
        key: _scaffold,
        // On a phone the panel is a drawer over the page; on a wide screen it
        // is already beside it, so there is nothing to slide in. It is offered
        // for the whole of Edit rather than only while something is selected,
        // because taking the drawer away while it is open is an error, and
        // opened from the Details button only, so a drag near the right edge
        // of a zoomed page still pans the page.
        endDrawer: roomForPanel
            ? null
            : Drawer(width: 360, child: _objectPanel()),
        endDrawerEnableOpenDragGesture: false,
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
            IconButton(
              icon: const Icon(Icons.tune),
              tooltip: 'Tools',
              onPressed: _openToolCentre,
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
                const PopupMenuItem(
                  value: 'share',
                  child: Text('Share a copy'),
                ),
                const PopupMenuItem(value: 'settings', child: Text('Settings')),
              ],
            ),
          ],
        ),
        body: Column(
          children: [
            if (_search != null) _searchBar(),
            if (!_reading && _scannedPages > 0) _scanBanner(),
            Expanded(
              child: Row(
                children: [
                  Expanded(
                    child: _reading
                        ? ReaderView(
                            key: _readerKey,
                            session: _session,
                            initialPage: _pageIndex,
                            // Reading is where a search is run from, so the
                            // matches have to be visible there rather than
                            // only counted.
                            highlight: _search?.pattern,
                            highlightCaseSensitive:
                                _search?.caseSensitive ?? false,
                            onPageChanged: (index) =>
                                setState(() => _pageIndex = index),
                          )
                        : ColoredBox(
                            color: Theme.of(
                              context,
                            ).colorScheme.surfaceContainerHigh,
                            child: Padding(
                              padding: const EdgeInsets.all(6),
                              child: PageCanvas(
                                key: _canvasKey,
                                session: _session,
                                pageIndex: _pageIndex,
                                tool: _tool,
                                selection: _selection,
                                showOutlines: _showOutlines,
                                redactions: _redactionsOnPage,
                                markColor: _color,
                                strokeWidth: _strokeWidth,
                                onSelectionChanged: (selection) =>
                                    setState(() => _selection = selection),
                                onReplaceBlock: _replaceBlock,
                                onBlockBounds: _setBlockBounds,
                                onElementBounds: _setElementBounds,
                                onMarkup: _addMarkup,
                                onDrawRectangle: _onDrawRectangle,
                                onTapTool: _onTapTool,
                                onStroke: _onStroke,
                                onRefusal: _tell,
                                // The bottom bar reads whether a paragraph is
                                // open, so it has to hear when that changes.
                                onEditingChanged: () {
                                  if (mounted) setState(() {});
                                },
                              ),
                            ),
                          ),
                  ),
                  if (inspecting && roomForPanel) ...[
                    const VerticalDivider(width: 1),
                    SizedBox(width: 340, child: _objectPanel()),
                  ],
                ],
              ),
            ),
            if (inspecting && !roomForPanel) _selectionBar(),
            if (!_reading && !editingText) _groupRail(),
            if (!_reading && !editingText && _tool != Tool.select) _styleRow(),
            if (!_reading) _bottomBar(editingText, pageCount),
          ],
        ),
      ),
    );
  }

  // ------------------------------------------------------------ the object

  /// Everything that can be done to what is selected.
  ///
  /// [Inspector] is roughly thirty engine calls: replace a picture, resize it
  /// to the point, describe it, restack it, lock it, duplicate it, delete it,
  /// recolour a mark, repoint a link. It has been in the tree since the app
  /// was written and nothing referenced it, so none of it could be reached
  /// from the page. This is the reference.
  Widget _objectPanel() {
    final scheme = Theme.of(context).colorScheme;
    return Material(
      color: scheme.surface,
      child: SafeArea(
        top: false,
        child: Column(
          children: [
            ListTile(
              dense: true,
              leading: const Icon(Icons.tune, size: 20),
              title: Text(_selectionTitle()),
              trailing: IconButton(
                icon: const Icon(Icons.close),
                tooltip: 'Deselect',
                onPressed: _deselect,
              ),
            ),
            const Divider(height: 1),
            Expanded(
              child: Inspector(
                session: _session,
                selection: _selection,
                pageIndex: _pageIndex,
                onChanged: _afterObjectEdit,
              ),
            ),
          ],
        ),
      ),
    );
  }

  /// A phone shows the object across the foot of the page rather than beside
  /// it, with the handful of things anyone does straight away and a way into
  /// the rest.
  Widget _selectionBar() {
    final ids = _selection.toList();
    final element = _selectedElement;
    return Material(
      color: Theme.of(context).colorScheme.secondaryContainer,
      child: SizedBox(
        height: 48,
        child: Row(
          children: [
            const SizedBox(width: 12),
            Expanded(
              child: Text(
                _selectionTitle(),
                overflow: TextOverflow.ellipsis,
                style: Theme.of(context).textTheme.labelLarge,
              ),
            ),
            if (element?.kind == pdf.TitanPdfCanvasElementKind.image)
              IconButton(
                icon: const Icon(Icons.photo_size_select_large),
                tooltip: 'Replace picture',
                onPressed: () => _replaceImage(element!.id),
              ),
            IconButton(
              icon: const Icon(Icons.copy_outlined),
              tooltip: 'Duplicate',
              onPressed: () {
                final outcome = guardSync(
                  context,
                  () => pdf.duplicatePdfCanvasElements(
                    id: _session.id,
                    elementIds: ids,
                  ),
                );
                if (outcome == null) return;
                _session.applyBatch(outcome);
                _afterObjectEdit();
              },
            ),
            IconButton(
              icon: const Icon(Icons.delete_outline),
              tooltip: 'Delete',
              onPressed: () {
                final outcome = guardSync(
                  context,
                  () => pdf.deletePdfCanvasElements(
                    id: _session.id,
                    elementIds: ids,
                  ),
                );
                if (outcome == null) return;
                _session.applyBatch(outcome);
                _afterObjectEdit();
              },
            ),
            TextButton.icon(
              icon: const Icon(Icons.chevron_right, size: 18),
              label: const Text('Details'),
              onPressed: () => _scaffold.currentState?.openEndDrawer(),
            ),
            const SizedBox(width: 4),
          ],
        ),
      ),
    );
  }

  /// The paragraph the selection is, when it is exactly one paragraph's runs.
  pdf.TitanPdfTextBlock? get _selectedParagraph {
    if (_selection.isEmpty) return null;
    try {
      for (final block in _session.textBlocks(_pageIndex)) {
        if (block.elementIds.length != _selection.length) continue;
        if (block.elementIds.every(_selection.contains)) return block;
      }
    } catch (error) {
      debugPrint('Text blocks unavailable: $error');
    }
    return null;
  }

  /// The objects on the page being shown. A page the engine will not hand
  /// over is still a page someone can read, so a failure here means "nothing
  /// selectable" rather than a broken screen.
  List<pdf.TitanPdfCanvasElement> get _pageElements {
    try {
      return _session.page(_pageIndex).elements;
    } catch (error) {
      debugPrint('Page objects unavailable: $error');
      return const [];
    }
  }

  /// The one object selected, when the selection is one object that is not a
  /// paragraph's runs.
  pdf.TitanPdfCanvasElement? get _selectedElement {
    if (_selection.length != 1) return null;
    for (final element in _pageElements) {
      if (element.id == _selection.first) return element;
    }
    return null;
  }

  String _selectionTitle() {
    if (_selection.isEmpty) return 'Nothing selected';
    // A paragraph is drawn as however many runs its producer happened to emit,
    // so its selection is a handful of element ids. Saying "7 objects
    // selected" about one sentence would be true of the file and useless to
    // the person reading it.
    if (_selectedParagraph != null) return 'Paragraph';
    if (_selection.length > 1) return '${_selection.length} objects selected';
    final element = _selectedElement;
    if (element == null) return 'Selected text';
    if (element.annotationKind != null) return element.annotationKind!;
    return switch (element.kind) {
      pdf.TitanPdfCanvasElementKind.image => 'Image',
      pdf.TitanPdfCanvasElementKind.vectorPath => 'Drawing',
      pdf.TitanPdfCanvasElementKind.shading => 'Gradient',
      pdf.TitanPdfCanvasElementKind.annotation => 'Mark',
      pdf.TitanPdfCanvasElementKind.text ||
      pdf.TitanPdfCanvasElementKind.ocrText => 'Text',
      _ => 'Object',
    };
  }

  Future<void> _replaceImage(int elementId) async {
    final picked = await Files.pickImage();
    if (picked == null || !mounted) return;
    final outcome = await guard(
      context,
      () => pdf.replacePdfCanvasImage(
        id: _session.id,
        elementId: elementId,
        bytes: picked.bytes,
      ),
    );
    if (outcome == null || !mounted) return;
    _session.applyOutcome(outcome);
    _afterObjectEdit();
  }

  void _deselect() {
    if (!mounted) return;
    setState(() => _selection = {});
    _closeObjectPanel();
  }

  /// Shut the drawer the panel lives in on a phone.
  ///
  /// `closeEndDrawer`, not `Navigator.pop`: a Scaffold's drawer is not a route,
  /// so popping the navigator would leave the document rather than close the
  /// panel.
  void _closeObjectPanel() {
    final scaffold = _scaffold.currentState;
    if (scaffold != null && scaffold.isEndDrawerOpen) {
      scaffold.closeEndDrawer();
    }
  }

  /// After the panel has changed something: keep only the ids that are still
  /// on the page.
  ///
  /// Deleting what is selected is the obvious case: the panel would otherwise
  /// go on offering to recolour an object that is gone, but duplicating and
  /// restacking renumber things too, and the engine is the only authority on
  /// what a page now holds.
  void _afterObjectEdit() {
    if (!mounted) return;
    final alive = {for (final element in _pageElements) element.id};
    final kept = _selection.where(alive.contains).toSet();
    setState(() => _selection = kept);
    if (kept.isEmpty) _closeObjectPanel();
  }

  // --------------------------------------------------------- arming a tool

  /// Put the armed tool down without leaving the editor: back to Select, where
  /// a touch reaches what is already on the page.
  ///
  /// The family stays open. Putting a pen down is not a reason to be moved out
  /// of the drawing tools, and the browser does the same.
  void _disarm() {
    if (!_finishTyping()) return;
    setState(() => _tool = Tool.select);
  }

  /// Put everything down and go back to reading.
  ///
  /// Reading is the state the user asked for by name: no tool armed, no boxes
  /// round the paragraphs, no handles, nothing over the page, just the
  /// document, scrolling. Before this there was no way out of editing except
  /// the Read/Edit control in the bar at the top; tapping the armed family
  /// simply re-armed it.
  void _putToolsDown() {
    if (!_finishTyping()) return;
    setState(() {
      _tool = Tool.select;
      _group = ToolGroup.edit;
      _selection = {};
      _reading = true;
    });
  }

  /// Which family of tools the row below shows.
  ///
  /// Two short rows rather than one long one: eighteen tools in a single
  /// scroller means hunting sideways for the one you want, on the screen with
  /// the least room to do it.
  Widget _groupRail() {
    final scheme = Theme.of(context).colorScheme;
    return SizedBox(
      height: 40,
      child: Row(
        children: [
          const SizedBox(width: 4),
          Expanded(
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                children: [
                  for (final group in ToolGroup.values)
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 2),
                      child: ChoiceChip(
                        avatar: Icon(group.icon, size: 16),
                        label: Text(group.label),
                        selected: _group == group,
                        // Tapping the armed family again puts every tool down
                        // and goes back to reading, which is the state with
                        // nothing over the page at all.
                        onSelected: (_) {
                          if (_group == group) {
                            _putToolsDown();
                            return;
                          }
                          setState(() {
                            _group = group;
                            // Opening a family shows its tools without arming
                            // one. It used to arm the first, which meant
                            // looking at the Draw menu put a pen in your hand,
                            // and then tapping the tool you actually wanted
                            // put it straight back down, because tapping the
                            // armed tool disarms it.
                            _tool = Tool.select;
                          });
                        },
                      ),
                    ),
                ],
              ),
            ),
          ),
          IconButton(
            icon: const Icon(Icons.tune),
            tooltip: 'Tools',
            visualDensity: VisualDensity.compact,
            color: scheme.onSurfaceVariant,
            onPressed: _openToolCentre,
          ),
        ],
      ),
    );
  }

  /// One row, because the page needs the rest of the screen.
  ///
  /// While a paragraph is open it says how to finish; otherwise it is the two
  /// things this app does and the way between pages, which has to be a button
  /// now that the page itself does not move.
  Widget _bottomBar(bool editingText, int pageCount) {
    final scheme = Theme.of(context).colorScheme;
    return Material(
      color: scheme.surfaceContainer,
      child: SafeArea(
        top: false,
        child: SizedBox(
          height: editingText ? 96 : 52,
          child: editingText
              ? Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    // Everything that can be changed about the text being
                    // typed. The row scrolls; the rest is behind its own
                    // button, because a phone is not as wide as this many
                    // controls.
                    if (_textTarget() case final target?)
                      TextToolbar(target: target, live: () => _textTarget()!),
                    SizedBox(
                      height: 52,
                      child: Row(
                        mainAxisAlignment: MainAxisAlignment.end,
                        children: [
                          TextButton(
                            onPressed: () =>
                                _canvasKey.currentState?.cancelEdit(),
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
                      ),
                    ),
                  ],
                )
              : Row(
                  children: [
                    const SizedBox(width: 4),
                    // Every tool of the armed group gets a control here, and
                    // `ToolGroup.check` proves every tool is in a group, so a
                    // tool can never be added without a way to arm it. They
                    // scroll: a phone's toolbar is narrower than the row.
                    Expanded(
                      child: SingleChildScrollView(
                        scrollDirection: Axis.horizontal,
                        child: Row(
                          children: [
                            for (final tool in _group.tools)
                              _ToolButton(
                                tool: tool,
                                selected: _tool == tool,
                                // Tapping the armed tool again disarms it:
                                // back to Select, where a touch reaches what
                                // is already on the page instead of adding
                                // something. There was no way to put a tool
                                // down at all before this.
                                onPressed: () => _tool == tool
                                    ? _disarm()
                                    : setState(() {
                                        _tool = tool;
                                        if (tool != Tool.select) {
                                          _selection = {};
                                        }
                                      }),
                              ),
                          ],
                        ),
                      ),
                    ),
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

/// Every tool panel the editor can open.
///
/// The enum is the list: [_EditorScreenState._openToolCentre] builds its sheet
/// from `values`, and [_EditorScreenState._openPanel] must name every one of
/// them or the switch does not compile. A panel therefore cannot be added
/// without a way to reach it, which is the rule that was missing when eighteen
/// working features sat in the tree unreferenced.
enum _Panel {
  pages('Organise pages', Icons.auto_awesome_mosaic_outlined, null),
  comment('Comments', Icons.comment_outlined, null),
  forms('Fill & sign', Icons.edit_note_outlined, null),
  navigation('Navigation', Icons.bookmark_outline, null),
  document('Document', Icons.article_outlined, null),
  protect('Protect', Icons.lock_outline, ProFeature.protect),
  sign('Sign', Icons.draw_outlined, null),
  accessibility('Accessibility', Icons.accessibility_new, null),
  ocr('Scan & OCR', Icons.document_scanner_outlined, ProFeature.ocr),
  search('Find & replace', Icons.search, null);

  const _Panel(this.label, this.icon, this.feature);

  final String label;
  final IconData icon;

  /// What opening this panel needs, or null when it needs nothing.
  final ProFeature? feature;

  /// Badge this as pro: it is gated and this user has not bought it.
  bool get locked => feature != null && Pro.locked(feature!);
}

/// Every mark in the document, as a list.
///
/// Reads the pages the session already holds rather than asking the engine
/// again: annotations arrive with the page, and a second pass over the whole
/// document to rediscover them would be work the session has already done.
class _CommentsPanel extends StatelessWidget {
  const _CommentsPanel({required this.session, required this.onSelect});

  final PdfSession session;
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
