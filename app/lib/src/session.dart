import 'package:flutter/foundation.dart';

import 'rust/api/document.dart' as doc;
import 'rust/api/pdf_canvas.dart' as pdf;

/// One open PDF, and the only place the app holds engine state.
///
/// Everything below is a thin call into `one_pdf`: the document model, the
/// undo stacks, the text, the geometry and the save semantics all live in
/// Rust. This class exists to cache what a widget tree would otherwise ask for
/// on every frame, the page list and the rendered page images, and to
/// invalidate that cache when an edit says the document moved.
///
/// The engine keeps three independent undo stacks, and they are deliberately
/// not merged here: the canvas, the form and the structure sessions each
/// record their own history, so each surface undoes its own work.
class PdfSession extends ChangeNotifier {
  PdfSession._(this.id, this.fileName, this.password, this._bytes, this._bytesRevision);

  /// Open bytes the host read from storage. Rust never touches the filesystem:
  /// an Android SAF `Uri` cannot be held there, so bytes cross instead.
  static Future<PdfSession> open(
    Uint8List bytes,
    String fileName, {
    String? password,
  }) async {
    final id = await doc.openDocument(
      bytes: bytes,
      format: doc.TitanFormat.pdf,
      password: password,
    );
    doc.documentRememberSource(id: id, bytes: bytes);
    final stats = doc.documentStats(id: id);
    return PdfSession._(id, fileName, password, bytes, stats.revision);
  }

  final int id;
  String fileName;
  final String? password;

  Uint8List _bytes;
  BigInt _bytesRevision;

  final Map<int, pdf.TitanPdfCanvasPage> _pages = {};

  /// The paragraphs on a page, as the engine groups them. Cached beside the
  /// page and for the same reason: the canvas wants them on every frame it
  /// paints, and grouping runs into blocks is real work.
  final Map<int, List<pdf.TitanPdfTextBlock>> _blocks = {};

  /// Rendered pages, oldest first: Dart's maps keep insertion order, which is
  /// what makes the eviction below least-recently-added rather than arbitrary.
  final Map<String, Uint8List> _renders = {};
  int _renderBytes = 0;
  int? _pageCount;

  /// How much drawn page the cache may hold.
  ///
  /// A count is the wrong unit now that the reader redraws for the zoom level:
  /// twenty-four thumbnails and twenty-four A4 pages at 4× differ by two orders
  /// of magnitude, and only one of those fits in a phone's heap.
  static const _maxRenderBytes = 48 * 1024 * 1024;

  bool canUndo = false;
  bool canRedo = false;
  bool _closed = false;

  /// How many times the caches have been dropped. A widget holding a drawing
  /// of a page compares this to know its drawing is out of date, without a
  /// bridge call per frame to ask the engine for its revision.
  int generation = 0;

  /// Refusals the engine raised on the last save attempt: things it will not
  /// silently approximate. Surfaced rather than swallowed.
  List<doc.TitanRefusal> refusals = const [];

  doc.TitanDocumentStats get stats => doc.documentStats(id: id);

  bool get dirty => stats.dirty;

  int get pageCount => _pageCount ??= pdf.pdfCanvasPageCount(id: id);

  /// The positioned canvas for one page: its size, rotation, text and every
  /// object on it with real geometry.
  pdf.TitanPdfCanvasPage page(int index) =>
      _pages[index] ??= pdf.pdfCanvasPage(id: id, pageIndex: index);

  /// The text blocks on one page: a paragraph, heading, list item or table
  /// cell each as one thing, however many runs the file drew it with.
  ///
  /// This is what the editor boxes, selects and rewrites. A run is whatever
  /// fragment the PDF's author happened to emit in one operation - often a
  /// word, sometimes a single character - and retyping those one at a time is
  /// not editing a document.
  List<pdf.TitanPdfTextBlock> textBlocks(int index) =>
      _blocks[index] ??= pdf.pdfCanvasTextBlocks(id: id, pageIndex: index);

  /// The same page, but only if it has already been read.
  ///
  /// [page] is a synchronous call across the bridge that parses a page's
  /// geometry, which is the right price for a page about to be drawn and the
  /// wrong one paid five hundred times to lay out a scroll bar. A caller that
  /// is estimating gets what is already known and nothing more.
  pdf.TitanPdfCanvasPage? cachedPage(int index) => _pages[index];

  /// The current bytes, re-encoded only when the document has actually moved.
  ///
  /// Encoding is what rendering needs, and an unchanged document hands back
  /// exactly the bytes it arrived as, so this is cheap until an edit lands.
  Future<Uint8List> bytes() async {
    if (stats.revision != _bytesRevision) {
      final encoded = await doc.encodeDocument(id: id);
      _bytes = encoded.bytes;
      _bytesRevision = encoded.revision;
    }
    return _bytes;
  }

  /// One page drawn to a PNG. Keyed on the revision, so an edit invalidates it
  /// and nothing else does.
  Future<Uint8List> render(int pageIndex, double scale) async {
    final source = await bytes();
    final key = '$pageIndex@${scale.toStringAsFixed(2)}@$_bytesRevision';
    final cached = _renders[key];
    if (cached != null) return cached;
    final png = await pdf.renderPdfPagePng(
      bytes: source,
      pageIndex: pageIndex,
      scale: scale,
    );
    _remember(key, png);
    return png;
  }

  /// Add a render, evicting the oldest until the cache is back under its
  /// ceiling. A single render larger than the whole budget is handed back but
  /// not kept: caching it would evict everything else to hold one page.
  void _remember(String key, Uint8List png) {
    if (png.length > _maxRenderBytes) return;
    while (_renders.isNotEmpty && _renderBytes + png.length > _maxRenderBytes) {
      final oldest = _renders.keys.first;
      _renderBytes -= _renders.remove(oldest)!.length;
    }
    _renders[key] = png;
    _renderBytes += png.length;
  }

  // ---------------------------------------------------------------- editing

  /// Record what an edit reported and drop everything it invalidated.
  void applyOutcome(pdf.TitanPdfCanvasEditOutcome outcome) {
    canUndo = outcome.canUndo;
    canRedo = outcome.canRedo;
    invalidate();
  }

  void applyBatch(pdf.TitanPdfCanvasBatchEditOutcome outcome) {
    canUndo = outcome.canUndo;
    canRedo = outcome.canRedo;
    invalidate();
  }

  /// After an edit made through a call that reports no outcome: a bookmark,
  /// the document's properties: ask the engine what can be undone now. The
  /// Undo button otherwise kept whatever the last page edit had said.
  void refreshAfterEdit() {
    final now = stats;
    canUndo = now.canUndo;
    canRedo = now.canRedo;
    invalidate();
  }

  void applyDocumentEdit(pdf.TitanPdfDocumentEditOutcome outcome) {
    canUndo = outcome.canUndo;
    canRedo = outcome.canRedo;
    invalidate();
  }

  /// Drop the caches and redraw. Structural edits move page indices, so the
  /// page count goes too.
  void invalidate() {
    _pages.clear();
    _blocks.clear();
    _renders.clear();
    _renderBytes = 0;
    _pageCount = null;
    generation++;
    notifyListeners();
  }

  void undo() => applyOutcome(pdf.undoPdfCanvas(id: id));

  void redo() => applyOutcome(pdf.redoPdfCanvas(id: id));

  // ------------------------------------------------------------------ saving

  /// Serialise for the host to write. The dirty flag is cleared only once the
  /// write has actually succeeded: see [confirmSaved].
  Future<doc.TitanEncodedDocument> encode() async {
    writeRecognisedText();
    refusals = doc.documentSaveRefusals(id: id);
    final encoded = await doc.encodeDocument(id: id);
    _bytes = encoded.bytes;
    _bytesRevision = encoded.revision;
    return encoded;
  }

  /// Recognised words become part of the file when it is saved: an invisible
  /// text layer over each scan, so the saved file can be searched and copied
  /// from in any reader, and the words are the scan's to edit again when it
  /// is opened. Written at the save, as the web app does, so the layer holds
  /// the words as they stand then; a page that already carries one keeps it in
  /// step with every edit on its own. The pages it was written on.
  List<int> writeRecognisedText() {
    final waiting = <int>[];
    for (var index = 0; index < pageCount; index++) {
      final page = pdf.pdfCanvasPage(id: id, pageIndex: index);
      final recognised = page.needsOcr &&
          page.ocrComplete &&
          page.mode == pdf.TitanPdfCanvasPageMode.original;
      if (recognised &&
          !page.elements.any(
            (element) =>
                element.decorationKind ==
                pdf.TitanPdfDocumentDecorationKind.ocrLayer,
          )) {
        waiting.add(index);
      }
    }
    if (waiting.isEmpty) return waiting;
    try {
      applyDocumentEdit(
        pdf.persistPdfOcrLayer(id: id, pageIndices: waiting),
      );
    } catch (_) {
      // Saved without the layer: the scan is kept as it was, only not
      // searchable, which is how it was before it was recognised.
      return const [];
    }
    return waiting;
  }

  Future<void> confirmSaved(BigInt revision) async {
    await doc.markSaved(id: id, encodedRevision: revision);
    notifyListeners();
  }

  /// Closes the engine handle. Safe to call twice: a document swapped out by
  /// a bytes-to-bytes operation is disposed by whoever replaced it, and the
  /// screen that owned it does not know that happened.
  @override
  void dispose() {
    if (_closed) return;
    _closed = true;
    doc.closeDocument(id: id);
    super.dispose();
  }
}
