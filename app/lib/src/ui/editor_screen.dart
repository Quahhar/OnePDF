import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../ads.dart';
import '../app/catalog.dart';
import '../app/file_panels.dart';
import '../app/i18n.dart';
import '../app/library.dart';
import '../app/theme.dart';
import '../app/widgets.dart';
import '../files.dart';
import '../font_library.dart';
import '../pdf_ocr.dart';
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
import 'reader.dart';
import 'text_toolbar.dart';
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
  const EditorScreen({
    super.key,
    required this.session,
    this.recoveredFrom,
    this.target,
    this.libraryId,
    this.made = false,
    this.mergeFiles = const [],
  });

  final PdfSession session;

  /// Where it was opened to go: a tool armed, or a panel open.
  final Target? target;

  /// Its entry in the library, which Save writes to.
  final String? libraryId;

  /// Made here (converted, or new), so not yet kept anywhere.
  final bool made;

  /// PDFs opened with it, waiting in Merge.
  final List<PickedFile> mergeFiles;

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
  late bool _neverSaved = widget.recoveredFrom != null || widget.made;

  late String? _libraryId = widget.libraryId;
  late List<PickedFile> _pendingMerge = widget.mergeFiles;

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
    final target = widget.target;
    if (target != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _go(target);
      });
    }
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
        _tell(t('Overlaps other text'));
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
    final text = await promptText(context, title: t('Text'), multiline: true);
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
            ? t('No text found')
            : tn('{n} word read', '{n} words read', result.wordsAdded),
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
                tn('{n} scanned page', '{n} scanned pages', _scannedPages),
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
                child: Text(t('Recognise')),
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
        title: Text(t('Can’t save all of it')),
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
            child: Text(t('Cancel')),
          ),
          if (!_session.refusals.any((refusal) => refusal.blocking))
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(t('Save anyway')),
            ),
        ],
      ),
    );
    return proceed == true;
  }


  /// Keeps the file in OnePDF: on this device, and in the account when
  /// signed in. "Save to device" and "Share" are in the menu beside it.
  Future<void> _save() async {
    if (!_finishTyping()) return;
    final encoded = await guard(context, _session.encode);
    if (encoded == null || !mounted) return;
    if (!await _confirmRefusals() || !mounted) return;
    final id = await Library.instance.remember(
      _session.fileName,
      encoded.bytes,
      pages: _session.pageCount,
      scanned: _scannedPages > 0,
      reuse: _libraryId,
    );
    if (!mounted) return;
    if (id == null) {
      toast(context, t('Not saved'));
      return;
    }
    _libraryId = id;
    await _session.confirmSaved(encoded.revision);
    _neverSaved = false;
    await _retireSnapshot();
    final session = _session;
    if (session.pageCount > 0) {
      unawaited(() async {
        try {
          await Library.instance.setThumbnail(id, await session.render(0, 0.35));
        } catch (_) {}
      }());
    }
    if (mounted) {
      setState(() {});
      toast(context, t('Saved'));
    }
    // Last, and only after the person has been told the save worked.
    await Ads.onTaskFinished();
  }

  /// A copy written wherever the person picks.
  Future<void> _saveToDevice() async {
    if (!_finishTyping()) return;
    final encoded = await guard(context, _session.encode);
    if (encoded == null || !mounted) return;
    if (!await _confirmRefusals() || !mounted) return;
    final path = await Files.save(_session.fileName, encoded.bytes);
    if (path == null || !mounted) return;
    toast(context, t('Saved {name}', {'name': _session.fileName}));
  }

  /// Hand a copy to another app. A copy: the working document stays here.
  Future<void> _share() async {
    if (!_finishTyping()) return;
    final encoded = await guard(context, _session.encode);
    if (encoded == null || !mounted) return;
    if (!await _confirmRefusals() || !mounted) return;
    final shared = await Files.share(_session.fileName, encoded.bytes);
    if (!mounted || shared) return;
    toast(context, t('Nothing on this device can take it.'));
  }

  /// Leaving with work outstanding, deliberately.
  Future<void> _confirmDiscard() async {
    final choice = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(t('Close without saving?')),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, 'stay'),
            child: Text(t('Keep editing')),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, 'discard'),
            child: Text(t('Discard')),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, 'save'),
            child: Text(t('Save')),
          ),
        ],
      ),
    );
    if (!mounted || choice == null || choice == 'stay') return;

    if (choice == 'save') {
      await _save();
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
      title: t('Go to page'),
      hint: '1 – ${_session.pageCount}',
      initial: '${_pageIndex + 1}',
      keyboardType: TextInputType.number,
    );
    if (answer == null || !mounted) return;
    final page = int.tryParse(answer.trim());
    if (page == null || page < 1 || page > _session.pageCount) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(t('No page {page}', {'page': answer}))),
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
        final body = await promptText(context, title: t('Text box'));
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
          title: t('Stamp'),
          hint: t('APPROVED'),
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
              tn('{n} area marked', '{n} areas marked', _redactions.length),
            ),
            action: SnackBarAction(
              label: t('Redact'),
              onPressed: () => _openPanel(PanelName.protect),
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
        title: Text(t('Link to')),
        children: [
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, 'url'),
            child: Text(t('A web address')),
          ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, 'page'),
            child: Text(t('A page in this document')),
          ),
        ],
      ),
    );
    if (target == null || !mounted) return;

    if (target == 'url') {
      final url = await promptText(
        context,
        title: t('Web address'),
        hint: t('https://'),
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
      title: t('Page number'),
      hint: '1 – ${_session.pageCount}',
    );
    final number = int.tryParse(typed ?? '');
    if (number == null || !mounted) return;
    if (number < 1 || number > _session.pageCount) {
      _tell(t('No page {page}', {'page': number}));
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
    final body = await promptText(context, title: t('Note'));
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
                    ? t('No matches.')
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
              tooltip: t('Previous match'),
              visualDensity: VisualDensity.compact,
              color: scheme.onSecondaryContainer,
              onPressed: _searchCount == 0
                  ? null
                  : () => _stepSearch(forward: false),
            ),
            IconButton(
              icon: const Icon(Icons.keyboard_arrow_down, size: 20),
              tooltip: t('Next match'),
              visualDensity: VisualDensity.compact,
              color: scheme.onSecondaryContainer,
              onPressed: _searchCount == 0
                  ? null
                  : () => _stepSearch(forward: true),
            ),
            IconButton(
              icon: const Icon(Icons.close, size: 18),
              tooltip: t('Clear search'),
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


  /// Open one of the whole-file panels, full screen.
  Future<void> _openPanel(PanelName name, {ConvertFormat? format}) async {
    if (!_finishTyping()) return;
    final merge = _pendingMerge;
    _pendingMerge = const [];
    final Widget page = switch (name) {
      PanelName.comments => _CommentsPanel(
        session: _session,
        onSelect: (id, page) {
          _goToPage(page);
          setState(() {
            _reading = false;
            _selection = {id};
          });
        },
      ),
      PanelName.forms => FormsPanel(session: _session),
      PanelName.sign => SignaturePanel(session: _session, onReplaceBytes: _replaceBytes),
      PanelName.pages => PagesPanel(session: _session, onReplaceBytes: _replaceBytes),
      PanelName.compress => CompressPanel(session: _session, onReplaceBytes: _replaceBytes),
      PanelName.merge => MergePanel(
        session: _session,
        onReplaceBytes: _replaceBytes,
        preset: merge,
      ),
      PanelName.split => SplitPanel(session: _session),
      PanelName.convert => ConvertPanel(
        session: _session,
        pageIndex: _pageIndex,
        format: format,
      ),
      PanelName.watermark => WatermarkPanel(session: _session),
      PanelName.pageNumbers => PageNumbersPanel(session: _session),
      PanelName.protect => SecurityPanel(
        session: _session,
        onReplaceBytes: _replaceBytes,
        redactionRegions: _redactions,
      ),
      PanelName.ocr => OcrPanel(session: _session),
      PanelName.find => SearchPanel(
        session: _session,
        onGoToPage: _goToPage,
        onSearch: _setSearch,
      ),
      PanelName.outline => OutlinePanel(session: _session, onGoToPage: _goToPage),
      PanelName.properties => DocumentPanel(session: _session, onReplaceBytes: _replaceBytes),
      PanelName.accessibility => AccessibilityPanel(session: _session),
    };
    await Navigator.of(context).push(MaterialPageRoute(builder: (_) => page));
    if (mounted) setState(() {});
  }

  /// Where the file arrived meaning to go: a tool armed, or a panel open.
  void _go(Target target) {
    if (target.tool case final tool?) {
      _arm(tool);
    } else if (target.panel case final panel?) {
      _openPanel(panel, format: target.format);
    }
  }

  /// Arm a tool: the page becomes editable, with the tool in hand.
  void _arm(Tool tool) {
    if (!_finishTyping()) return;
    setState(() {
      _reading = false;
      _tool = tool;
      _group = ToolGroup.values.firstWhere((group) => group.tools.contains(tool));
      if (tool != Tool.select) _selection = {};
    });
    // A scan has no text to edit until it is read.
    if (tool == Tool.select && _scannedPages > 0 && !_recognising) _recognise();
  }

  /// Every tool and panel, in one sheet with a handle, as on the web.
  Future<void> _openToolSheet() async {
    if (!_finishTyping()) return;
    final picked = await showModalBottomSheet<CatalogEntry>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (context) => DraggableScrollableSheet(
        expand: false,
        initialChildSize: 0.62,
        minChildSize: 0.3,
        maxChildSize: 0.94,
        builder: (context, scroll) => _ToolSheet(
          scroll: scroll,
          armed: _reading ? null : _tool,
        ),
      ),
    );
    if (picked != null && mounted) _go(picked.target);
  }

  Future<void> _rename() async {
    final stem = _session.fileName.replaceAll(RegExp(r'\.pdf$', caseSensitive: false), '');
    final name = await promptText(context, title: t('Rename'), initial: stem);
    if (name == null || name.trim().isEmpty || !mounted) return;
    setState(() => _session.fileName = '${name.trim()}.pdf');
    final id = _libraryId;
    if (id != null) await Library.instance.rename(id, name);
  }


  // ------------------------------------------------------------------ build

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    final pageCount = _session.pageCount;
    final dirty = _unwritten;
    final editingText = _canvasKey.currentState?.editing ?? false;
    // A phone has no room for a panel beside the page, so there it slides in
    // over it; anything wide enough keeps it open alongside.
    final roomForPanel = MediaQuery.sizeOf(context).width >= 840;
    final inspecting = !_reading && !editingText && _selection.isNotEmpty;

    return PopScope(
      canPop: !dirty && !editingText,
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) return;
        // Back while typing puts the paragraph down, keeping what was typed.
        if (editingText) {
          _finishTyping();
          return;
        }
        _confirmDiscard();
      },
      child: Scaffold(
        key: _scaffold,
        backgroundColor: p.n200,
        endDrawer: roomForPanel
            ? null
            : Drawer(width: 360, child: _objectPanel()),
        endDrawerEnableOpenDragGesture: false,
        appBar: _topBar(pageCount, dirty),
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
                            highlight: _search?.pattern,
                            highlightCaseSensitive:
                                _search?.caseSensitive ?? false,
                            onPageChanged: (index) =>
                                setState(() => _pageIndex = index),
                          )
                        : Padding(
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
                              onEditingChanged: () {
                                if (mounted) setState(() {});
                              },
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
            if (!_reading && !editingText && _tool != Tool.select) _styleRow(),
            if (editingText)
              _textBar()
            else if (_reading)
              _toolsHandle()
            else
              _toolStrip(),
          ],
        ),
      ),
    );
  }

  /// One slim row for the file, and one for the pages.
  PreferredSizeWidget _topBar(int pageCount, bool dirty) {
    final p = Palette.of(context);
    return PreferredSize(
      preferredSize: const Size.fromHeight(101),
      child: Material(
        color: p.bg,
        child: SafeArea(
          bottom: false,
          child: Column(
            children: [
              SizedBox(
                height: 56,
                child: Row(
                  children: [
                    IconButton(
                      tooltip: t('Back'),
                      icon: const Icon(Icons.arrow_back_ios_new_rounded, size: 20),
                      onPressed: () => Navigator.of(context).maybePop(),
                    ),
                    Expanded(
                      child: InkWell(
                        borderRadius: BorderRadius.circular(8),
                        onTap: _rename,
                        child: Padding(
                          padding: const EdgeInsets.symmetric(vertical: 8),
                          child: Text(
                            _session.fileName,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w700),
                          ),
                        ),
                      ),
                    ),
                    IconButton(
                      icon: const Icon(Icons.undo_rounded),
                      tooltip: t('Undo'),
                      onPressed: _session.canUndo
                          ? () {
                              _canvasKey.currentState?.cancelEdit();
                              setState(() => _selection = {});
                              _session.undo();
                            }
                          : null,
                    ),
                    IconButton(
                      icon: const Icon(Icons.redo_rounded),
                      tooltip: t('Redo'),
                      onPressed: _session.canRedo
                          ? () {
                              _canvasKey.currentState?.cancelEdit();
                              setState(() => _selection = {});
                              _session.redo();
                            }
                          : null,
                    ),
                    Padding(
                      padding: const EdgeInsets.only(left: 2, right: 4),
                      child: FilledButton(
                        style: FilledButton.styleFrom(
                          padding: const EdgeInsets.symmetric(horizontal: 18),
                          minimumSize: const Size(0, 42),
                        ),
                        onPressed: _save,
                        child: Text(t('Save')),
                      ),
                    ),
                  ],
                ),
              ),
              SizedBox(
                height: 44,
                child: Row(
                  children: [
                    IconButton(
                      icon: const Icon(Icons.chevron_left_rounded),
                      tooltip: t('Previous page'),
                      onPressed: _pageIndex > 0 ? () => _goToPage(_pageIndex - 1) : null,
                    ),
                    InkWell(
                      borderRadius: BorderRadius.circular(8),
                      onTap: _promptGoToPage,
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 8),
                        child: Text(
                          t('Page {page} of {count}', {'page': _pageIndex + 1, 'count': pageCount}),
                          style: TextStyle(color: p.n800, fontSize: 15),
                        ),
                      ),
                    ),
                    IconButton(
                      icon: const Icon(Icons.chevron_right_rounded),
                      tooltip: t('Next page'),
                      onPressed: _pageIndex < pageCount - 1
                          ? () => _goToPage(_pageIndex + 1)
                          : null,
                    ),
                    if (dirty)
                      Padding(
                        padding: const EdgeInsets.only(left: 4),
                        child: Tooltip(
                          message: t('Unsaved'),
                          child: Container(
                            width: 8,
                            height: 8,
                            decoration: BoxDecoration(color: p.accent, shape: BoxShape.circle),
                          ),
                        ),
                      ),
                    const Spacer(),
                    IconButton(
                      icon: const Icon(Icons.search_rounded),
                      tooltip: t('Find'),
                      onPressed: () => _openPanel(PanelName.find),
                    ),
                    PopupMenuButton<String>(
                      tooltip: t('More'),
                      icon: const Icon(Icons.more_vert_rounded),
                      onSelected: (value) => switch (value) {
                        'device' => _saveToDevice(),
                        'share' => _share(),
                        'outlines' => setState(() => _showOutlines = !_showOutlines),
                        _ => null,
                      },
                      itemBuilder: (context) => [
                        PopupMenuItem(
                          value: 'device',
                          child: ListTile(
                            contentPadding: EdgeInsets.zero,
                            leading: const Icon(Icons.download_rounded),
                            title: Text(t('Save to device')),
                          ),
                        ),
                        PopupMenuItem(
                          value: 'share',
                          child: ListTile(
                            contentPadding: EdgeInsets.zero,
                            leading: const Icon(Icons.share_outlined),
                            title: Text(t('Share')),
                          ),
                        ),
                        if (!_reading)
                          PopupMenuItem(
                            value: 'outlines',
                            child: ListTile(
                              contentPadding: EdgeInsets.zero,
                              leading: Icon(
                                _showOutlines
                                    ? Icons.check_box_outlined
                                    : Icons.check_box_outline_blank_rounded,
                              ),
                              title: Text(t('Paragraph boxes')),
                            ),
                          ),
                      ],
                    ),
                    const SizedBox(width: 4),
                  ],
                ),
              ),
              Divider(height: 1, color: p.n300),
            ],
          ),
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
                tooltip: t('Deselect'),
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
                tooltip: t('Replace picture'),
                onPressed: () => _replaceImage(element!.id),
              ),
            IconButton(
              icon: const Icon(Icons.copy_outlined),
              tooltip: t('Duplicate'),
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
              tooltip: t('Delete'),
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
              label: Text(t('Details')),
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
    if (_selection.isEmpty) return t('Nothing selected');
    // A paragraph is drawn as however many runs its producer happened to emit,
    // so its selection is a handful of element ids. Saying "7 objects
    // selected" about one sentence would be true of the file and useless to
    // the person reading it.
    if (_selectedParagraph != null) return t('Paragraph');
    if (_selection.length > 1) {
      return tn('{n} object selected', '{n} objects selected', _selection.length);
    }
    final element = _selectedElement;
    if (element == null) return t('Selected text');
    if (element.annotationKind != null) return annotationLabel(element.annotationKind!);
    return switch (element.kind) {
      pdf.TitanPdfCanvasElementKind.image => t('Image'),
      pdf.TitanPdfCanvasElementKind.vectorPath => t('Drawing'),
      pdf.TitanPdfCanvasElementKind.shading => t('Gradient'),
      pdf.TitanPdfCanvasElementKind.annotation => t('Mark'),
      pdf.TitanPdfCanvasElementKind.text ||
      pdf.TitanPdfCanvasElementKind.ocrText => t('Text'),
      _ => t('Object'),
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


  /// The handle the tools sheet is pulled up by.
  Widget _toolsHandle() {
    final p = Palette.of(context);
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: _openToolSheet,
      onVerticalDragEnd: (details) {
        if ((details.primaryVelocity ?? 0) < 0) _openToolSheet();
      },
      child: Container(
        width: double.infinity,
        decoration: BoxDecoration(
          color: p.surface,
          borderRadius: const BorderRadius.vertical(top: Radius.circular(24)),
          border: Border(top: BorderSide(color: p.n300)),
        ),
        child: SafeArea(
          top: false,
          child: SizedBox(
            height: 56,
            child: Column(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                Container(
                  width: 40,
                  height: 5,
                  decoration: BoxDecoration(
                    color: p.n500,
                    borderRadius: BorderRadius.circular(3),
                  ),
                ),
                const SizedBox(height: 8),
                Text(
                  t('Tools'),
                  style: TextStyle(fontSize: 16, fontWeight: FontWeight.w700, color: p.n800),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  /// The armed tool's family, the way back to the sheet, and Done.
  Widget _toolStrip() {
    final p = Palette.of(context);
    return Material(
      color: p.surface,
      child: SafeArea(
        top: false,
        child: SizedBox(
          height: 60,
          child: Row(
            children: [
              const SizedBox(width: 4),
              IconButton(
                tooltip: t('Tools'),
                icon: const Icon(Icons.grid_view_rounded),
                onPressed: _openToolSheet,
              ),
              Expanded(
                child: ListView(
                  scrollDirection: Axis.horizontal,
                  children: [
                    for (final tool in _group.tools)
                      _ToolButton(
                        tool: tool,
                        selected: _tool == tool,
                        onPressed: () => _tool == tool && tool != Tool.select
                            ? _disarm()
                            : _arm(tool),
                      ),
                  ],
                ),
              ),
              Padding(
                padding: const EdgeInsets.only(right: 8),
                child: IconButton.filled(
                  tooltip: t('Done'),
                  color: p.onAccent,
                  icon: const Icon(Icons.check_rounded),
                  onPressed: _putToolsDown,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// While a paragraph is open: its formatting, and how to finish.
  Widget _textBar() {
    final p = Palette.of(context);
    return Material(
      color: p.surface,
      child: SafeArea(
        top: false,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (_textTarget() case final target?)
              TextToolbar(target: target, live: () => _textTarget()!),
            SizedBox(
              height: 52,
              child: Row(
                mainAxisAlignment: MainAxisAlignment.end,
                children: [
                  TextButton(
                    onPressed: () => _canvasKey.currentState?.cancelEdit(),
                    child: Text(t('Cancel')),
                  ),
                  const SizedBox(width: 8),
                  FilledButton.icon(
                    onPressed: _finishTyping,
                    icon: const Icon(Icons.check_rounded, size: 18),
                    label: Text(t('Done')),
                  ),
                  const SizedBox(width: 12),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Every tool and whole-file job, by section, with a search over them.
class _ToolSheet extends StatefulWidget {
  const _ToolSheet({required this.scroll, required this.armed});

  final ScrollController scroll;
  final Tool? armed;

  @override
  State<_ToolSheet> createState() => _ToolSheetState();
}

class _ToolSheetState extends State<_ToolSheet> {
  var _query = '';

  @override
  Widget build(BuildContext context) {
    final searching = _query.trim().isNotEmpty;
    final entries = searching ? searchCatalog(_query) : catalog;
    Widget tile(CatalogEntry entry) => SquareTile(
      icon: entry.icon,
      label: entry.label,
      selected: entry.target.tool != null && entry.target.tool == widget.armed,
      onTap: () => Navigator.pop(context, entry),
    );
    return ListView(
      controller: widget.scroll,
      padding: const EdgeInsets.fromLTRB(16, 0, 16, 24),
      children: [
        Text(
          t('Tools'),
          style: Theme.of(context).textTheme.headlineSmall,
        ),
        const SizedBox(height: 12),
        TextField(
          onChanged: (value) => setState(() => _query = value),
          decoration: InputDecoration(
            hintText: t('Find a tool'),
            prefixIcon: const Icon(Icons.search_rounded),
          ),
        ),
        if (searching) ...[
          const SizedBox(height: 16),
          TileGrid(columns: 4, spacing: 8, children: [for (final e in entries) tile(e)]),
        ] else
          for (final section in Section.values)
            if (entries.any((e) => e.section == section)) ...[
              SectionLabel(section.label),
              TileGrid(
                columns: 4,
                spacing: 8,
                children: [
                  for (final e in entries.where((e) => e.section == section)) tile(e),
                ],
              ),
            ],
      ],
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
    final p = Palette.of(context);
    final color = selected ? p.accent800 : p.n800;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 3, vertical: 8),
      child: Material(
        color: selected ? p.accent200 : Colors.transparent,
        borderRadius: BorderRadius.circular(14),
        child: InkWell(
          onTap: onPressed,
          borderRadius: BorderRadius.circular(14),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12),
            child: Row(
              children: [
                Icon(toolIcon(tool), size: 20, color: color),
                const SizedBox(width: 8),
                Text(
                  t(toolEnglish(tool)),
                  style: TextStyle(
                    fontSize: 15,
                    fontWeight: selected ? FontWeight.w600 : FontWeight.w500,
                    color: color,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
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
      appBar: AppBar(title: Text(t('All comments'))),
      body: marks.isEmpty
          ? EmptyState(
              t('No comments'),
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
                  title: Text(annotationLabel(mark.annotationKind ?? '')),
                  subtitle: Text(
                    mark.text?.isNotEmpty == true
                        ? mark.text!
                        : t('Page {n}', {'n': mark.pageIndex + 1}),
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
