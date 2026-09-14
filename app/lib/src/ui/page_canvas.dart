import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../rust/api/pdf_canvas.dart' as pdf;
import '../session.dart';
import 'common.dart';
import 'tools.dart';

/// Which corner of the selection a resize drag has hold of.
enum _Handle { topLeft, topRight, bottomLeft, bottomRight }

/// One page: the engine's rasterisation, the paragraphs on it, and the touches
/// that edit them.
///
/// The page pans and zooms the way every document on a phone does, because
/// text that cannot be reached or read cannot be edited. A one-finger drag
/// scrolls and a pinch zooms; everything else a touch does is about text:
///
/// - **Tap a paragraph** to type in it, with the caret where the finger landed.
/// - **Long-press a paragraph** to pick it up. Keep dragging to move it, or
///   drag one of its corners afterwards to re-wrap it.
/// - With **Add text**, tap or drag a box to start a new paragraph.
///
/// The unit of editing is the paragraph. The engine reports a page's text as
/// blocks — a paragraph, heading, list item or table cell, however many runs
/// the file drew it with — and every touch here acts on one of those.
class PageCanvas extends StatefulWidget {
  const PageCanvas({
    super.key,
    required this.session,
    required this.pageIndex,
    required this.tool,
    required this.selection,
    required this.showOutlines,
    required this.onSelectionChanged,
    required this.onReplaceBlock,
    required this.onBlockBounds,
    required this.onAddText,
    required this.onRefusal,
    required this.onEditingChanged,
  });

  final PdfSession session;
  final int pageIndex;
  final Tool tool;
  final Set<int> selection;

  /// Box the paragraphs, so what can be edited is visible before anything is
  /// touched.
  final bool showOutlines;

  final ValueChanged<Set<int>> onSelectionChanged;

  /// A paragraph rewritten. Returns whether the engine accepted it: a refused
  /// rewrite leaves the editor open with every typed character still in it,
  /// because the refusal is about one character and the rest is the user's
  /// work.
  final bool Function(List<int> elementIds, String text) onReplaceBlock;

  /// A paragraph moved, or re-wrapped into a new frame.
  final void Function(List<int> elementIds, pdf.TitanPdfCanvasBounds bounds)
  onBlockBounds;

  /// Where a new paragraph goes: a box drawn, or a spot tapped, with Add text.
  final ValueChanged<pdf.TitanPdfCanvasBounds> onAddText;

  /// Why the thing the user just reached for cannot be edited. Said out loud,
  /// because a touch that silently does nothing reads as a broken app.
  final ValueChanged<String> onRefusal;

  /// A paragraph opened or closed for typing, so the screen around the page
  /// can swap its controls for Done and Cancel.
  final VoidCallback onEditingChanged;

  @override
  State<PageCanvas> createState() => PageCanvasState();
}

class PageCanvasState extends State<PageCanvas>
    with SingleTickerProviderStateMixin {
  static const _maxZoom = 6.0;

  /// How far from a paragraph a fingertip may land and still mean it, in
  /// logical pixels on screen. A finger covers far more than the 2pt a
  /// paragraph's box used to be inflated by, and small type on a phone is a
  /// few pixels tall.
  static const _touchSlop = 12.0;

  /// The square a corner handle answers to, in logical pixels on screen.
  static const _handleReach = 44.0;

  /// Text opened for typing is zoomed to [_readableFont] when it would
  /// otherwise sit on screen smaller than [_smallestLegibleFont].
  static const _readableFont = 16.0;
  static const _smallestLegibleFont = 12.0;

  /// How much room a paragraph being typed keeps from the edges of the view:
  /// little across, so a line is not cut for the sake of a border, and a line's
  /// worth above and below.
  static const _editMargin = EdgeInsets.symmetric(horizontal: 8, vertical: 24);

  final _viewer = TransformationController();
  late final AnimationController _flight = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 260),
  )..addListener(_onFlight);
  Matrix4Tween? _flightPath;

  /// Where the view was before opening a paragraph zoomed in on it, to go back
  /// to when the editor closes.
  Matrix4? _viewBeforeEdit;
  final _pageKey = GlobalKey();

  Size _viewport = Size.zero;

  /// Page points to logical pixels at a zoom of one.
  double _factor = 1;

  /// The zoom the page last came to rest at.
  double _zoom = 1;
  double _renderScale = 2;

  pdf.TitanPdfTextBlock? _editingBlock;
  final _editController = TextEditingController();
  final _editFocus = FocusNode();

  /// The colour of the page around the paragraph being typed, so the editor
  /// covers the old text with paper rather than with a white patch.
  Color _paperColor = Colors.white;

  /// The colour of the type in that paragraph, read from the same pixels,
  /// for a paragraph that states none of its own — recognised words on a scan,
  /// whose ink is whatever the scan was printed in. The engine sets retyped
  /// words in that ink, so what is typed is shown in it too.
  Color? _inkColor;

  /// What was just typed, drawn until the engine's own drawing of it lands,
  /// so the old text never flashes back between Done and the redraw.
  _Typeset? _pending;
  int _pendingGeneration = 0;
  Timer? _pendingTimeout;

  /// The page as last drawn, and its pixels once something has asked for
  /// them.
  ui.Image? _paper;
  ByteData? _paperPixels;

  Rect? _draft;
  Offset? _dragStart;
  Offset? _dragNow;
  pdf.TitanPdfTextBlock? _dragBlock;
  bool _moving = false;
  _Handle? _resizing;
  Rect? _resizeOrigin;

  pdf.TitanPdfCanvasPage get _page => widget.session.page(widget.pageIndex);

  /// True while a paragraph is open for typing.
  bool get editing => _editingBlock != null;

  Size get _contentSize => Size(_viewport.width, _page.height * _factor);

  /// Two pixels on screen, at whatever zoom the page is at.
  double get _cursorWidth => 2 / _zoom;

  @override
  void initState() {
    super.initState();
    _editController.addListener(_onTyping);
  }

  @override
  void didUpdateWidget(PageCanvas oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.pageIndex != widget.pageIndex ||
        oldWidget.session != widget.session) {
      // Fields only: this runs inside the parent's build, which is already
      // rebuilding this state and cannot be told to rebuild itself.
      _editFocus.unfocus();
      _editingBlock = null;
      _stopFlight();
      _viewer.value = Matrix4.identity();
      _zoom = 1;
      _renderScale = 2;
      _clearPending();
      _resetDrag();
    }
  }

  @override
  void dispose() {
    _pendingTimeout?.cancel();
    _flight.dispose();
    _viewer.dispose();
    _editController.dispose();
    _editFocus.dispose();
    _paper?.dispose();
    super.dispose();
  }

  /// The paragraphs on this page. A page the engine cannot group is still a
  /// page someone can read, so a failure here draws no boxes rather than
  /// taking the canvas down with it.
  List<pdf.TitanPdfTextBlock> get _blocks {
    try {
      return widget.session.textBlocks(widget.pageIndex);
    } catch (error) {
      debugPrint('Text blocks unavailable: $error');
      return const [];
    }
  }

  /// The block the selection is, when it is exactly one block's runs.
  pdf.TitanPdfTextBlock? get _selectedBlock {
    final selection = widget.selection;
    if (selection.isEmpty) return null;
    for (final block in _blocks) {
      if (block.elementIds.length != selection.length) continue;
      if (block.elementIds.every(selection.contains)) return block;
    }
    return null;
  }

  pdf.TitanPdfTextBlock? _blockAt(Offset at) => blockNear(
    _blocks,
    at,
    _touchSlop / (_factor * _viewer.value.getMaxScaleOnAxis()),
  );

  /// Page points to the page widget's own pixels.
  Rect _onPage(pdf.TitanPdfCanvasBounds bounds) => Rect.fromLTWH(
    bounds.left * _factor,
    bounds.top * _factor,
    bounds.width * _factor,
    bounds.height * _factor,
  );

  Offset _toPoints(Offset local) => local / _factor;

  /// A pointer's position on the page, in points, wherever on screen it is.
  Offset? _pointsOf(Offset global) {
    final box = _pageKey.currentContext?.findRenderObject();
    if (box is! RenderBox || !box.attached) return null;
    return _toPoints(box.globalToLocal(global));
  }

  // ---------------------------------------------------------------- viewing

  void _flyTo(Matrix4 target) {
    if (target == _viewer.value) return;
    _flightPath = Matrix4Tween(begin: _viewer.value.clone(), end: target);
    _flight
      ..stop()
      ..value = 0
      ..forward();
  }

  void _onFlight() {
    final path = _flightPath;
    if (path == null) return;
    _viewer.value = path.transform(
      Curves.easeOutCubic.transform(_flight.value),
    );
    if (_flight.isCompleted) {
      _flightPath = null;
      _settleZoom();
    }
  }

  void _stopFlight() {
    if (_flight.isAnimating) _flight.stop();
    _flightPath = null;
  }

  /// The page came to rest: redraw it sharp enough for the zoom it is at.
  ///
  /// On rest rather than continuously, because rendering mid-pinch queues a
  /// bridge call per frame only to throw it away, and the scaled bitmap is a
  /// perfectly good preview until the fingers lift.
  void _settleZoom() {
    if (!mounted) return;
    final zoom = _viewer.value.getMaxScaleOnAxis();
    final density = MediaQuery.devicePixelRatioOf(context);
    final wanted = (_factor * zoom * density).clamp(2.0, 4.0);
    // Half steps, so a slightly different pinch reuses a render already made.
    final stepped = (wanted * 2).ceilToDouble() / 2;
    if (zoom == _zoom && stepped == _renderScale) return;
    setState(() {
      _zoom = zoom;
      _renderScale = stepped;
    });
  }

  /// Keep the caret on screen: above the keyboard, and inside the viewport
  /// however far the paragraph runs.
  ///
  /// Nothing else will. A text field asks the nearest scrollable to reveal
  /// its caret, and a zoomable page is not a scrollable.
  void _followCaret() {
    if (!mounted || !editing || _viewport.isEmpty) return;
    final render = _editFocus.context
        ?.findAncestorStateOfType<EditableTextState>()
        ?.renderEditable;
    final pageBox = _pageKey.currentContext?.findRenderObject();
    if (render == null || !render.attached || pageBox is! RenderBox) return;
    final selection = _editController.selection;
    final offset = selection.isValid
        ? selection.extentOffset
        : _editController.text.length;
    final toPage = render.getTransformTo(pageBox);
    final caret = MatrixUtils.transformRect(
      toPage,
      render.getLocalRectForCaret(TextPosition(offset: offset)),
    );
    final editor = MatrixUtils.transformRect(toPage, Offset.zero & render.size);
    final base = _flightPath?.end ?? _viewer.value;
    final scale = base.getMaxScaleOnAxis();
    final room = _editMargin.deflateSize(_viewport);
    // The whole paragraph when it fits, so the lines around the one being
    // typed can be read too; otherwise the caret's line and a line either side.
    final around = caret.inflate(caret.height * 0.75);
    final across = editor.width * scale <= room.width;
    final down = editor.height * scale <= room.height;
    final next = matrixShowing(
      target: Rect.fromLTRB(
        across ? editor.left : around.left,
        down ? editor.top : around.top,
        across ? editor.right : around.right,
        down ? editor.bottom : around.bottom,
      ),
      scale: scale,
      viewport: _viewport,
      content: _contentSize,
      current: base,
      margin: _editMargin,
    );
    final path = _flightPath;
    if (path != null) {
      path.end = next;
    } else if (next != _viewer.value) {
      _viewer.value = next;
    }
  }

  /// Zoom small type up to something a person can read while typing it, and
  /// bring the paragraph into view — all of it when it fits across the screen,
  /// or the spot that was tapped when it does not.
  void _bringToReadingSize(pdf.TitanPdfTextBlock block, Offset? at) {
    if (_viewport.isEmpty) return;
    final current = _viewer.value;
    final frame = _onPage(block.bounds);
    final scale = readingScale(
      fontOnScreen: block.fontSize * _factor,
      widthOnScreen: frame.width,
      viewportWidth: _viewport.width - _editMargin.horizontal,
      current: current.getMaxScaleOnAxis(),
      readable: _readableFont,
      legible: _smallestLegibleFont,
      maxScale: _maxZoom,
    );
    // How much of the page, across, the view holds at that scale.
    final room = (_viewport.width - _editMargin.horizontal) / scale;
    final x = (at?.dx ?? block.bounds.left) * _factor;
    // All of the paragraph when it fits. When it does not, the stretch that
    // does — from its left edge, where its lines are read from, unless the
    // touch was further along than that.
    final double left;
    final double right;
    if (frame.width <= room) {
      left = frame.left;
      right = frame.right;
    } else if (x <= frame.left + room) {
      left = frame.left;
      right = frame.left + room;
    } else {
      left = x - room / 2;
      right = x + room / 2;
    }
    _flyTo(
      matrixShowing(
        target: Rect.fromLTRB(left, frame.top, right, frame.bottom),
        scale: scale,
        viewport: _viewport,
        content: _contentSize,
        current: current,
        margin: _editMargin,
      ),
    );
  }

  // ------------------------------------------------------------------ typing

  /// Open a paragraph for typing, with the caret at [at] — page points — or at
  /// the end of the text.
  ///
  /// The unit is the block, not the run. A run is whatever fragment the file's
  /// author emitted in one operation — often a word, sometimes one glyph — so
  /// retyping one meant editing a document a word at a time with nothing
  /// moving to make room. The engine re-wraps what is typed inside the block's
  /// own frame instead.
  void editBlock(pdf.TitanPdfTextBlock block, {Offset? at}) {
    final refusal = block.refusal;
    if (refusal != null) {
      widget.onRefusal(refusal);
      return;
    }
    final caret = at == null
        ? block.text.length
        : caretOffsetAt(block, at, _styleFor(block, 1));
    // Before the editor exists, so this is not heard as typing.
    _editController.value = TextEditingValue(
      text: block.text,
      selection: TextSelection.collapsed(offset: caret),
    );
    if (widget.selection.isNotEmpty) widget.onSelectionChanged(const {});
    setState(() {
      _editingBlock = block;
      _paperColor = _paperBehind(block) ?? Colors.white;
      _inkColor = _inkIn(block, _paperColor);
      _resetDrag();
    });
    widget.onEditingChanged();
    // The view the reader chose, so closing the editor can give it back. Kept
    // from the first paragraph when a second is opened straight after, and
    // taken from where a flight is heading when the view is still moving.
    _viewBeforeEdit ??= (_flightPath?.end ?? _viewer.value).clone();
    _bringToReadingSize(block, at);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _editingBlock != block) return;
      _editFocus.requestFocus();
      _followCaret();
    });
  }

  void _onTyping() {
    if (!editing) return;
    // A one-line paragraph widens as it is typed into, so its frame is laid
    // out again with every change.
    setState(() {});
    WidgetsBinding.instance.addPostFrameCallback((_) => _followCaret());
  }

  /// Hand the typed text to the engine and close the editor.
  ///
  /// Returns false when the engine refused it. The editor then stays open with
  /// the text intact — closing it would throw away everything that was typed
  /// because of one character the document has no glyph for.
  bool commitEdit() {
    final block = _editingBlock;
    if (block == null) return true;
    final text = _editController.text;
    if (text == block.text) {
      _closeEditor();
      return true;
    }
    final typeset = _typesetFor(block, text);
    if (!widget.onReplaceBlock(block.elementIds.toList(), text)) {
      _editFocus.requestFocus();
      return false;
    }
    _showPending(typeset, widget.session.generation);
    _closeEditor();
    return true;
  }

  void cancelEdit() => _closeEditor();

  void _closeEditor() {
    if (_editingBlock == null) return;
    _editFocus.unfocus();
    setState(() => _editingBlock = null);
    widget.onEditingChanged();
    // Give back the view the reader had before typing zoomed in, so the edit is
    // seen in its page rather than cut off at the edge of a close-up. A frame
    // later, because the same tap may have opened another paragraph, which
    // keeps the view for when it closes.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || editing) return;
      final back = _viewBeforeEdit;
      _viewBeforeEdit = null;
      if (back != null) _flyTo(back);
    });
  }

  void _showPending(_Typeset typeset, int generation) {
    _pendingTimeout?.cancel();
    setState(() {
      _pending = typeset;
      _pendingGeneration = generation;
    });
    // A redraw that never arrives must not leave a stale picture on the page.
    _pendingTimeout = Timer(const Duration(seconds: 8), () {
      if (mounted) setState(_clearPending);
    });
  }

  void _clearPending() {
    _pending = null;
    _pendingTimeout?.cancel();
    _pendingTimeout = null;
  }

  void _onPageImage(ui.Image image, int generation) {
    _paper?.dispose();
    _paper = image.clone();
    _paperPixels = null;
    if (_pending != null && generation >= _pendingGeneration) {
      setState(_clearPending);
    }
  }

  /// The colour of the page just outside a paragraph, from pixels already
  /// read. Null until they have been; reading them starts here.
  Color? _paperBehind(pdf.TitanPdfTextBlock block) {
    final image = _paper;
    if (image == null) return null;
    final pixels = _paperPixels;
    if (pixels == null) {
      unawaited(_readPaper(image, block));
      return null;
    }
    final scale = image.width / _page.width;
    final around = rectOfBounds(block.bounds).inflate(2);
    return paperColor(
      pixels,
      image.width,
      image.height,
      Rect.fromLTRB(
        around.left * scale,
        around.top * scale,
        around.right * scale,
        around.bottom * scale,
      ),
    );
  }

  Future<void> _readPaper(ui.Image image, pdf.TitanPdfTextBlock block) async {
    ByteData? pixels;
    try {
      pixels = await image.toByteData(format: ui.ImageByteFormat.rawRgba);
    } catch (error) {
      debugPrint('Page pixels unavailable: $error');
      return;
    }
    if (!mounted || pixels == null || !identical(image, _paper)) return;
    _paperPixels = pixels;
    if (_editingBlock?.id != block.id) return;
    final paper = _paperBehind(block) ?? _paperColor;
    final ink = _inkIn(block, paper);
    if (paper != _paperColor || ink != _inkColor) {
      setState(() {
        _paperColor = paper;
        _inkColor = ink;
      });
    }
  }

  /// The colour of the type inside a paragraph, from pixels already read.
  Color? _inkIn(pdf.TitanPdfTextBlock block, Color paper) {
    final image = _paper;
    final pixels = _paperPixels;
    if (image == null || pixels == null || block.color != null) return null;
    final scale = image.width / _page.width;
    final inside = rectOfBounds(block.bounds);
    return inkColor(
      pixels,
      image.width,
      image.height,
      Rect.fromLTRB(
        inside.left * scale,
        inside.top * scale,
        inside.right * scale,
        inside.bottom * scale,
      ),
      paper,
    );
  }

  /// Where the old paragraph's ink is on screen: its box, grown to the edges
  /// of letters the box cut through, read from the page's own pixels — as the
  /// engine grows the cover it lays when the retype is saved, so the old text
  /// is hidden while it is being typed over as it will be afterwards.
  Rect _inkAround(pdf.TitanPdfTextBlock block) {
    final frame = _onPage(block.bounds);
    final image = _paper;
    final pixels = _paperPixels;
    if (image == null || pixels == null || _page.width <= 0) return frame;
    final scale = image.width / _page.width;
    final box = rectOfBounds(block.bounds);
    final size = block.fontSize > 0 ? block.fontSize : box.height;
    final grown = inkReach(
      pixels,
      image.width,
      image.height,
      Rect.fromLTRB(
        box.left * scale,
        box.top * scale,
        box.right * scale,
        box.bottom * scale,
      ),
      _paperColor,
      reachAcross: size * 0.5 * scale,
      reachDown: size * 0.35 * scale,
    );
    final unit = _factor / scale;
    return frame.expandToInclude(
      Rect.fromLTRB(
        grown.left * unit,
        grown.top * unit,
        grown.right * unit,
        grown.bottom * unit,
      ),
    );
  }

  /// The paragraph's type, at [unit] pixels to the point.
  TextStyle _styleFor(pdf.TitanPdfTextBlock block, double unit) {
    final color = block.color;
    final size = block.fontSize > 0 ? block.fontSize : 12.0;
    return TextStyle(
      fontSize: size * unit,
      height: (block.lineHeight / size).clamp(0.8, 3.0),
      leadingDistribution: TextLeadingDistribution.even,
      fontWeight: block.bold ? FontWeight.w700 : FontWeight.w400,
      fontStyle: block.italic ? FontStyle.italic : FontStyle.normal,
      fontFamily: block.monospace
          ? 'monospace'
          : block.serif
          ? 'serif'
          : null,
      // Stated, because the theme's text styles carry their own tracking.
      letterSpacing: 0,
      wordSpacing: 0,
      // A block with no colour is drawn in the PDF default, which is black —
      // not the theme's text colour, which is white in dark mode.
      // Recognised words state no colour either; for those the page's own
      // pixels say what the ink is.
      color: color == null ? (_inkColor ?? Colors.black) : toColor(color),
    );
  }

  /// Where the text being typed sits: the paragraph's own left edge, width,
  /// first baseline and line pitch, so what is typed lands where the engine
  /// will draw it.
  _Typeset _typesetFor(pdf.TitanPdfTextBlock block, String text) {
    final style = _styleFor(block, _factor);
    final strut = StrutStyle.fromTextStyle(style, forceStrutHeight: true);
    final frame = _onPage(block.bounds);
    // A text field keeps this much of its width free for the caret.
    final caretRoom = _cursorWidth + 1;

    final baseline =
        (block.lines.isEmpty
            ? block.bounds.top + block.fontSize * 0.78
            : block.lines.first.baseline) *
        _factor;
    final probe = TextPainter(
      text: TextSpan(text: 'Hg', style: style),
      strutStyle: strut,
      textDirection: TextDirection.ltr,
    )..layout();
    final ascent = probe.computeDistanceToActualBaseline(
      TextBaseline.alphabetic,
    );
    probe.dispose();

    var left = frame.left;
    var width = frame.width + caretRoom;
    // A one-line paragraph grows as it is typed into before it wraps, the way
    // the engine sets it: rightwards when left-aligned, out from its centre
    // when centred, leftwards against a right margin.
    if (block.lines.length <= 1 && !text.contains('\n')) {
      final natural = TextPainter(
        text: TextSpan(text: text, style: style),
        textDirection: TextDirection.ltr,
        maxLines: 1,
      )..layout();
      final wanted = natural.width + caretRoom;
      natural.dispose();
      final pageWidth = _contentSize.width;
      final margin = 18 * _factor;
      double grow(double room) => math.max(width, math.min(wanted, room));
      switch (block.alignment) {
        case pdf.TitanPdfTextAlignment.center:
          final centre = frame.center.dx;
          width = grow(
            2 * math.min(centre - margin, pageWidth - margin - centre),
          );
          left = centre - width / 2;
        case pdf.TitanPdfTextAlignment.right:
          final right = frame.right + caretRoom;
          width = grow(right - margin);
          left = right - width;
        case pdf.TitanPdfTextAlignment.left:
        case pdf.TitanPdfTextAlignment.justify:
          width = grow(pageWidth - margin - frame.left);
      }
    }

    return _Typeset(
      cover: _inkAround(block).inflate(1.5 * _factor),
      left: left,
      top: baseline - ascent,
      width: width,
      caretRoom: caretRoom,
      style: style,
      strut: strut,
      align: switch (block.alignment) {
        pdf.TitanPdfTextAlignment.center => TextAlign.center,
        pdf.TitanPdfTextAlignment.right => TextAlign.right,
        pdf.TitanPdfTextAlignment.justify => TextAlign.justify,
        pdf.TitanPdfTextAlignment.left => TextAlign.left,
      },
      paper: _paperColor,
      text: text,
    );
  }

  // ---------------------------------------------------------------- gestures

  void _tap(TapUpDetails details) {
    final at = _toPoints(details.localPosition);
    if (editing) {
      // A tap off the paragraph finishes it — and a tap on another paragraph
      // goes straight on to that one, the way moving between fields does.
      if (!commitEdit()) return;
      if (widget.tool != Tool.select) return;
      final next = _blockAt(at);
      if (next != null) editBlock(next, at: at);
      return;
    }
    if (widget.tool == Tool.text) {
      _addTextAt(at);
      return;
    }

    final block = _blockAt(at);
    if (block != null) {
      editBlock(block, at: at);
      return;
    }
    if (widget.selection.isNotEmpty) {
      widget.onSelectionChanged(const {});
      return;
    }

    // Nothing editable here. If it is text all the same, say why rather than
    // leaving the touch looking ignored.
    final hits = pdf.pdfCanvasHitTest(
      id: widget.session.id,
      pageIndex: widget.pageIndex,
      x: at.dx,
      y: at.dy,
    );
    for (final hit in hits) {
      if (hit.text == null) continue;
      widget.onRefusal(
        hit.locked
            ? 'This text is locked by the document and cannot be edited.'
            : 'This text is drawn in a way this editor cannot rewrite yet.',
      );
      return;
    }
  }

  /// A tap with Add text: a paragraph starting there, as wide as the page
  /// leaves room for.
  void _addTextAt(Offset at) {
    final page = _page;
    final left = at.dx.clamp(0.0, math.max(0.0, page.width - 24)).toDouble();
    final width = math.max(24.0, page.width - left - 18);
    widget.onAddText(
      pdf.TitanPdfCanvasBounds(
        left: left,
        top: math.max(0.0, at.dy - 8),
        width: math.min(width, page.width - left),
        height: 16,
      ),
    );
  }

  void _longPressStart(LongPressStartDetails details) {
    if (editing || widget.tool != Tool.select) return;
    final at = _toPoints(details.localPosition);
    final block = _blockAt(at);
    if (block == null) return;
    final refusal = block.refusal;
    if (refusal != null) {
      widget.onRefusal(refusal);
      return;
    }
    HapticFeedback.selectionClick();
    widget.onSelectionChanged(block.elementIds.toSet());
    _stopFlight();
    setState(() {
      _dragBlock = block;
      _dragStart = at;
      _dragNow = at;
      _moving = true;
    });
  }

  void _longPressMove(LongPressMoveUpdateDetails details) {
    if (!_moving || _dragStart == null) return;
    setState(() => _dragNow = _toPoints(details.localPosition));
  }

  void _startDrag(
    pdf.TitanPdfTextBlock block,
    Offset global, {
    _Handle? handle,
  }) {
    final at = _pointsOf(global);
    if (at == null) return;
    _stopFlight();
    setState(() {
      _dragBlock = block;
      _dragStart = at;
      _dragNow = at;
      _resizing = handle;
      _resizeOrigin = handle == null ? null : rectOfBounds(block.bounds);
      _moving = handle == null;
    });
  }

  void _updateDrag(Offset global) {
    final at = _pointsOf(global);
    if (at == null || _dragStart == null) return;
    setState(() => _dragNow = at);
  }

  void _finishDrag() {
    final block = _dragBlock;
    final start = _dragStart;
    final end = _dragNow;
    final resizeTo = _resizePreview;
    final wasResizing = _resizing != null;
    final wasMoving = _moving;
    setState(_resetDrag);
    if (block == null || start == null || end == null) return;

    if (wasResizing) {
      // A paragraph is re-wrapped by its frame: a narrower box means narrower
      // lines, not smaller type.
      if (resizeTo != null && resizeTo.width > 8 && resizeTo.height > 4) {
        widget.onBlockBounds(block.elementIds.toList(), boundsOfRect(resizeTo));
      }
      return;
    }
    if (wasMoving) {
      final delta = end - start;
      if (delta.distance < 1) return;
      final bounds = block.bounds;
      widget.onBlockBounds(
        block.elementIds.toList(),
        pdf.TitanPdfCanvasBounds(
          left: bounds.left + delta.dx,
          top: bounds.top + delta.dy,
          width: bounds.width,
          height: bounds.height,
        ),
      );
    }
  }

  void _resetDrag() {
    _draft = null;
    _dragStart = null;
    _dragNow = null;
    _dragBlock = null;
    _moving = false;
    _resizing = null;
    _resizeOrigin = null;
  }

  void _draftStart(DragStartDetails details) {
    final at = _toPoints(details.localPosition);
    setState(() {
      _dragStart = at;
      _dragNow = at;
      _draft = Rect.fromPoints(at, at);
    });
  }

  void _draftUpdate(DragUpdateDetails details) {
    final start = _dragStart;
    if (start == null) return;
    final at = _toPoints(details.localPosition);
    setState(() {
      _dragNow = at;
      _draft = Rect.fromPoints(start, at);
    });
  }

  void _draftEnd(DragEndDetails _) {
    final draft = _draft;
    setState(_resetDrag);
    if (draft != null && draft.width > 8 && draft.height > 8) {
      widget.onAddText(boundsOfRect(draft));
    }
  }

  Offset get _moveDelta => _moving && _dragStart != null && _dragNow != null
      ? _dragNow! - _dragStart!
      : Offset.zero;

  Rect? get _resizePreview {
    final origin = _resizeOrigin;
    final handle = _resizing;
    final start = _dragStart;
    final now = _dragNow;
    if (origin == null || handle == null || start == null || now == null) {
      return null;
    }
    // The corner follows the finger's travel, not the finger itself: a
    // fingertip grabs a corner from a few points away, and the frame should
    // not jump by that much the moment it moves.
    return _applyHandle(
      origin,
      handle,
      _corner(origin, handle) + (now - start),
    );
  }

  static Offset _corner(Rect rect, _Handle handle) => switch (handle) {
    _Handle.topLeft => rect.topLeft,
    _Handle.topRight => rect.topRight,
    _Handle.bottomLeft => rect.bottomLeft,
    _Handle.bottomRight => rect.bottomRight,
  };

  static Rect _applyHandle(Rect origin, _Handle handle, Offset to) {
    var (left, top, right, bottom) = (
      origin.left,
      origin.top,
      origin.right,
      origin.bottom,
    );
    switch (handle) {
      case _Handle.topLeft:
        left = to.dx;
        top = to.dy;
      case _Handle.topRight:
        right = to.dx;
        top = to.dy;
      case _Handle.bottomLeft:
        left = to.dx;
        bottom = to.dy;
      case _Handle.bottomRight:
        right = to.dx;
        bottom = to.dy;
    }
    // A drag past the opposite corner flips the rectangle rather than
    // inverting it: a frame with negative width is not a thing the engine
    // should ever be handed.
    return Rect.fromLTRB(
      math.min(left, right),
      math.min(top, bottom),
      math.max(left, right),
      math.max(top, bottom),
    );
  }

  // ------------------------------------------------------------------- build

  /// Drag the selected paragraph to move it; drag a corner to re-wrap it.
  ///
  /// These sit above the page so they win a drag that starts on them, and
  /// everywhere else a drag still scrolls.
  Widget _selectionControls(pdf.TitanPdfTextBlock block) {
    return Positioned.fill(
      child: ValueListenableBuilder<Matrix4>(
        valueListenable: _viewer,
        builder: (context, matrix, _) {
          final reach = _handleReach / matrix.getMaxScaleOnAxis();
          final frame = _onPage(block.bounds);
          return Stack(
            clipBehavior: Clip.none,
            children: [
              Positioned.fromRect(
                rect: frame,
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTapUp: (details) {
                    final at = _pointsOf(details.globalPosition);
                    if (at != null) editBlock(block, at: at);
                  },
                  onPanStart: (details) =>
                      _startDrag(block, details.globalPosition),
                  onPanUpdate: (details) => _updateDrag(details.globalPosition),
                  onPanEnd: (_) => _finishDrag(),
                  onPanCancel: () => setState(_resetDrag),
                ),
              ),
              for (final handle in _Handle.values)
                Positioned(
                  left: _corner(frame, handle).dx - reach / 2,
                  top: _corner(frame, handle).dy - reach / 2,
                  width: reach,
                  height: reach,
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onPanStart: (details) => _startDrag(
                      block,
                      details.globalPosition,
                      handle: handle,
                    ),
                    onPanUpdate: (details) =>
                        _updateDrag(details.globalPosition),
                    onPanEnd: (_) => _finishDrag(),
                    onPanCancel: () => setState(_resetDrag),
                  ),
                ),
            ],
          );
        },
      ),
    );
  }

  /// The text being typed, or just typed, over the paragraph it replaces.
  List<Widget> _typesetLayers(_Typeset typeset, {required bool editable}) {
    final scheme = Theme.of(context).colorScheme;
    return [
      // The old text, hidden, so only what is being typed is read.
      Positioned.fromRect(
        rect: typeset.cover,
        child: IgnorePointer(child: ColoredBox(color: typeset.paper)),
      ),
      Positioned(
        left: typeset.left,
        top: typeset.top,
        width: typeset.width,
        child: editable
            ? DecoratedBox(
                decoration: BoxDecoration(
                  color: typeset.paper,
                  border: Border.all(
                    color: scheme.primary,
                    width: 1.5 / _zoom,
                    strokeAlign: BorderSide.strokeAlignOutside,
                  ),
                ),
                // The page is drawn at the document's size, not the reader's
                // preferred one, so the text typed onto it is too.
                child: MediaQuery.withNoTextScaling(
                  child: TextField(
                    controller: _editController,
                    focusNode: _editFocus,
                    maxLines: null,
                    keyboardType: TextInputType.multiline,
                    textAlign: typeset.align,
                    style: typeset.style,
                    strutStyle: typeset.strut,
                    cursorWidth: _cursorWidth,
                    cursorColor: scheme.primary,
                    decoration: const InputDecoration.collapsed(hintText: null),
                    scrollPadding: EdgeInsets.zero,
                    // Scrolling the page mid-sentence must not put the
                    // keyboard away. Done, or a tap on the page, finishes.
                    onTapOutside: (_) {},
                  ),
                ),
              )
            : IgnorePointer(
                child: ColoredBox(
                  color: typeset.paper,
                  child: Padding(
                    padding: EdgeInsets.only(right: typeset.caretRoom),
                    child: Text(
                      typeset.text,
                      style: typeset.style,
                      strutStyle: typeset.strut,
                      textAlign: typeset.align,
                      textScaler: TextScaler.noScaling,
                    ),
                  ),
                ),
              ),
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final page = _page;
    return LayoutBuilder(
      builder: (context, constraints) {
        final viewport = constraints.biggest;
        if (viewport != _viewport) {
          _viewport = viewport;
          // The keyboard arriving or leaving resizes the viewport under the
          // caret.
          if (editing) {
            WidgetsBinding.instance.addPostFrameCallback((_) => _followCaret());
          }
        }
        _factor = page.width > 0 ? viewport.width / page.width : 1;
        final size = Size(viewport.width, page.height * _factor);
        final blocks = _blocks;
        final editingBlock = _editingBlock;
        final typeset = editingBlock == null
            ? null
            : _typesetFor(editingBlock, _editController.text);
        final pending = _pending;
        final selected = editing ? null : (_dragBlock ?? _selectedBlock);
        final drafting = widget.tool.isDragRectangle && !editing;
        final accent = Theme.of(context).colorScheme.primary;

        return InteractiveViewer(
          transformationController: _viewer,
          // The page keeps its own size, so a page taller than the screen
          // scrolls rather than being squeezed into it.
          constrained: false,
          minScale: 1,
          maxScale: _maxZoom,
          onInteractionStart: (_) => _stopFlight(),
          onInteractionEnd: (_) => _settleZoom(),
          child: SizedBox.fromSize(
            key: _pageKey,
            size: size,
            child: Stack(
              clipBehavior: Clip.none,
              children: [
                Positioned.fill(
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTapUp: _tap,
                    onLongPressStart: _longPressStart,
                    onLongPressMoveUpdate: _longPressMove,
                    onLongPressEnd: (_) => _finishDrag(),
                    onPanStart: drafting ? _draftStart : null,
                    onPanUpdate: drafting ? _draftUpdate : null,
                    onPanEnd: drafting ? _draftEnd : null,
                    child: Stack(
                      fit: StackFit.expand,
                      children: [
                        _PageImage(
                          session: widget.session,
                          pageIndex: widget.pageIndex,
                          scale: _renderScale,
                          generation: widget.session.generation,
                          onImage: _onPageImage,
                        ),
                        ValueListenableBuilder<Matrix4>(
                          valueListenable: _viewer,
                          builder: (context, matrix, _) => CustomPaint(
                            painter: _OverlayPainter(
                              factor: _factor,
                              zoom: matrix.getMaxScaleOnAxis(),
                              blocks: blocks,
                              showOutlines:
                                  widget.showOutlines &&
                                  !editing &&
                                  pending == null,
                              accent: accent,
                              draft: _draft,
                              moveDelta: _moveDelta,
                              resizePreview: _resizePreview,
                              selectedBounds: selected == null
                                  ? null
                                  : rectOfBounds(selected.bounds),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
                if (selected != null && widget.tool == Tool.select)
                  _selectionControls(selected),
                if (pending != null)
                  ..._typesetLayers(pending, editable: false),
                if (typeset != null) ..._typesetLayers(typeset, editable: true),
              ],
            ),
          ),
        );
      },
    );
  }
}

/// Where a paragraph's text is drawn while it is typed, in the page widget's
/// pixels.
class _Typeset {
  const _Typeset({
    required this.cover,
    required this.left,
    required this.top,
    required this.width,
    required this.caretRoom,
    required this.style,
    required this.strut,
    required this.align,
    required this.paper,
    required this.text,
  });

  /// The paragraph's original area, painted over with paper.
  final Rect cover;
  final double left;
  final double top;
  final double width;

  /// The width at the right a text field keeps free for its caret.
  final double caretRoom;
  final TextStyle style;
  final StrutStyle strut;
  final TextAlign align;
  final Color paper;
  final String text;
}

/// The engine's bounds as Flutter's rectangle. Both are top-left origin, so
/// this is a rename rather than a conversion.
Rect rectOfBounds(pdf.TitanPdfCanvasBounds bounds) =>
    Rect.fromLTWH(bounds.left, bounds.top, bounds.width, bounds.height);

pdf.TitanPdfCanvasBounds boundsOfRect(Rect rect) => pdf.TitanPdfCanvasBounds(
  left: rect.left,
  top: rect.top,
  width: rect.width,
  height: rect.height,
);

/// The paragraph a touch at [at] means, within [slop] of it — all in page
/// points.
///
/// A touch inside a paragraph means that paragraph, and inside two nested
/// ones the smaller. A touch just outside every paragraph means the nearest,
/// because a fingertip is wider than the gap it landed in.
@visibleForTesting
pdf.TitanPdfTextBlock? blockNear(
  List<pdf.TitanPdfTextBlock> blocks,
  Offset at,
  double slop,
) {
  pdf.TitanPdfTextBlock? best;
  var bestDistance = double.infinity;
  var bestArea = double.infinity;
  for (final block in blocks) {
    final rect = rectOfBounds(block.bounds);
    final dx = math.max(math.max(rect.left - at.dx, 0.0), at.dx - rect.right);
    final dy = math.max(math.max(rect.top - at.dy, 0.0), at.dy - rect.bottom);
    final distance = math.sqrt(dx * dx + dy * dy);
    if (distance > slop) continue;
    final area = rect.width * rect.height;
    if (distance < bestDistance ||
        (distance == bestDistance && area < bestArea)) {
      best = block;
      bestDistance = distance;
      bestArea = area;
    }
  }
  return best;
}

/// The offset into [block]'s text nearest a touch at [at], in page points.
///
/// The line comes from the engine's own line boxes. Across the line, the
/// characters are measured in [style] and stretched to the line's real width,
/// so the caret lands between the letters the finger was between even though
/// the phone's font is not the document's.
@visibleForTesting
int caretOffsetAt(pdf.TitanPdfTextBlock block, Offset at, TextStyle style) {
  final text = block.text;
  final lines = block.lines;
  if (lines.isEmpty || text.isEmpty) return text.length;

  // Where each line starts in the block's text. The block joins its lines
  // with a space, a line break or nothing at all, so each is found after the
  // one before it.
  final starts = List<int>.filled(lines.length, -1);
  var cursor = 0;
  for (var index = 0; index < lines.length; index++) {
    final needle = lines[index].text.trim();
    if (needle.isEmpty) continue;
    final found = text.indexOf(needle, cursor);
    if (found < 0) continue;
    starts[index] = found;
    cursor = found + needle.length;
  }

  var line = 0;
  var nearest = double.infinity;
  var nearestCentre = double.infinity;
  for (var index = 0; index < lines.length; index++) {
    final bounds = lines[index].bounds;
    final bottom = bounds.top + bounds.height;
    final distance = at.dy < bounds.top
        ? bounds.top - at.dy
        : at.dy > bottom
        ? at.dy - bottom
        : 0.0;
    final centre = (at.dy - (bounds.top + bottom) / 2).abs();
    if (distance < nearest || (distance == nearest && centre < nearestCentre)) {
      line = index;
      nearest = distance;
      nearestCentre = centre;
    }
  }

  final start = starts[line];
  if (start < 0) return text.length;
  final bounds = lines[line].bounds;
  final needle = lines[line].text.trim();
  if (at.dx <= bounds.left) return start;
  if (at.dx >= bounds.left + bounds.width) return start + needle.length;

  final painter = TextPainter(
    text: TextSpan(text: needle, style: style),
    textDirection: TextDirection.ltr,
  )..layout();
  final x = bounds.width <= 0
      ? 0.0
      : (at.dx - bounds.left) * painter.width / bounds.width;
  final offset = painter
      .getPositionForOffset(Offset(x, painter.height / 2))
      .offset;
  painter.dispose();
  return (start + offset).clamp(0, text.length);
}

/// The zoom to type in a paragraph at, given how big its type is and how wide
/// the paragraph is on screen at a zoom of one.
///
/// Type already at least [legible] pixels tall stays where it is. Smaller type
/// is zoomed to [readable] — unless that would push the paragraph wider than
/// the [viewportWidth] it could otherwise fit in, in which case it is zoomed
/// only as far as fitting allows. A line cut off at both edges of the screen
/// cannot be read however large its letters are.
///
/// Fitting may take the type a little under [legible] — to [nearly] of it — so
/// a paragraph a few characters too wide shows its whole lines rather than
/// losing a word at each edge. Beyond that the type stays legible and the
/// paragraph is panned instead.
@visibleForTesting
double readingScale({
  required double fontOnScreen,
  required double widthOnScreen,
  required double viewportWidth,
  required double current,
  double readable = 16,
  double legible = 12,
  double nearly = 0.9,
  double maxScale = 6,
}) {
  if (fontOnScreen <= 0 || fontOnScreen * current >= legible) return current;
  final comfortable = readable / fontOnScreen;
  final smallest = legible / fontOnScreen;
  final fitting = widthOnScreen > 0
      ? viewportWidth / widthOnScreen
      : comfortable;
  final double wanted;
  if (fitting >= smallest) {
    wanted = math.min(comfortable, fitting);
  } else if (fitting >= smallest * nearly) {
    wanted = fitting;
  } else {
    wanted = math.min(comfortable, smallest);
  }
  return math.max(current, math.min(wanted, maxScale));
}

/// A view of the page, at [scale], that shows [target] — both in the page
/// widget's pixels — moving no further from [current] than it has to.
///
/// When the scale changes, [target]'s centre and top stay where they are on
/// screen, so zooming in on a tapped word keeps that word under the finger.
/// The view never leaves the page.
@visibleForTesting
Matrix4 matrixShowing({
  required Rect target,
  required double scale,
  required Size viewport,
  required Size content,
  required Matrix4 current,
  EdgeInsets margin = const EdgeInsets.all(24),
}) {
  final currentScale = current.getMaxScaleOnAxis();
  final translation = current.getTranslation();
  var dx = translation.x;
  var dy = translation.y;
  if ((scale - currentScale).abs() > 1e-9) {
    dx = target.center.dx * currentScale + dx - target.center.dx * scale;
    dy = target.top * currentScale + dy - target.top * scale;
  }

  // How far to move a span so it lies inside [low, high]. One that cannot fit
  // shows its start.
  double shift(double start, double end, double low, double high) {
    if (end - start > high - low) return low - start;
    if (start < low) return low - start;
    if (end > high) return high - end;
    return 0;
  }

  dx += shift(
    target.left * scale + dx,
    target.right * scale + dx,
    margin.left,
    viewport.width - margin.right,
  );
  dy += shift(
    target.top * scale + dy,
    target.bottom * scale + dy,
    margin.top,
    viewport.height - margin.bottom,
  );
  dx = dx.clamp(math.min(0.0, viewport.width - content.width * scale), 0.0);
  dy = dy.clamp(math.min(0.0, viewport.height - content.height * scale), 0.0);
  return Matrix4(
    scale,
    0,
    0,
    0, //
    0,
    scale,
    0,
    0,
    0,
    0,
    1,
    0,
    dx,
    dy,
    0,
    1,
  );
}

/// The colour most of the border of [around] is, in an RGBA image.
///
/// That border is the paper a paragraph is printed on — a white page, a grey
/// card, a coloured banner — with the odd letter of a neighbour crossing it,
/// which the vote outweighs.
@visibleForTesting
Color? paperColor(ByteData rgba, int width, int height, Rect around) {
  final counts = <int, int>{};
  final colors = <int, Color>{};
  void sample(double x, double y) {
    final px = x.round();
    final py = y.round();
    if (px < 0 || py < 0 || px >= width || py >= height) return;
    final index = (py * width + px) * 4;
    if (index + 3 >= rgba.lengthInBytes) return;
    // Nothing painted there is the paper itself.
    final painted = rgba.getUint8(index + 3) != 0;
    final red = painted ? rgba.getUint8(index) : 255;
    final green = painted ? rgba.getUint8(index + 1) : 255;
    final blue = painted ? rgba.getUint8(index + 2) : 255;
    final key = (red >> 4) << 8 | (green >> 4) << 4 | (blue >> 4);
    counts[key] = (counts[key] ?? 0) + 1;
    colors.putIfAbsent(key, () => Color.fromARGB(255, red, green, blue));
  }

  const steps = 12;
  for (var step = 0; step <= steps; step++) {
    final t = step / steps;
    final x = around.left + around.width * t;
    final y = around.top + around.height * t;
    sample(x, around.top);
    sample(x, around.bottom);
    sample(around.left, y);
    sample(around.right, y);
  }
  if (counts.isEmpty) return null;
  final best = counts.entries.reduce((a, b) => b.value > a.value ? b : a).key;
  return colors[best];
}

/// The colour of the type inside [inside], in an RGBA image printed on
/// [paper]: the pixels that stand clearly apart from the paper, on whichever
/// side there are more of — dark type on light paper, or light type on a dark
/// band — and of those the most extreme third, the cores of the strokes rather
/// than their anti-aliased edges. Null when nothing inside stands apart.
///
/// The same reading the engine makes when it sets retyped words on a scan, so
/// what is typed looks like what will be saved.
@visibleForTesting
Color? inkColor(
  ByteData rgba,
  int width,
  int height,
  Rect inside,
  Color paper,
) {
  double luma(double red, double green, double blue) =>
      0.299 * red + 0.587 * green + 0.114 * blue;
  final paperLuma = luma(paper.r * 255, paper.g * 255, paper.b * 255);
  final darker = <(double, int, int, int)>[];
  final lighter = <(double, int, int, int)>[];
  final stepX = math.max(1, inside.width ~/ 240);
  final stepY = math.max(1, inside.height ~/ 120);
  for (var y = inside.top.floor(); y < inside.bottom.ceil(); y += stepY) {
    for (var x = inside.left.floor(); x < inside.right.ceil(); x += stepX) {
      if (x < 0 || y < 0 || x >= width || y >= height) continue;
      final index = (y * width + x) * 4;
      if (index + 3 >= rgba.lengthInBytes) continue;
      final painted = rgba.getUint8(index + 3) != 0;
      final red = painted ? rgba.getUint8(index) : 255;
      final green = painted ? rgba.getUint8(index + 1) : 255;
      final blue = painted ? rgba.getUint8(index + 2) : 255;
      final level = luma(red.toDouble(), green.toDouble(), blue.toDouble());
      if (level - paperLuma < -60) {
        darker.add((level, red, green, blue));
      } else if (level - paperLuma > 60) {
        lighter.add((level, red, green, blue));
      }
    }
  }
  final List<(double, int, int, int)> ink;
  if (darker.length >= lighter.length) {
    ink = darker..sort((a, b) => a.$1.compareTo(b.$1));
  } else {
    ink = lighter..sort((a, b) => b.$1.compareTo(a.$1));
  }
  if (ink.isEmpty) return null;
  final core = ink.take((ink.length / 3).ceil()).toList();
  int mean(int Function((double, int, int, int)) channel) =>
      (core.map(channel).reduce((a, b) => a + b) / core.length).round();
  return Color.fromARGB(
    255,
    mean((pixel) => pixel.$2),
    mean((pixel) => pixel.$3),
    mean((pixel) => pixel.$4),
  );
}

/// [inside], an area of an RGBA image, grown outwards while ink printed on
/// [paper] still touches its edge: a column of pixels at a time until one is
/// clean — the letter a box cut through ends there, and whatever follows is
/// not the box's — and a row at a time until two are, so an i keeps its dot;
/// never further than [reachAcross] or [reachDown] pixels. Ink is what stands
/// more than 60 luma from the paper, either side, as [inkColor] reads it.
@visibleForTesting
Rect inkReach(
  ByteData rgba,
  int width,
  int height,
  Rect inside,
  Color paper, {
  required double reachAcross,
  required double reachDown,
}) {
  double luma(num red, num green, num blue) =>
      0.299 * red + 0.587 * green + 0.114 * blue;
  final paperLuma = luma(paper.r * 255, paper.g * 255, paper.b * 255);
  bool inked(int x, int y) {
    if (x < 0 || y < 0 || x >= width || y >= height) return false;
    final index = (y * width + x) * 4;
    if (index + 3 >= rgba.lengthInBytes) return false;
    if (rgba.getUint8(index + 3) == 0) return false;
    final level = luma(
      rgba.getUint8(index),
      rgba.getUint8(index + 1),
      rgba.getUint8(index + 2),
    );
    return (level - paperLuma).abs() > 60;
  }

  int grow(int start, int step, double reach, int stop, bool Function(int) at) {
    var edge = start;
    var clean = 0;
    for (
      var probe = start + step;
      (probe - start).abs() <= reach;
      probe += step
    ) {
      if (at(probe)) {
        edge = probe;
        clean = 0;
      } else if (++clean >= stop) {
        break;
      }
    }
    return edge;
  }

  final top = inside.top.floor();
  final bottom = inside.bottom.ceil() - 1;
  bool columnInked(int x) {
    for (var y = top; y <= bottom; y++) {
      if (inked(x, y)) return true;
    }
    return false;
  }

  final left = grow(inside.left.floor(), -1, reachAcross, 1, columnInked);
  final right = grow(inside.right.ceil() - 1, 1, reachAcross, 1, columnInked);
  bool rowInked(int y) {
    for (var x = left; x <= right; x++) {
      if (inked(x, y)) return true;
    }
    return false;
  }

  final grownTop = grow(top, -1, reachDown, 2, rowInked);
  final grownBottom = grow(bottom, 1, reachDown, 2, rowInked);
  return Rect.fromLTRB(
    math.min(inside.left, left.toDouble()),
    math.min(inside.top, grownTop.toDouble()),
    math.max(inside.right, right + 1.0),
    math.max(inside.bottom, grownBottom + 1.0),
  );
}

/// The page, drawn by the engine.
///
/// Stateful so the picture already on screen stays there while the next one
/// is drawn — after an edit, and when a zoom asks for a sharper one.
class _PageImage extends StatefulWidget {
  const _PageImage({
    required this.session,
    required this.pageIndex,
    required this.scale,
    required this.generation,
    required this.onImage,
  });

  final PdfSession session;
  final int pageIndex;
  final double scale;

  /// The session's edit count. A new one means the page must be drawn again.
  final int generation;

  /// A drawing arrived, and the edit count it reflects.
  final void Function(ui.Image image, int generation) onImage;

  @override
  State<_PageImage> createState() => _PageImageState();
}

class _PageImageState extends State<_PageImage> {
  ui.Image? _image;
  Object? _error;
  int _request = 0;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(_PageImage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.pageIndex != widget.pageIndex ||
        oldWidget.scale != widget.scale ||
        oldWidget.generation != widget.generation ||
        oldWidget.session != widget.session) {
      _load();
    }
  }

  @override
  void dispose() {
    _request++;
    _image?.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    final request = ++_request;
    final generation = widget.generation;
    try {
      final png = await widget.session.render(widget.pageIndex, widget.scale);
      final codec = await ui.instantiateImageCodec(png);
      final frame = await codec.getNextFrame();
      codec.dispose();
      final image = frame.image;
      // Only the newest request is drawn: an older one may be for the text as
      // it was before the edit that followed it.
      if (!mounted || request != _request) {
        image.dispose();
        return;
      }
      final previous = _image;
      setState(() {
        _image = image;
        _error = null;
      });
      widget.onImage(image, generation);
      if (previous != null) {
        WidgetsBinding.instance.addPostFrameCallback((_) => previous.dispose());
      }
    } catch (error) {
      if (!mounted || request != _request) return;
      if (_image == null) {
        setState(() => _error = error);
      } else {
        debugPrint('Page redraw failed: $error');
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final image = _image;
    if (image != null) {
      return RawImage(
        image: image,
        fit: BoxFit.fill,
        filterQuality: FilterQuality.medium,
      );
    }
    if (_error != null) {
      return EmptyState(
        'This page could not be drawn.\n$_error',
        icon: Icons.broken_image_outlined,
      );
    }
    return const ColoredBox(
      color: Colors.white,
      child: Center(child: CircularProgressIndicator()),
    );
  }
}

/// The paragraphs, the selection, and the frame a drag is proposing.
class _OverlayPainter extends CustomPainter {
  _OverlayPainter({
    required this.factor,
    required this.zoom,
    required this.blocks,
    required this.showOutlines,
    required this.accent,
    required this.draft,
    required this.moveDelta,
    required this.resizePreview,
    required this.selectedBounds,
  });

  final double factor;
  final double zoom;
  final List<pdf.TitanPdfTextBlock> blocks;
  final bool showOutlines;
  final Color accent;
  final Rect? draft;
  final Offset moveDelta;
  final Rect? resizePreview;
  final Rect? selectedBounds;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(factor);
    // One pixel on screen, in page points, at this zoom.
    final pixel = 1 / (factor * zoom);

    if (showOutlines) {
      // What can be edited, shown before anything is touched. Only paragraphs
      // are boxed: boxing every run drew a box around every word on the page.
      final editable = Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = pixel
        ..color = accent.withValues(alpha: 0.28);
      final locked = Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = pixel
        ..color = const Color(0x33808080);
      for (final block in blocks) {
        final rect = rectOfBounds(block.bounds);
        if (rect == selectedBounds) continue;
        canvas.drawRect(rect, block.refusal == null ? editable : locked);
      }
    }

    final bounds = selectedBounds;
    if (bounds != null) {
      final selected = Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2 * pixel
        ..color = accent;
      canvas.save();
      if (moveDelta != Offset.zero) {
        canvas.translate(moveDelta.dx, moveDelta.dy);
      }
      canvas.drawRect(bounds, selected);
      canvas.restore();
      _paintHandles(canvas, pixel);
    }

    final draftRect = draft;
    if (draftRect != null) {
      canvas.drawRect(
        draftRect,
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.5 * pixel
          ..color = accent,
      );
    }
  }

  /// Corner handles, on the frame the paragraph re-wraps into.
  void _paintHandles(Canvas canvas, double pixel) {
    final bounds = resizePreview ?? selectedBounds;
    if (bounds == null || moveDelta != Offset.zero) return;

    if (resizePreview != null) {
      canvas.drawRect(
        bounds,
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.5 * pixel
          ..color = accent,
      );
    }

    final radius = 6 * pixel;
    final fill = Paint()..color = Colors.white;
    final edge = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2 * pixel
      ..color = accent;
    for (final corner in [
      bounds.topLeft,
      bounds.topRight,
      bounds.bottomLeft,
      bounds.bottomRight,
    ]) {
      canvas.drawCircle(corner, radius, fill);
      canvas.drawCircle(corner, radius, edge);
    }
  }

  @override
  bool shouldRepaint(_OverlayPainter old) =>
      old.factor != factor ||
      old.zoom != zoom ||
      old.blocks != blocks ||
      old.showOutlines != showOutlines ||
      old.draft != draft ||
      old.moveDelta != moveDelta ||
      old.resizePreview != resizePreview ||
      old.selectedBounds != selectedBounds;
}
