import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../rust/api/pdf_canvas.dart' as pdf;
import '../session.dart';
import 'common.dart';
import 'document_fonts.dart';
import 'rich_text.dart';
import 'tools.dart';
import '../app/i18n.dart';

/// Which part of the selection's frame a resize drag has hold of: a corner,
/// or the middle of one side.
///
/// A side handle lengthens the box that way and leaves the opposite edge where
/// it is; a paragraph's box is its wrapping frame, so that re-wraps its lines
/// rather than resizing its type.
enum _Handle { topLeft, topRight, bottomLeft, bottomRight, left, right }

/// The narrowest a paragraph's frame may be dragged, in page points.
const _leastWidth = 24.0;

/// The columns a page's text is set in, left to right, each holding its own
/// lines top to bottom.
///
/// Text in columns is read down one and then down the next, not across the
/// page a row at a time, so a drag down one column of a CV must not carry off
/// the sidebar beside it. A column is a band of lines that overlap one another
/// horizontally: where the page leaves a gutter with no text in it, one column
/// ends and the next begins. A line that spans a gutter: a heading across the
/// whole page: joins the bands it touches into one, which is exactly what a
/// single-column page looks like.
@visibleForTesting
List<List<Rect>> textColumns(List<pdf.TitanPdfTextBlock> blocks) {
  final rects = <Rect>[
    for (final block in blocks)
      for (final line in block.lines) rectOfBounds(line.bounds),
  ];
  if (rects.isEmpty) return const [];

  // Bands of overlapping horizontal extents, swept left to right.
  final byLeft = [...rects]..sort((a, b) => a.left.compareTo(b.left));
  final bands = <(double, double)>[];
  for (final rect in byLeft) {
    if (bands.isNotEmpty && rect.left <= bands.last.$2) {
      final (left, right) = bands.last;
      bands[bands.length - 1] = (left, math.max(right, rect.right));
    } else {
      bands.add((rect.left, rect.right));
    }
  }

  final columns = [for (var index = 0; index < bands.length; index++) <Rect>[]];
  for (final rect in rects) {
    var index = bands.indexWhere(
      (band) => rect.left >= band.$1 && rect.left <= band.$2,
    );
    if (index < 0) index = 0;
    columns[index].add(rect);
  }
  for (final column in columns) {
    column.sort((a, b) {
      final sameRow = a.top < b.bottom && b.top < a.bottom;
      if (sameRow) return a.left.compareTo(b.left);
      return a.top.compareTo(b.top);
    });
  }
  return columns;
}

/// Every line of text on a page, in reading order: down each column in turn.
@visibleForTesting
List<Rect> textLines(List<pdf.TitanPdfTextBlock> blocks) => [
  for (final column in textColumns(blocks)) ...column,
];

/// The rectangles a mark covers when a drag runs from [from] to [to] across a
/// page's text, in page points.
///
/// A drag selects the way a reader expects: the rest of the line it started
/// on, every line between whole, and the start of the line it ended on. The
/// lines are the engine's own, so a highlight follows the words rather than
/// boxing the paragraph, and a drag that starts and ends on one line marks
/// only the stretch between them.
///
/// Dragging backwards, up the page, or right to left on one line, selects
/// the same text as dragging forwards over it.
@visibleForTesting
List<Rect> markupRegions(
  List<pdf.TitanPdfTextBlock> blocks,
  Offset from,
  Offset to,
) {
  final columns = textColumns(blocks);
  final lines = [for (final column in columns) ...column];
  if (lines.isEmpty) return const [];

  /// Where a point sits in the text: the line it is on and how far along it.
  ///
  /// The search stays inside the point's own column, so a drag down one column
  /// never reaches across the gutter. A point in the gap between two lines is
  /// on neither, so it takes the nearest edge of the text instead: the start
  /// of the line below it. A drag that stays inside one gap then runs from the
  /// start of the line below to the end of the line above, which is nothing at
  /// all, rather than marking a line it never touched.
  (int, double) placeOf(Offset at) {
    // The column the point is in, or the nearest one to it.
    var column = 0;
    var nearest = double.infinity;
    var offset = 0;
    var start = 0;
    for (var index = 0; index < columns.length; index++) {
      final band = columns[index];
      final left = band.map((line) => line.left).reduce(math.min);
      final right = band.map((line) => line.right).reduce(math.max);
      final away = at.dx < left
          ? left - at.dx
          : (at.dx > right ? at.dx - right : 0.0);
      if (away < nearest) {
        nearest = away;
        column = index;
        start = offset;
      }
      offset += band.length;
    }

    final band = columns[column];
    for (var index = 0; index < band.length; index++) {
      final line = band[index];
      if (at.dy >= line.top && at.dy <= line.bottom) {
        // Inside a row: the line the point is on, or the next one along it.
        var best = index;
        for (var next = index; next < band.length; next++) {
          if (band[next].top >= line.bottom) break;
          if (band[next].left <= at.dx) best = next;
        }
        return (start + best, at.dx);
      }
      if (at.dy < line.top) return (start + index, line.left);
    }
    return (start + band.length - 1, band.last.right);
  }

  var (startLine, startX) = placeOf(from);
  var (endLine, endX) = placeOf(to);
  if (startLine > endLine || (startLine == endLine && startX > endX)) {
    (startLine, endLine) = (endLine, startLine);
    (startX, endX) = (endX, startX);
  }

  final regions = <Rect>[];
  for (var index = startLine; index <= endLine; index++) {
    final line = lines[index];
    final left = index == startLine ? math.max(line.left, startX) : line.left;
    final right = index == endLine ? math.min(line.right, endX) : line.right;
    if (right - left <= 0.01) continue;
    regions.add(Rect.fromLTRB(left, line.top, right, line.bottom));
  }
  return regions;
}

/// Where the grip that moves a paragraph sits: the middle of the top of its
/// frame, on the line rather than inside it.
Offset moveGrip(Rect frame) => Offset(frame.center.dx, frame.top);

/// Where a paragraph's frame reaches when one of its side handles is dragged
/// by [dx] points, and the column it came level with.
///
/// Only that edge moves: dragging the left handle leftwards lengthens the
/// frame to the left and leaves the right edge where it was. A frame is a
/// paragraph's wrapping width, so a wider one means longer lines, never bigger
/// type. It lines up by the rule a move lines up by, stays on the page, and
/// never becomes narrower than a frame can be.
@visibleForTesting
(Rect, double?) stretchFrame({
  required Rect frame,
  required bool leftEdge,
  required double dx,
  required List<Rect> others,
  required double pageWidth,
  required double tolerance,
  double least = _leastWidth,
}) {
  final columns = <double>[0, pageWidth / 2, pageWidth];
  for (final other in others) {
    columns.addAll([other.left, other.center.dx, other.right]);
  }
  final anchor = leftEdge ? frame.left : frame.right;
  final (travel, column) = _snapped([anchor], dx, tolerance, columns);
  final wanted = anchor + travel;
  final double landed = leftEdge
      ? math.min(math.max(wanted, 0.0), frame.right - least)
      : math.max(math.min(wanted, pageWidth), frame.left + least);
  return (
    leftEdge
        ? Rect.fromLTRB(landed, frame.top, frame.right, frame.bottom)
        : Rect.fromLTRB(frame.left, frame.top, landed, frame.bottom),
    // A guide the edge of the page pulled the frame back off is not one it is
    // standing on.
    landed == wanted ? column : null,
  );
}

/// One page: the engine's rasterisation, the paragraphs on it, and the touches
/// that edit them.
///
/// The page pans and zooms the way every document on a phone does, because
/// text that cannot be reached or read cannot be edited. A one-finger drag
/// scrolls and a pinch zooms; everything else a touch does is about text:
///
/// - **Tap a paragraph** to type in it, with the caret where the finger landed.
/// - **Long-press a paragraph** to pick it up: it lifts off the page and
///   follows the finger, leaving paper behind it, and drops where it is let
///   go. It lines up with the paragraphs around it and with the page as it
///   passes them, and goes on travelling when it reaches the edge of the
///   view, so it can be put anywhere on the page. Its corners re-wrap it
///   afterwards.
/// - With **Add text**, tap or drag a box to start a new paragraph.
///
/// The unit of editing is the paragraph. The engine reports a page's text as
/// blocks: a paragraph, heading, list item or table cell, however many runs
/// the file drew it with, and every touch here acts on one of those.
class PageCanvas extends StatefulWidget {
  const PageCanvas({
    super.key,
    required this.session,
    required this.pageIndex,
    required this.tool,
    required this.selection,
    required this.showOutlines,
    required this.redactions,
    required this.markColor,
    required this.strokeWidth,
    required this.onSelectionChanged,
    required this.onReplaceBlock,
    required this.onBlockBounds,
    required this.onElementBounds,
    required this.onMarkup,
    required this.onDrawRectangle,
    required this.onTapTool,
    required this.onStroke,
    required this.onRefusal,
    required this.onEditingChanged,
  });

  final PdfSession session;
  final int pageIndex;
  final Tool tool;
  final Set<int> selection;

  /// The colour and width the armed tool will draw in.
  ///
  /// The canvas is handed these rather than deciding them so that what a drag
  /// shows is what the engine is about to draw. The preview used to be painted
  /// in the theme's accent: which, this app being seeded from a dark red, is
  /// why every shape appeared as a red rectangle before turning into something
  /// else entirely.
  final Color markColor;
  final double strokeWidth;

  /// Box the paragraphs, so what can be edited is visible before anything is
  /// touched.
  final bool showOutlines;

  /// Regions on this page marked for redaction but not yet applied, in page
  /// points.
  ///
  /// They are not in the document, marking is deliberately reversible, so
  /// nothing else can draw them, and until this they were drawn by nothing at
  /// all: a black box appeared under the finger, vanished when it lifted, and
  /// the only sign the mark existed was a number in a snackbar.
  final List<Rect> redactions;

  final ValueChanged<Set<int>> onSelectionChanged;

  /// A paragraph rewritten. Returns whether the engine accepted it: a refused
  /// rewrite leaves the editor open with every typed character still in it,
  /// because the refusal is about one character and the rest is the user's
  /// work.
  final bool Function(
    List<int> elementIds,
    String text,
    List<pdf.TitanPdfTextFormat> formats,
    pdf.TitanPdfTextLayout? layout,
  )
  onReplaceBlock;

  /// Words were dragged across with a mark armed: the mark, and the
  /// rectangles it covers.
  final void Function(pdf.TitanPdfMarkupKind kind, List<Rect> regions) onMarkup;

  /// A paragraph moved, or re-wrapped into a new frame.
  final void Function(List<int> elementIds, pdf.TitanPdfCanvasBounds bounds)
  onBlockBounds;

  /// Anything that is not a paragraph moved or resized: a picture, a shape, a
  /// mark, a stamp.
  ///
  /// Separate from [onBlockBounds] because the engine's calls are separate: a
  /// paragraph's frame is its wrapping width and re-flows its lines, while
  /// every other object's frame is simply where it sits. Both are a drag of
  /// the same handles, which is the point: "everything is just a block".
  final void Function(
    int elementId,
    pdf.TitanPdfCanvasBounds bounds,
    double rotationDegrees,
  )
  onElementBounds;

  /// A tool that needs a drag to say where it goes was used, with both ends of
  /// that drag.
  ///
  /// One callback for every dragged tool rather than one per tool: the editor
  /// decides what each means, and the canvas stays free of PDF knowledge.
  /// [Tool.text] comes through here too. The future completes when the editor
  /// has finished with it, which for a picture is after the file picker, so
  /// the canvas knows how long to go on drawing what was dragged.
  final Future<void> Function(Tool tool, DragBox box) onDrawRectangle;

  /// A tool that goes where it is tapped was used.
  final void Function(Tool tool, pdf.TitanPdfCanvasPoint at) onTapTool;

  /// A tool drawn with the finger was used, with every point of the stroke in
  /// page coordinates.
  final Future<void> Function(Tool tool, List<pdf.TitanPdfCanvasPoint> points)
  onStroke;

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

  /// How near a paragraph's edge or centre has to come to another's, or to
  /// the page's, while being dragged for it to line up with it exactly, in
  /// logical pixels on screen.
  static const _snapReach = 8.0;

  /// How close to the edge of the view a paragraph has to be carried before
  /// the page starts scrolling under it, and how far it scrolls in a frame at
  /// the very edge. Both in logical pixels on screen.
  static const _edgeBand = 64.0;
  static const _edgeSpeed = 14.0;

  /// Text opened for typing is zoomed to [_readableFont] when it would
  /// otherwise sit on screen smaller than [_smallestLegibleFont].
  static const _readableFont = 16.0;
  static const _smallestLegibleFont = 12.0;

  /// How much room a paragraph being typed keeps from the edges of the view:
  /// little across, so a line is not cut for the sake of a border, and a line's
  /// worth above and below.
  static const _editMargin = EdgeInsets.symmetric(horizontal: 8, vertical: 24);

  final _viewer = TransformationController();
  // Made on first use and disposed only if made: a `late final` here was
  // first built in dispose() for a page that never flew, which looks up the
  // context too late and threw for nearly every page scrolled past.
  AnimationController? _flightController;
  AnimationController get _flight => _flightController ??= AnimationController(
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
  final _editController = RichTextController();
  final _editFocus = FocusNode();

  /// The colour of the page around the paragraph being typed, so the editor
  /// covers the old text with paper rather than with a white patch.
  Color _paperColor = Colors.white;

  /// The colour of the type in that paragraph, read from the same pixels,
  /// for a paragraph that states none of its own: recognised words on a scan,
  /// whose ink is whatever the scan was printed in. The engine sets retyped
  /// words in that ink, so what is typed is shown in it too.
  Color? _inkColor;

  /// How wide the editor draws the widest of the page's own lines of the
  /// paragraph being typed, each on a line of its own, in points.
  ///
  /// The editor draws in the document's fonts at its letter spacing, but not
  /// to the page's exact widths: the last letter of a line carries its
  /// spacing too, and rounding differs by hundredths of a point. A line that
  /// fills its box, a heading, a date, a name, wrapped the moment it was
  /// opened. The engine meets the same difference by laying a rewrite out in a
  /// frame at least as wide as each existing line measures; so does the editor.
  double _openWidest = 0;

  /// What was just typed, drawn until the engine's own drawing of it lands,
  /// so the old text never flashes back between Done and the redraw.
  _Typeset? _pending;
  int _pendingGeneration = 0;
  Timer? _pendingTimeout;

  /// The page as last drawn, and its pixels once something has asked for
  /// them.
  ui.Image? _paper;
  ByteData? _paperPixels;

  /// The drag a box or segment tool is making, both ends of it, in page
  /// points. Kept unsorted: see [DragBox].
  DragBox? _draft;

  /// What the last finished touch drew, kept on screen until the engine's own
  /// drawing of it arrives.
  ///
  /// A page takes about a second to redraw on a phone. Without this the mark
  /// under the finger vanishes the instant the finger lifts and reappears when
  /// the redraw lands: the one-second flicker that made every shape look like
  /// it had failed. It is the same trick [_pending] plays for typed text.
  _Drawn? _afterglow;
  int _afterglowGeneration = 0;
  Timer? _afterglowTimeout;

  /// The words a mark is being dragged across, while one is.
  List<Rect> _marking = const [];

  /// The stroke being drawn with a freehand tool, in page points.
  List<Offset> _stroke = const [];
  Offset? _dragStart;
  Offset? _dragNow;

  /// What is being carried or re-framed. A paragraph moves through the
  /// engine's text calls and everything else through its element calls, so
  /// which of the two this is decides where the drag is sent, but the drag
  /// itself, its snapping and its handles are the same for both.
  pdf.TitanPdfTextBlock? _dragBlock;
  pdf.TitanPdfCanvasElement? _dragElement;

  /// The frame of whichever of those it is, as it was when the drag began, in
  /// page points.
  Rect? _dragFrame;
  bool _moving = false;
  _Handle? _resizing;
  Rect? _resizeOrigin;

  /// Where the finger carrying a paragraph is on screen, kept so the page can
  /// go on scrolling under a finger held still at its edge.
  Offset? _pointerGlobal;
  Timer? _edgeScroll;

  /// The colour of the page behind the paragraph being carried, painted over
  /// where it was lifted from, and everything that paragraph draws, in page
  /// points. Both are read off the page's pixels when it is picked up: once,
  /// not once a frame, and are null until those pixels have been read, until
  /// when the drag shows a frame and no more.
  Color? _dragPaper;
  Rect? _dragInk;

  /// The view, for placing a finger in it while a paragraph is carried to its
  /// edge.
  final _viewKey = GlobalKey();

  pdf.TitanPdfCanvasPage get _page => widget.session.page(widget.pageIndex);

  /// True while a paragraph is open for typing.
  bool get editing => _editingBlock != null;

  Size get _contentSize => Size(_viewport.width, _page.height * _factor);

  /// Two pixels on screen, at whatever zoom the page is at.
  double get _cursorWidth => 2 / _zoom;

  /// The document's own fonts, loaded so a paragraph is typed in them.
  DocumentFonts? _fonts;

  @override
  void initState() {
    super.initState();
    _editController.addListener(_onTyping);
    _loadFonts();
  }

  /// Load the fonts this page's text is drawn in, then draw again with them.
  Future<void> _loadFonts() async {
    final fonts = _fonts ??= DocumentFonts(widget.session.id);
    final keys = _blocks.expand(
      (block) => block.spans.map((span) => span.fontKey),
    );
    if (await fonts.load(keys) && mounted) setState(() {});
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
      _clearAfterglow();
      _resetDrag();
      if (oldWidget.session != widget.session) _fonts = null;
      // A page of its own draws with its own fonts.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _loadFonts();
      });
    }
  }

  @override
  void dispose() {
    _edgeScroll?.cancel();
    _pendingTimeout?.cancel();
    _afterglowTimeout?.cancel();
    _flightController?.dispose();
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

  /// The object the selection is, when it is one object that is not a
  /// paragraph: a picture, a shape, a mark, a stamp.
  pdf.TitanPdfCanvasElement? get _selectedElement {
    final selection = widget.selection;
    if (selection.length != 1 || _selectedBlock != null) return null;
    final wanted = selection.first;
    for (final element in _page.elements) {
      if (element.id == wanted) return element;
    }
    return null;
  }

  /// What a fingertip landed on that is not text, topmost first.
  ///
  /// The text on a page is reached through its paragraphs: that is what the
  /// whole editor is built around, so runs of text are left out here and
  /// everything else is fair game. Of what is left the nearest to the front
  /// wins, and between two at the same depth the smaller one does: a button on
  /// a banner is what the finger meant, not the banner.
  pdf.TitanPdfCanvasElement? _elementAt(Offset at) {
    final page = _page;
    final sheet = page.width * page.height;
    final reachable = _hitsAt(at).where(_isReachable).toList();
    // Whatever is *on* the page wins over the page's own backing. A backdrop
    // is still selectable when it is the only thing under the finger and
    // somebody put it there: a full-page picture you inserted is a picture,
    // not scenery, but the paper a document arrived on never is.
    final hits = [
      for (final hit in reachable)
        if (!_isBackdrop(hit, sheet)) hit,
    ];
    if (hits.isEmpty) {
      for (final hit in reachable) {
        if (hit.origin != pdf.TitanPdfCanvasElementOrigin.pdfContent) {
          return hit;
        }
      }
      return null;
    }
    hits.sort((a, b) {
      final depth = b.zIndex.compareTo(a.zIndex);
      if (depth != 0) return depth;
      return (a.bounds.width * a.bounds.height).compareTo(
        b.bounds.width * b.bounds.height,
      );
    });
    return hits.first;
  }

  /// Everything the engine says is under a point. A page it cannot hit-test is
  /// still a page someone can read, so a failure here selects nothing rather
  /// than taking the canvas down.
  List<pdf.TitanPdfCanvasElement> _hitsAt(Offset at) {
    try {
      return pdf.pdfCanvasHitTest(
        id: widget.session.id,
        pageIndex: widget.pageIndex,
        x: at.dx,
        y: at.dy,
      );
    } catch (error) {
      debugPrint('Hit test unavailable: $error');
      return const [];
    }
  }

  /// The page's own backing rather than something on it.
  ///
  /// A page is often painted by one shading or one path covering the whole
  /// sheet, and a scan is a single image the size of the paper. Without this a
  /// tap on blank paper would select the paper, which reads as "I tapped
  /// nothing and it selected everything", and takes away the tap that clears
  /// the selection. A watermark or a background the engine itself put down
  /// says so outright. See [_elementAt] for when one is selectable anyway.
  static bool _isBackdrop(pdf.TitanPdfCanvasElement element, double sheet) {
    if (element.underlay || element.decorationKind != null) return true;
    if (sheet <= 0) return false;
    return element.bounds.width * element.bounds.height >= sheet * 0.9;
  }

  static bool _isReachable(pdf.TitanPdfCanvasElement element) =>
      switch (element.kind) {
        // Text is reached as paragraphs, and a form is the page's own wrapper
        // around its whole drawing program: selecting one selects everything.
        pdf.TitanPdfCanvasElementKind.text ||
        pdf.TitanPdfCanvasElementKind.ocrText ||
        pdf.TitanPdfCanvasElementKind.form => false,
        _ => true,
      };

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
  /// bring the paragraph into view, all of it when it fits across the screen,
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
    // does: from its left edge, where its lines are read from, unless the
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

  /// Open a paragraph for typing, with the caret at [at], page points, or at
  /// the end of the text.
  ///
  /// The unit is the block, not the run. A run is whatever fragment the file's
  /// author emitted in one operation, often a word, sometimes one glyph, so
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
    // Before the editor exists, so this is not heard as typing. The block's
    // own spans come with it: every word is shown in the face, weight, slant
    // and spacing the page draws it in.
    _editController.unit = _factor;
    _editController.openOn(block, (span) => _spanStyle(block, span, _factor));
    _openWidest = _widestLine(block);
    _editController.selection = TextSelection.collapsed(offset: caret);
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
  /// the text intact: closing it would throw away everything that was typed
  /// because of one character the document has no glyph for.
  bool commitEdit() {
    final block = _editingBlock;
    if (block == null) return true;
    final text = _editController.text;
    // Formatting counts as a change. Testing the text alone meant a paragraph
    // made bold, recoloured or realigned without a letter being typed closed
    // with the change never reaching the engine.
    if (text == block.text && !_editController.restyled) {
      _closeEditor();
      return true;
    }
    final typeset = _typesetFor(block, text);
    if (!widget.onReplaceBlock(
      block.elementIds.toList(),
      text,
      _editController.formats(),
      _editController.layout.sent,
    )) {
      _editFocus.requestFocus();
      return false;
    }
    _showPending(typeset, widget.session.generation);
    _closeEditor();
    return true;
  }

  void cancelEdit() => _closeEditor();

  /// Whether the text being typed shows `format` throughout the selection:
  /// what a formatting button looks like.
  bool showsFormat(TextFormat format) =>
      editing && _editController.showsEverywhere(format);

  /// Switch `format` on or off over what is selected, or for what is typed
  /// next.
  void toggleFormat(TextFormat format) =>
      changeFormat((controller) => controller.toggle(format));

  /// Use one of the toolbar controls on what is selected.
  ///
  /// Every control goes through here rather than reaching into the controller
  /// itself, so each one redraws the page, keeps the keyboard up and leaves
  /// the caret where it was without having to remember to.
  ///
  /// The selection is put back by hand. A control that opens a menu: the font
  /// list, the sizes: takes the focus while it is open, and a text field
  /// given its focus back is entitled to put the caret wherever it likes; the
  /// next control would then act on the wrong text, or on none.
  /// `refocus` puts the caret back in the paragraph. A control inside a sheet
  /// passes false: taking the focus back from under an open sheet would raise
  /// the keyboard over it, and the sheet is where the person is looking.
  void changeFormat(
    void Function(RichTextController) use, {
    bool refocus = true,
  }) {
    if (!editing) return;
    final selected = _editController.selection;
    use(_editController);
    setState(() {});
    if (refocus) _editFocus.requestFocus();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !editing) return;
      if (selected.isValid &&
          selected.end <= _editController.text.length &&
          _editController.selection != selected) {
        _editController.selection = selected;
      }
    });
  }

  /// How the text at the caret, or the whole selection, when it is all one
  /// way: is drawn: what the toolbar shows.
  ResolvedFormatting? get formattingNow =>
      editing ? _editController.formattingNow : null;

  /// A property of the selection, or null when the selection is not all one
  /// way: what a control shows as "mixed".
  T? uniformFormat<T>(T Function(ResolvedFormatting) of) =>
      editing ? _editController.uniform(of) : null;

  /// How the paragraph being typed into is set now, with whatever the person
  /// has changed about it.
  ({pdf.TitanPdfTextAlignment alignment, double lineHeight, double indent})?
  get blockLayoutNow {
    final block = _editingBlock;
    if (block == null) return null;
    final layout = _editController.layout;
    return (
      alignment: layout.alignment ?? block.alignment,
      lineHeight: layout.lineHeight ?? block.lineHeight,
      indent: layout.firstLineIndent ?? block.firstLineIndent,
    );
  }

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
    _afterglowTimeout?.cancel();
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
    _afterglowTimeout?.cancel();
    _pendingTimeout = null;
  }

  void _onPageImage(ui.Image image, int generation) {
    _paper?.dispose();
    _paper = image.clone();
    _paperPixels = null;
    if (_pending != null && generation >= _pendingGeneration) {
      setState(_clearPending);
    }
    // The page now shows the mark itself, so the copy drawn over the top of it
    // can go. Both are on screen for no frame: this runs inside the same build
    // that swapped the drawing in.
    if (_afterglow != null && generation >= _afterglowGeneration) {
      setState(_clearAfterglow);
    }
  }

  /// The colour of the page just outside a paragraph, from pixels already
  /// read. Null until they have been; reading them starts here.
  Color? _paperBehind(pdf.TitanPdfTextBlock block) =>
      _paperAround(rectOfBounds(block.bounds), forBlock: block);

  /// The same, for any rectangle on the page. Nothing about the colour of the
  /// paper is particular to text.
  Color? _paperAround(Rect frame, {pdf.TitanPdfTextBlock? forBlock}) {
    final image = _paper;
    if (image == null) return null;
    final pixels = _paperPixels;
    if (pixels == null) {
      unawaited(_readPaper(image, forBlock, frame));
      return null;
    }
    final scale = image.width / _page.width;
    final around = frame.inflate(2);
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

  Future<void> _readPaper(
    ui.Image image,
    pdf.TitanPdfTextBlock? block,
    Rect frame,
  ) async {
    ByteData? pixels;
    try {
      pixels = await image.toByteData(format: ui.ImageByteFormat.rawRgba);
    } catch (error) {
      debugPrint('Page pixels unavailable: $error');
      return;
    }
    if (!mounted || pixels == null || !identical(image, _paper)) return;
    _paperPixels = pixels;
    if (block != null && _editingBlock?.id == block.id) {
      final paper = _paperBehind(block) ?? _paperColor;
      final ink = _inkIn(block, paper);
      if (paper != _paperColor || ink != _inkColor) {
        setState(() {
          _paperColor = paper;
          _inkColor = ink;
        });
      }
      return;
    }
    // An object picked up before the pixels were read is being carried as a
    // bare frame; now it can be carried as itself.
    if (_dragFrame == frame) {
      setState(() => _takeInk(block: _dragBlock, frame: frame));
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

  /// Where a paragraph's ink is on the page, in points: its box, grown to the
  /// edges of letters the box cut through, read from the page's own pixels,
  /// as the engine grows the cover it lays when a retype is saved. What is
  /// covered while a paragraph is typed over, and what is carried when one is
  /// picked up, are the same thing: everything the paragraph draws.
  Rect _inkPoints(pdf.TitanPdfTextBlock block, Color paper) {
    final box = rectOfBounds(block.bounds);
    final image = _paper;
    final pixels = _paperPixels;
    if (image == null || pixels == null || _page.width <= 0) return box;
    final scale = image.width / _page.width;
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
      paper,
      reachAcross: size * 0.5 * scale,
      reachDown: size * 0.35 * scale,
    );
    return box.expandToInclude(
      Rect.fromLTRB(
        grown.left / scale,
        grown.top / scale,
        grown.right / scale,
        grown.bottom / scale,
      ),
    );
  }

  /// [_inkPoints] in the page widget's own pixels.
  Rect _inkAround(pdf.TitanPdfTextBlock block) {
    final ink = _inkPoints(block, _paperColor);
    return Rect.fromLTRB(
      ink.left * _factor,
      ink.top * _factor,
      ink.right * _factor,
      ink.bottom * _factor,
    );
  }

  /// The paragraph's type, at [unit] pixels to the point.
  TextStyle _styleFor(pdf.TitanPdfTextBlock block, double unit) {
    final color = block.color;
    final size = block.fontSize > 0 ? block.fontSize : 12.0;
    // The pitch the paragraph is set to *now*, so line spacing the person
    // changed shows while they type rather than only after Done.
    final pitch = identical(_editingBlock, block)
        ? (_editController.layout.lineHeight ?? block.lineHeight)
        : block.lineHeight;
    return TextStyle(
      fontSize: size * unit,
      height: (pitch / size).clamp(0.8, 3.0),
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
      // A block with no colour is drawn in the PDF default, which is black,
      // not the theme's text colour, which is white in dark mode.
      // Recognised words state no colour either; for those the page's own
      // pixels say what the ink is.
      color: color == null ? (_inkColor ?? Colors.black) : toColor(color),
    );
  }

  /// How one span of a paragraph is drawn, at [unit] pixels to the point:
  /// its own face, size, colour, letter spacing and rise, over the
  /// paragraph's style.
  TextStyle _spanStyle(
    pdf.TitanPdfTextBlock block,
    pdf.TitanPdfTextSpan span,
    double unit,
  ) {
    final base = _styleFor(block, unit);
    final size = span.fontSize > 0 ? span.fontSize : block.fontSize;
    final color = span.color;
    final family = _fonts?.familyFor(span.fontKey);
    return base.copyWith(
      fontSize: size > 0 ? size * unit : null,
      fontFamily:
          family ??
          (span.monospace
              ? 'monospace'
              : span.serif
              ? 'serif'
              : base.fontFamily),
      letterSpacing: span.letterSpacing * unit,
      wordSpacing: span.wordSpacing * unit,
      color: color == null ? base.color : toColor(color),
      // Raised or lowered type sits off the line by this much.
      textBaseline: TextBaseline.alphabetic,
    );
  }

  /// The widest of [block]'s lines as the editor draws them, in points: the
  /// paragraph's own text in its own styling, with the spaces the page wrapped
  /// its lines at made into line breaks, laid out with no width limit.
  double _widestLine(pdf.TitanPdfTextBlock block) {
    if (_factor <= 0 || block.lines.isEmpty) return 0;
    final units = block.text.codeUnits.toList();
    var at = 0;
    for (final line in block.lines) {
      final start = block.text.indexOf(line.text, at);
      if (start < 0 || line.text.isEmpty) continue;
      at = start + line.text.length;
      if (at < units.length && units[at] == 0x20) units[at] = 0x0A;
    }
    final span = _editController.spansOver(
      String.fromCharCodes(units),
      style: _styleFor(block, _factor),
    );
    if (span == null) return 0;
    final painter = TextPainter(
      text: span,
      textDirection: TextDirection.ltr,
      textScaler: TextScaler.noScaling,
    )..layout();
    final widest = painter.width;
    painter.dispose();
    return widest / _factor;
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

    // The alignment the paragraph is set to now, so realigning it moves the
    // text under the caret straight away.
    final alignment =
        (identical(_editingBlock, block)
            ? _editController.layout.alignment
            : null) ??
        block.alignment;
    var left = frame.left;
    var width = frame.width + caretRoom;
    final open = identical(_editingBlock, block);
    // Wide enough for the page's own lines to stay whole, grown on the side
    // the lines are free to grow on.
    final extra = open ? _openWidest * _factor - frame.width : 0.0;
    if (extra > 0) {
      width += extra;
      left -= switch (alignment) {
        pdf.TitanPdfTextAlignment.right => extra,
        pdf.TitanPdfTextAlignment.center => extra / 2,
        _ => 0.0,
      };
    }
    // A one-line paragraph grows as it is typed into before it wraps, the way
    // the engine sets it: rightwards when left-aligned, out from its centre
    // when centred, leftwards against a right margin.
    if (block.lines.length <= 1 && !text.contains('\n')) {
      // Measured as the editor draws it: the document's own face at its
      // letter spacing, not in the paragraph's plain style, which measured a
      // letter-spaced heading short and let it wrap.
      final natural = TextPainter(
        text:
            (open ? _editController.spansOver(text, style: style) : null) ??
            TextSpan(text: text, style: style),
        textDirection: TextDirection.ltr,
        textScaler: TextScaler.noScaling,
        maxLines: 1,
      )..layout();
      final wanted = natural.width + caretRoom;
      natural.dispose();
      final pageWidth = _contentSize.width;
      final margin = 18 * _factor;
      double grow(double room) => math.max(width, math.min(wanted, room));
      switch (alignment) {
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
      align: switch (alignment) {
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
      // A tap off the paragraph finishes it, and a tap on another paragraph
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
    if (widget.tool.gesture == ToolGesture.tap) {
      widget.onTapTool(
        widget.tool,
        pdf.TitanPdfCanvasPoint(x: at.dx, y: at.dy),
      );
      return;
    }

    // Only Select reaches the text already on the page. Every other tool puts
    // something new down, and a tap with one of them armed must not open a
    // paragraph for typing, which is what it used to do, so tapping a line of
    // text with the rectangle tool in hand started an edit instead.
    if (widget.tool != Tool.select) return;

    final block = _blockAt(at);
    if (block != null) {
      editBlock(block, at: at);
      return;
    }

    // Not a paragraph, but a page holds more than paragraphs. A picture, a
    // shape, a stamp, a mark someone left: tapping one selects it, and the
    // panel beside the page then says what can be done to it. Nothing on the
    // page used to answer a touch except its text.
    final element = _elementAt(at);
    if (element != null) {
      if (!widget.selection.contains(element.id)) {
        HapticFeedback.selectionClick();
        widget.onSelectionChanged({element.id});
      }
      return;
    }

    if (widget.selection.isNotEmpty) {
      widget.onSelectionChanged(const {});
      return;
    }

    // Nothing reachable here. If it is text all the same, say why rather than
    // leaving the touch looking ignored.
    for (final hit in _hitsAt(at)) {
      if (hit.text == null) continue;
      widget.onRefusal(
        hit.locked ? t('Locked') : t('Can’t edit this text'),
      );
      return;
    }
  }

  /// A tap with Add text: a line starting there, at a plain reading size.
  ///
  /// The box's height is what the size is taken from ([newTextSize]); its
  /// width is only the room the line has before the page runs out, since the
  /// engine draws new text at its own natural width rather than stretching it
  /// to whatever was dragged.
  void _addTextAt(Offset at) {
    final page = _page;
    final left = at.dx.clamp(0.0, math.max(0.0, page.width - 24)).toDouble();
    final width = math.max(24.0, page.width - left - 18);
    final top = math.max(0.0, at.dy - 8);
    unawaited(
      widget.onDrawRectangle(
        Tool.text,
        DragBox(
          from: Offset(left, top),
          to: Offset(left + math.min(width, page.width - left), top + 16),
        ),
      ),
    );
  }

  void _longPressStart(LongPressStartDetails details) {
    if (editing || widget.tool != Tool.select) return;
    final at = _toPoints(details.localPosition);
    final block = _blockAt(at);
    if (block != null) {
      final refusal = block.refusal;
      if (refusal != null) {
        widget.onRefusal(refusal);
        return;
      }
      HapticFeedback.selectionClick();
      widget.onSelectionChanged(block.elementIds.toSet());
      _pickUp(block: block, at: at, global: details.globalPosition);
      return;
    }

    // Everything else on the page is picked up the same way a paragraph is.
    final element = _elementAt(at);
    if (element == null) return;
    if (element.locked) {
      widget.onRefusal(
        t('Locked'),
      );
      return;
    }
    HapticFeedback.selectionClick();
    widget.onSelectionChanged({element.id});
    _pickUp(element: element, at: at, global: details.globalPosition);
  }

  void _longPressMove(LongPressMoveUpdateDetails details) =>
      _updateDrag(details.globalPosition);

  void _startDrag(
    Offset global, {
    pdf.TitanPdfTextBlock? block,
    pdf.TitanPdfCanvasElement? element,
    _Handle? handle,
  }) {
    final at = _pointsOf(global);
    if (at == null) return;
    if (handle == null) {
      _pickUp(at: at, global: global, block: block, element: element);
      return;
    }
    final frame = block != null
        ? rectOfBounds(block.bounds)
        : element != null
        ? rectOfBounds(element.bounds)
        : null;
    if (frame == null) return;
    _stopFlight();
    setState(() {
      _dragBlock = block;
      _dragElement = element;
      _dragFrame = frame;
      _dragStart = at;
      _dragNow = at;
      _pointerGlobal = global;
      _resizing = handle;
      _resizeOrigin = frame;
      _moving = false;
    });
  }

  /// An object is picked up: it leaves the page and follows the finger from
  /// here until it is let go.
  void _pickUp({
    required Offset at,
    required Offset global,
    pdf.TitanPdfTextBlock? block,
    pdf.TitanPdfCanvasElement? element,
  }) {
    final frame = block != null
        ? rectOfBounds(block.bounds)
        : element != null
        ? rectOfBounds(element.bounds)
        : null;
    if (frame == null) return;
    _stopFlight();
    setState(() {
      _dragBlock = block;
      _dragElement = element;
      _dragFrame = frame;
      _dragStart = at;
      _dragNow = at;
      _pointerGlobal = global;
      // Reading the page's pixels is what lets the object be carried as itself
      // rather than as a frame; it is started here so that it is ready by the
      // time the finger has moved, and read once for the whole journey.
      _takeInk(block: block, frame: frame);
      _resizing = null;
      _resizeOrigin = null;
      _moving = true;
    });
    _edgeScroll ??= Timer.periodic(
      const Duration(milliseconds: 16),
      (_) => _scrollAtEdge(),
    );
  }

  /// What an object about to be carried takes with it: the colour of the page
  /// behind it, and everything it draws.
  ///
  /// A paragraph's box is the producer's idea of where its glyphs are, and
  /// letters routinely stick out of it, so what it draws has to be found in
  /// the page's own pixels. Everything else states its own box exactly: an
  /// image is its rectangle, so that box is what travels.
  void _takeInk({pdf.TitanPdfTextBlock? block, required Rect frame}) {
    final paper = _paperAround(frame);
    _dragPaper = paper;
    if (paper == null) {
      _dragInk = null;
      return;
    }
    _dragInk = block == null ? frame : _inkPoints(block, paper);
  }

  void _updateDrag(Offset global) {
    _pointerGlobal = global;
    final at = _pointsOf(global);
    if (at == null || _dragStart == null) return;
    setState(() => _dragNow = at);
  }

  /// A paragraph carried to the edge of the view takes the page with it, so
  /// where it is going does not have to be on screen when it sets off.
  void _scrollAtEdge() {
    final global = _pointerGlobal;
    final box = _viewKey.currentContext?.findRenderObject();
    if (!_moving || global == null || box is! RenderBox || !box.attached) {
      return;
    }
    final at = box.globalToLocal(global);
    final push = Offset(
      edgePush(at.dx, box.size.width, _edgeBand, _edgeSpeed),
      edgePush(at.dy, box.size.height, _edgeBand, _edgeSpeed),
    );
    if (push == Offset.zero || !_panBy(push)) return;
    // The page has moved under a finger that may not have: either way the
    // paragraph is somewhere new on it.
    _updateDrag(global);
  }

  /// Scroll the page by [delta] logical pixels, no further than its edges.
  /// False when it was already as far as it goes.
  bool _panBy(Offset delta) {
    final matrix = _viewer.value;
    final scale = matrix.getMaxScaleOnAxis();
    final translation = matrix.getTranslation();
    final content = _contentSize;
    // The page never scrolls past its own edges, and never away from the top
    // left when it is smaller than the view.
    double within(double wanted, double room) =>
        math.min(math.max(wanted, math.min(0, room)), 0);
    final dx = within(
      translation.x + delta.dx,
      _viewport.width - content.width * scale,
    );
    final dy = within(
      translation.y + delta.dy,
      _viewport.height - content.height * scale,
    );
    if (dx == translation.x && dy == translation.y) return false;
    _viewer.value = matrix.clone()..setTranslationRaw(dx, dy, 0);
    return true;
  }

  void _finishDrag() {
    final block = _dragBlock;
    final element = _dragElement;
    final resizeTo = _resizePreview;
    final drop = _dropPlace(_viewer.value.getMaxScaleOnAxis());
    final wasResizing = _resizing != null;
    setState(_resetDrag);
    if (block == null && element == null) return;

    final landed = wasResizing
        ? (resizeTo != null && resizeTo.width > 8 && resizeTo.height > 4
              ? resizeTo
              : null)
        : (drop != null && drop.delta.distance >= 1 ? drop.frame : null);
    if (landed == null) return;

    if (block != null) {
      // A paragraph is re-wrapped by its frame: a narrower box means narrower
      // lines, not smaller type.
      widget.onBlockBounds(block.elementIds.toList(), boundsOfRect(landed));
      return;
    }
    widget.onElementBounds(
      element!.id,
      boundsOfRect(landed),
      element.rotationDegrees,
    );
  }

  void _resetDrag() {
    _edgeScroll?.cancel();
    _edgeScroll = null;
    _draft = null;
    _marking = const [];
    _dragStart = null;
    _dragNow = null;
    _dragBlock = null;
    _dragElement = null;
    _dragFrame = null;
    _pointerGlobal = null;
    _dragPaper = null;
    _dragInk = null;
    _moving = false;
    _resizing = null;
    _resizeOrigin = null;
  }

  void _draftStart(DragStartDetails details) {
    _stopFlight();
    final at = _toPoints(details.localPosition);
    setState(() {
      _dragStart = at;
      _dragNow = at;
      _draft = DragBox(from: at, to: at);
    });
  }

  void _draftUpdate(DragUpdateDetails details) {
    final start = _dragStart;
    if (start == null) return;
    final at = _toPoints(details.localPosition);
    setState(() {
      _dragNow = at;
      _draft = DragBox(from: start, to: at);
    });
  }

  void _draftEnd(DragEndDetails _) {
    final draft = _draft;
    final tool = widget.tool;
    setState(_resetDrag);
    if (draft == null || !worthDrawing(tool, draft)) return;
    unawaited(
      _keepDrawn(
        _Drawn(tool: tool, box: draft, color: _drawColor, width: _drawWidth),
        () => widget.onDrawRectangle(tool, draft),
      ),
    );
  }

  // ---------------------------------------------------------------- freehand

  /// Drawing with the finger keeps every point it passed through, in page
  /// coordinates, so what the engine draws is the line that was drawn rather
  /// than a straightened version of it.
  void _strokeStart(DragStartDetails details) {
    final at = _toPoints(details.localPosition);
    setState(() => _stroke = [at]);
  }

  void _strokeUpdate(DragUpdateDetails details) {
    if (_stroke.isEmpty) return;
    final at = _toPoints(details.localPosition);
    // Points closer together than a third of a point say nothing about the
    // shape and cost an entry in the saved path apiece.
    final last = _stroke.last;
    if ((at - last).distanceSquared < 0.1) return;
    setState(() => _stroke = [..._stroke, at]);
  }

  void _strokeEnd(DragEndDetails _) {
    final stroke = _stroke;
    final tool = widget.tool;
    setState(() => _stroke = const []);
    if (stroke.length < 2) return;
    unawaited(
      _keepDrawn(
        _Drawn(
          tool: tool,
          stroke: stroke,
          color: _drawColor,
          width: _drawWidth,
        ),
        () => widget.onStroke(tool, [
          for (final point in stroke)
            pdf.TitanPdfCanvasPoint(x: point.dx, y: point.dy),
        ]),
      ),
    );
  }

  // --------------------------------------------------------------- afterglow

  /// The colour and width the armed tool draws in, as the page will show it.
  Color get _drawColor => widget.markColor;
  double get _drawWidth => widget.strokeWidth;

  /// Go on drawing what the finger just drew until the engine's own drawing of
  /// it arrives.
  ///
  /// [act] is the editor's handler. It is awaited because some of them stop to
  /// ask something first, a picture waits for the file picker, and because
  /// its completion is what says whether anything was added at all: an edit
  /// that happened moved the session's generation on, and one that was refused
  /// or cancelled did not. Nothing is guessed about how long a redraw takes;
  /// the timeout is only there so a redraw that never lands cannot leave a
  /// drawing stuck on the page.
  Future<void> _keepDrawn(_Drawn drawn, Future<void> Function() act) async {
    final before = widget.session.generation;
    setState(() => _afterglow = drawn);
    await act();
    if (!mounted) return;
    final now = widget.session.generation;
    if (now == before) {
      setState(_clearAfterglow);
      return;
    }
    _afterglowGeneration = now;
    _afterglowTimeout?.cancel();
    _afterglowTimeout = Timer(const Duration(seconds: 6), () {
      if (mounted) setState(_clearAfterglow);
    });
  }

  void _clearAfterglow() {
    _afterglowTimeout?.cancel();
    _afterglowTimeout = null;
    _afterglow = null;
    _afterglowGeneration = 0;
  }

  // ----------------------------------------------------------------- marking

  /// A mark is drawn by dragging across words, the way a pen goes over a line
  /// of print, not by boxing a region, which would mark the paper between
  /// two columns as readily as the words.
  void _markStart(DragStartDetails details) {
    final at = _toPoints(details.localPosition);
    setState(() {
      _dragStart = at;
      _dragNow = at;
      _marking = const [];
    });
  }

  void _markUpdate(DragUpdateDetails details) {
    final start = _dragStart;
    if (start == null) return;
    final at = _toPoints(details.localPosition);
    setState(() {
      _dragNow = at;
      _marking = markupRegions(_blocks, start, at);
    });
  }

  void _markEnd(DragEndDetails _) {
    final tool = widget.tool;
    final kind = tool.markup;
    final regions = _marking;
    setState(_resetDrag);
    if (kind == null || regions.isEmpty) return;
    unawaited(
      _keepDrawn(
        _Drawn(
          tool: tool,
          marking: regions,
          color: _drawColor,
          width: _drawWidth,
        ),
        () async => widget.onMarkup(kind, regions),
      ),
    );
  }

  /// Where the object under the finger would land if it were let go now, at
  /// the zoom the page is at, which is what the room for lining it up with
  /// its neighbours is measured in.
  DropPlace? _dropPlace(double zoom) {
    final frame = _dragFrame;
    final start = _dragStart;
    final now = _dragNow;
    if (!_moving || frame == null || start == null || now == null) return null;
    final page = _page;
    final unit = _factor * zoom;
    return dropPlace(
      frame: frame,
      delta: now - start,
      others: _neighbours(),
      page: Size(page.width, page.height),
      tolerance: unit > 0 ? _snapReach / unit : _snapReach,
    );
  }

  /// What a dragged object can line itself up against: the paragraphs on the
  /// page and, once something other than a paragraph is being moved, the other
  /// objects too. Whatever is being dragged is left out of its own guides.
  List<Rect> _neighbours() {
    final blockId = _dragBlock?.id;
    final elementId = _dragElement?.id;
    return [
      for (final other in _blocks)
        if (other.id != blockId) rectOfBounds(other.bounds),
      if (elementId != null)
        for (final other in _page.elements)
          if (other.id != elementId && _isReachable(other))
            rectOfBounds(other.bounds),
    ];
  }

  Rect? get _resizePreview =>
      _resizeReach(_viewer.value.getMaxScaleOnAxis())?.$1;

  /// Where the frame being re-wrapped now reaches, and the column it came
  /// level with, at the zoom the page is at.
  ///
  /// A corner follows the finger's travel, not the finger itself: a fingertip
  /// grabs a corner from a few points away, and the frame should not jump by
  /// that much the moment it moves. A side handle lines up with the paragraphs
  /// around it, as a move does.
  (Rect, double?)? _resizeReach(double zoom) {
    final origin = _resizeOrigin;
    final handle = _resizing;
    final start = _dragStart;
    final now = _dragNow;
    if (origin == null || handle == null || start == null || now == null) {
      return null;
    }
    if (handle == _Handle.left || handle == _Handle.right) {
      final unit = _factor * zoom;
      return stretchFrame(
        frame: origin,
        leftEdge: handle == _Handle.left,
        dx: now.dx - start.dx,
        others: _neighbours(),
        pageWidth: _page.width,
        tolerance: unit > 0 ? _snapReach / unit : _snapReach,
      );
    }
    return (
      _applyHandle(origin, handle, _corner(origin, handle) + (now - start)),
      null,
    );
  }

  static Offset _corner(Rect rect, _Handle handle) => switch (handle) {
    _Handle.topLeft => rect.topLeft,
    _Handle.topRight => rect.topRight,
    _Handle.bottomLeft => rect.bottomLeft,
    _Handle.bottomRight => rect.bottomRight,
    _Handle.left => Offset(rect.left, rect.center.dy),
    _Handle.right => Offset(rect.right, rect.center.dy),
  };

  static Rect _applyHandle(Rect origin, _Handle handle, Offset to) {
    var (left, top, right, bottom) = (
      origin.left,
      origin.top,
      origin.right,
      origin.bottom,
    );
    switch (handle) {
      case _Handle.left:
        return Rect.fromLTRB(
          math.min(to.dx, origin.right - _leastWidth),
          origin.top,
          origin.right,
          origin.bottom,
        );
      case _Handle.right:
        return Rect.fromLTRB(
          origin.left,
          origin.top,
          math.max(to.dx, origin.left + _leastWidth),
          origin.bottom,
        );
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

  /// Drag the selection to move it; drag a corner to resize it, which for a
  /// paragraph means re-wrapping it.
  ///
  /// These sit above the page so they win a drag that starts on them, and
  /// everywhere else a drag still scrolls. A paragraph and a picture get
  /// exactly the same frame and the same handles, because to the person moving
  /// them they are the same thing.
  Widget _selectionControls({
    pdf.TitanPdfTextBlock? block,
    pdf.TitanPdfCanvasElement? element,
  }) {
    final bounds = block?.bounds ?? element?.bounds;
    if (bounds == null) return const SizedBox.shrink();
    // A tap on a paragraph opens it for typing. A tap on anything else does
    // nothing here: it is already selected, and the panel beside the page is
    // where it is worked on.
    void openIfText(Offset global) {
      if (block == null) return;
      final at = _pointsOf(global);
      if (at != null) editBlock(block, at: at);
    }

    return Positioned.fill(
      child: ValueListenableBuilder<Matrix4>(
        valueListenable: _viewer,
        builder: (context, matrix, _) {
          final reach = _handleReach / matrix.getMaxScaleOnAxis();
          final frame = _onPage(bounds);
          return Stack(
            clipBehavior: Clip.none,
            children: [
              Positioned.fromRect(
                rect: frame,
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTapUp: (details) => openIfText(details.globalPosition),
                  onPanStart: (details) => _startDrag(
                    details.globalPosition,
                    block: block,
                    element: element,
                  ),
                  onPanUpdate: (details) => _updateDrag(details.globalPosition),
                  onPanEnd: (_) => _finishDrag(),
                  onPanCancel: () => setState(_resetDrag),
                ),
              ),
              // Corners first, so the side circles and the keyframe, which
              // are what a short paragraph's frame really offers: win where
              // they overlap on a box only a line or two tall.
              for (final handle in _Handle.values)
                Positioned(
                  left: _corner(frame, handle).dx - reach / 2,
                  top: _corner(frame, handle).dy - reach / 2,
                  width: reach,
                  height: reach,
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    // A handle covers most of a small paragraph, so a tap on
                    // one has to mean what a tap on the paragraph means.
                    onTapUp: (details) => openIfText(details.globalPosition),
                    onPanStart: (details) => _startDrag(
                      details.globalPosition,
                      block: block,
                      element: element,
                      handle: handle,
                    ),
                    onPanUpdate: (details) =>
                        _updateDrag(details.globalPosition),
                    onPanEnd: (_) => _finishDrag(),
                    onPanCancel: () => setState(_resetDrag),
                  ),
                ),
              // The keyframe: dragging it moves the object, the same way
              // dragging the object itself does.
              Positioned(
                left: moveGrip(frame).dx - reach / 2,
                top: moveGrip(frame).dy - reach / 2,
                width: reach,
                height: reach,
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onTapUp: (details) => openIfText(details.globalPosition),
                  onPanStart: (details) => _startDrag(
                    details.globalPosition,
                    block: block,
                    element: element,
                  ),
                  onPanUpdate: (details) => _updateDrag(details.globalPosition),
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
        // Pixels to the point, so a size in points is shown at the size the
        // engine will draw it. Set here rather than only when the paragraph
        // opens: turning the phone changes the page's scale under the caret.
        // No listener hears this, so it is safe during a build.
        _editController.unit = _factor;
        final typeset = editingBlock == null
            ? null
            : _typesetFor(editingBlock, _editController.text);
        final pending = _pending;
        final selected = editing ? null : (_dragBlock ?? _selectedBlock);
        final selectedElement = editing || selected != null
            ? null
            : (_dragElement ?? _selectedElement);
        final drafting = widget.tool.isDragged && !editing;
        final marking = widget.tool.markup != null && !editing;
        final drawing = widget.tool.gesture == ToolGesture.freehand && !editing;
        final accent = Theme.of(context).colorScheme.primary;

        return InteractiveViewer(
          key: _viewKey,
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
                    // Exactly one of the three drag behaviours is live at a
                    // time, decided by the armed tool's gesture. Panning the
                    // page stays with `InteractiveViewer` when none is.
                    onPanStart: drafting
                        ? _draftStart
                        : marking
                        ? _markStart
                        : drawing
                        ? _strokeStart
                        : null,
                    onPanUpdate: drafting
                        ? _draftUpdate
                        : marking
                        ? _markUpdate
                        : drawing
                        ? _strokeUpdate
                        : null,
                    onPanEnd: drafting
                        ? _draftEnd
                        : marking
                        ? _markEnd
                        : drawing
                        ? _strokeEnd
                        : null,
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
                          builder: (context, matrix, _) {
                            final zoom = matrix.getMaxScaleOnAxis();
                            final drop = _dropPlace(zoom);
                            final paper = _dragPaper;
                            final image = _paper;
                            return CustomPaint(
                              painter: _OverlayPainter(
                                factor: _factor,
                                zoom: zoom,
                                blocks: blocks,
                                showOutlines:
                                    widget.showOutlines &&
                                    widget.tool == Tool.select &&
                                    !editing &&
                                    pending == null,
                                accent: accent,
                                tool: widget.tool,
                                redactions: widget.redactions,
                                draft: _draft,
                                afterglow: _afterglow,
                                stroke: _stroke,
                                strokeClosed: widget.tool == Tool.polygon,
                                marking: _marking,
                                markColor: widget.markColor,
                                strokeWidth: widget.strokeWidth,
                                markKind: widget.tool.markup,
                                drop: drop,
                                resizeGuide: _resizeReach(zoom)?.$2,
                                page: image,
                                pageScale: image == null || page.width <= 0
                                    ? 1
                                    : image.width / page.width,
                                carried: drop == null ? null : _dragInk,
                                carriedPaper: paper,
                                resizePreview: _resizeReach(zoom)?.$1,
                                selectedBounds: switch (selected?.bounds ??
                                    selectedElement?.bounds) {
                                  final bounds? => rectOfBounds(bounds),
                                  null => null,
                                },
                              ),
                            );
                          },
                        ),
                      ],
                    ),
                  ),
                ),
                if (selected != null && widget.tool == Tool.select)
                  _selectionControls(block: selected),
                if (selectedElement != null && widget.tool == Tool.select)
                  _selectionControls(element: selectedElement),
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

/// A mark the finger has finished making, drawn over the page until the
/// engine's own drawing of it arrives.
///
/// It holds what the tool was given, not a picture: the same painting code
/// draws the drag under the finger and the mark left behind it, so the two
/// cannot look different from each other.
@immutable
class _Drawn {
  const _Drawn({
    required this.tool,
    required this.color,
    required this.width,
    this.box,
    this.stroke = const [],
    this.marking = const [],
  });

  final Tool tool;
  final Color color;
  final double width;
  final DragBox? box;
  final List<Offset> stroke;
  final List<Rect> marking;

  @override
  bool operator ==(Object other) =>
      other is _Drawn &&
      other.tool == tool &&
      other.color == color &&
      other.width == width &&
      other.box == box &&
      identical(other.stroke, stroke) &&
      identical(other.marking, marking);

  @override
  int get hashCode => Object.hash(tool, color, width, box, stroke, marking);
}

/// Whether a drag says enough for [tool] to act on it.
///
/// A box tool needs a box. A line or an arrow needs only a length, and
/// measuring one by the height of its bounding rectangle is why a flat line,
/// the commonest line anyone draws, was silently thrown away: its box is eight
/// points wide and none tall, so the "bigger than 8 × 8" test failed it and the
/// touch did nothing at all.
@visibleForTesting
bool worthDrawing(Tool tool, DragBox box) => tool.isSegment
    ? box.length >= 4
    : box.rect.width >= 6 && box.rect.height >= 6;

/// The largest box of [aspect] (width ÷ height) that fits inside [box],
/// centred in it.
///
/// What a picture needs when it is dropped into a rectangle someone dragged
/// with a finger: nobody drags a box that happens to be 3:2, and a photograph
/// stretched to fill one is the first thing anyone notices. The drag says how
/// big and where; the picture says what shape.
Rect fitWithin(Rect box, double aspect) {
  if (!aspect.isFinite || aspect <= 0 || box.isEmpty) return box;
  final wide = box.width / box.height < aspect;
  final width = wide ? box.width : box.height * aspect;
  final height = wide ? box.width / aspect : box.height;
  return Rect.fromCenter(center: box.center, width: width, height: height);
}

/// A picture's width ÷ height, read from the file's header.
///
/// Null when the bytes are not a picture this device can read: in which case
/// the engine is handed the box as drawn and refuses the bytes itself, which
/// is the refusal worth showing.
Future<double?> imageShape(Uint8List bytes) async {
  ui.ImmutableBuffer? buffer;
  try {
    buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
    // A descriptor reads the header only: the pixels are never decoded, so
    // this costs the same for a 40-megapixel photograph as for an icon.
    final descriptor = await ui.ImageDescriptor.encoded(buffer);
    final width = descriptor.width;
    final height = descriptor.height;
    descriptor.dispose();
    if (width <= 0 || height <= 0) return null;
    return width / height;
  } catch (error) {
    debugPrint('Image size unavailable: $error');
    return null;
  } finally {
    buffer?.dispose();
  }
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

/// Where a paragraph being carried has come to rest this frame.
@immutable
class DropPlace {
  const DropPlace({
    required this.frame,
    required this.delta,
    this.verticalGuide,
    this.horizontalGuide,
  });

  /// The paragraph's frame where it now is, in page points.
  final Rect frame;

  /// How far it has actually travelled from where it was drawn: the finger's
  /// journey, lined up and kept on the page.
  final Offset delta;

  /// The column and the row it came level with, when it came level with one,
  /// in page points. What the guides drawn across the page are.
  final double? verticalGuide;
  final double? horizontalGuide;

  @override
  bool operator ==(Object other) =>
      other is DropPlace &&
      other.frame == frame &&
      other.delta == delta &&
      other.verticalGuide == verticalGuide &&
      other.horizontalGuide == horizontalGuide;

  @override
  int get hashCode => Object.hash(frame, delta, verticalGuide, horizontalGuide);
}

/// Where a paragraph whose [frame] has been dragged by [delta] lands.
///
/// A finger is not precise enough to line one paragraph up with another by eye
/// on a phone, so an edge or a centre that comes within [tolerance] of
/// another's, or of the page's own edges and middle, takes its place exactly,
/// and the line it took is reported so it can be drawn. This is the rule the
/// engine snaps by (`canvas.rs` `snapped_delta`): the nearest of all of them
/// wins, and nothing moves further than the tolerance.
///
/// The paragraph is then kept on its page. Text carried over the edge would be
/// text nobody can read or reach again, and the page is the only place the
/// whole document agrees is there.
@visibleForTesting
DropPlace dropPlace({
  required Rect frame,
  required Offset delta,
  required List<Rect> others,
  required Size page,
  required double tolerance,
}) {
  final columns = <double>[0, page.width / 2, page.width];
  final rows = <double>[0, page.height / 2, page.height];
  for (final other in others) {
    columns.addAll([other.left, other.center.dx, other.right]);
    rows.addAll([other.top, other.center.dy, other.bottom]);
  }
  final (dx, column) = _snapped(
    [frame.left, frame.center.dx, frame.right],
    delta.dx,
    tolerance,
    columns,
  );
  final (dy, row) = _snapped(
    [frame.top, frame.center.dy, frame.bottom],
    delta.dy,
    tolerance,
    rows,
  );

  // One that will not fit on the page keeps its own left edge rather than
  // being pinned by an edge it is wider than.
  double onPage(double start, double span, double within) =>
      span >= within ? start : math.min(math.max(start, 0), within - span);
  final moved = frame.shift(Offset(dx, dy));
  final left = onPage(moved.left, frame.width, page.width);
  final top = onPage(moved.top, frame.height, page.height);
  return DropPlace(
    frame: Rect.fromLTWH(left, top, frame.width, frame.height),
    delta: Offset(left - frame.left, top - frame.top),
    // A guide the edge of the page pulled the paragraph back off is not one it
    // is standing on.
    verticalGuide: left == moved.left ? column : null,
    horizontalGuide: top == moved.top ? row : null,
  );
}

/// The travel nearest [requested] that puts one of [anchors] on one of
/// [guides], and that guide, or [requested] itself when none is within
/// [tolerance].
(double, double?) _snapped(
  List<double> anchors,
  double requested,
  double tolerance,
  List<double> guides,
) {
  double? best;
  double? onto;
  for (final anchor in anchors) {
    for (final guide in guides) {
      final adjustment = guide - (anchor + requested);
      if (adjustment.abs() > tolerance) continue;
      if (best != null && adjustment.abs() >= best.abs()) continue;
      best = adjustment;
      onto = guide;
    }
  }
  return best == null ? (requested, null) : (requested + best, onto);
}

/// How far to scroll a view this frame to follow a finger at [at] along an
/// axis [span] long: nothing until the finger comes within [band] of one end,
/// then up to [speed] at the very edge.
///
/// Positive moves the page's content after the finger: the page slides down
/// when the finger is held at the top, bringing what is above into view. A
/// view with no room for two bands never scrolls itself: the whole of it is
/// within reach of the finger already.
@visibleForTesting
double edgePush(double at, double span, double band, double speed) {
  if (span <= 2 * band || band <= 0) return 0;
  if (at < band) return speed * (1 - math.max(at, 0) / band);
  if (at > span - band) return -speed * (1 - math.max(span - at, 0) / band);
  return 0;
}

/// The paragraph a touch at [at] means, within [slop] of it, all in page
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
/// is zoomed to [readable], unless that would push the paragraph wider than
/// the [viewportWidth] it could otherwise fit in, in which case it is zoomed
/// only as far as fitting allows. A line cut off at both edges of the screen
/// cannot be read however large its letters are.
///
/// Fitting may take the type a little under [legible], to [nearly] of it, so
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

/// A view of the page, at [scale], that shows [target], both in the page
/// widget's pixels: moving no further from [current] than it has to.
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
/// That border is the paper a paragraph is printed on: a white page, a grey
/// card, a coloured banner, with the odd letter of a neighbour crossing it,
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
/// side there are more of: dark type on light paper, or light type on a dark
/// band, and of those the most extreme third, the cores of the strokes rather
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
/// clean: the letter a box cut through ends there, and whatever follows is
/// not the box's, and a row at a time until two are, so an i keeps its dot;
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
/// is drawn, after an edit, and when a zoom asks for a sharper one.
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
        t('Page not drawn'),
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
    required this.tool,
    required this.redactions,
    required this.draft,
    required this.afterglow,
    required this.stroke,
    required this.strokeClosed,
    required this.marking,
    required this.markColor,
    required this.strokeWidth,
    required this.markKind,
    required this.drop,
    required this.resizeGuide,
    required this.page,
    required this.pageScale,
    required this.carried,
    required this.carriedPaper,
    required this.resizePreview,
    required this.selectedBounds,
  });

  final double factor;
  final double zoom;
  final List<pdf.TitanPdfTextBlock> blocks;
  final bool showOutlines;
  final Color accent;

  /// What is armed, so the drag under the finger can be drawn as the thing it
  /// is about to become rather than as a rectangle.
  final Tool tool;

  /// Regions marked for redaction on this page, in page points.
  final List<Rect> redactions;

  /// The drag being made, both its ends.
  final DragBox? draft;

  /// The mark the last drag made, drawn until the engine's drawing of it is on
  /// the page.
  final _Drawn? afterglow;

  /// The freehand stroke being drawn, in page points, and whether the tool
  /// will close it into a shape when it is let go.
  final List<Offset> stroke;
  final bool strokeClosed;

  /// The words a mark is being dragged across, and what it will look like.
  final List<Rect> marking;

  /// The colour and width the armed tool draws in, as the page will show it.
  final Color markColor;
  final double strokeWidth;
  final pdf.TitanPdfMarkupKind? markKind;

  /// Where the paragraph being carried has got to, while one is being carried.
  final DropPlace? drop;

  /// The column a side handle has brought the frame's edge level with.
  final double? resizeGuide;

  /// The page as last drawn, and its pixels to the point. A carried paragraph
  /// is drawn from these, so it travels as itself: its own type, its own
  /// colour, a scan's own ink, rather than as an empty box.
  final ui.Image? page;
  final double pageScale;

  /// Everything the carried paragraph draws, in page points, and the colour of
  /// the page behind it. Null until the page's pixels have been read.
  final Rect? carried;
  final Color? carriedPaper;

  final Rect? resizePreview;
  final Rect? selectedBounds;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(factor);
    // One pixel on screen, in page points, at this zoom.
    final pixel = 1 / (factor * zoom);

    // The stroke under the finger, drawn as it is made, in the colour and
    // width the engine is about to draw it in. Without this a freehand tool
    // looks like nothing is happening until the finger lifts; drawn in the
    // theme's accent instead, as it used to be, a pen set to blue drew a red
    // line and then turned blue.
    _paintStroke(canvas, stroke, strokeClosed, markColor, strokeWidth, pixel);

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

    final place = drop;
    final bounds = selectedBounds;
    if (place != null) {
      _paintCarried(
        canvas,
        place,
        Size(size.width / factor, size.height / factor),
        pixel,
      );
    } else if (bounds != null) {
      canvas.drawRect(
        bounds,
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2 * pixel
          ..color = accent,
      );
      _paintHandles(canvas, pixel);
      // The column a side handle has brought the frame's edge level with,
      // drawn the way a move's guide is.
      final column = resizeGuide;
      if (column != null) {
        canvas.drawLine(
          Offset(column, 0),
          Offset(column, size.height / factor),
          Paint()
            ..strokeWidth = pixel
            ..color = accent,
        );
      }
    }

    _paintMarking(canvas, marking, markKind, markColor);

    // What has been marked for redaction, drawn as what applying it will
    // leave. These are held outside the document until they are applied, so
    // nothing but this draws them: a marked region used to be invisible the
    // moment the finger lifted.
    for (final region in redactions) {
      _paintRedaction(canvas, region, pixel);
    }

    // The drag under the finger, drawn as the thing it is about to become.
    final drafting = draft;
    if (drafting != null) {
      _paintTool(canvas, tool, drafting, markColor, strokeWidth, pixel);
    }

    // And what the last drag became, until the page itself shows it.
    final left = afterglow;
    if (left != null) {
      final box = left.box;
      if (box != null) {
        _paintTool(canvas, left.tool, box, left.color, left.width, pixel);
      }
      _paintStroke(
        canvas,
        left.stroke,
        left.tool == Tool.polygon,
        left.color,
        left.width,
        pixel,
      );
      _paintMarking(canvas, left.marking, left.tool.markup, left.color);
    }
  }

  /// A freehand path, as the engine will draw it.
  void _paintStroke(
    Canvas canvas,
    List<Offset> points,
    bool closed,
    Color color,
    double width,
    double pixel,
  ) {
    if (points.length < 2) return;
    final path = Path()..moveTo(points.first.dx, points.first.dy);
    for (final point in points.skip(1)) {
      path.lineTo(point.dx, point.dy);
    }
    if (closed) path.close();
    canvas.drawPath(
      path,
      Paint()
        ..style = PaintingStyle.stroke
        // The engine draws in points; below a pixel on screen the preview
        // would be thinner than what lands, which reads as the line changing
        // when the finger lifts.
        ..strokeWidth = math.max(width, pixel)
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round
        ..color = color,
    );
  }

  /// A dragged tool, drawn as what it will put on the page.
  ///
  /// This is the whole of the fix for "everything shows a red rectangle before
  /// placing": a line was previewed as a box, an arrow as a box, a picture as
  /// a box, all of them in the theme's accent, which in this app is a dark
  /// red. A shape is now drawn as that shape in its own colour and width, and
  /// a tool whose contents are picked afterwards gets a dashed frame that says
  /// what is going in it and how big it is.
  void _paintTool(
    Canvas canvas,
    Tool tool,
    DragBox box,
    Color color,
    double width,
    double pixel,
  ) {
    final stroke = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = math.max(width, pixel)
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round
      ..color = color;
    switch (tool) {
      case Tool.line:
        canvas.drawLine(box.from, box.to, stroke);
      case Tool.arrow:
        canvas.drawLine(box.from, box.to, stroke);
        _paintArrowHead(canvas, box, color, math.max(width, pixel));
      case Tool.rectangle:
        canvas.drawRect(box.rect, stroke);
      case Tool.ellipse:
        canvas.drawOval(box.rect, stroke);
      case Tool.redact:
        _paintRedaction(canvas, box.rect, pixel);
      default:
        _paintPlaceholder(canvas, tool, box.rect, pixel);
    }
  }

  /// A region marked for redaction: what applying it will leave behind, so
  /// what is marked reads as what will be lost rather than as a coloured
  /// outline. The white edge is what keeps it apart from the black the page
  /// may already have on it.
  void _paintRedaction(Canvas canvas, Rect region, double pixel) {
    canvas.drawRect(region, Paint()..color = const Color(0xFF000000));
    canvas.drawRect(
      region,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = pixel
        ..color = const Color(0xFFFFFFFF),
    );
  }

  /// The head of an arrow, at the end the finger finished on.
  void _paintArrowHead(Canvas canvas, DragBox box, Color color, double width) {
    final along = box.to - box.from;
    final length = along.distance;
    if (length < 0.01) return;
    final unit = along / length;
    // Big enough to read at a hairline width, never longer than the arrow.
    final arm = math.min(length, math.max(width * 4, 6.0));
    final across = Offset(-unit.dy, unit.dx) * (arm * 0.42);
    final base = box.to - unit * arm;
    canvas.drawPath(
      Path()
        ..moveTo(box.to.dx, box.to.dy)
        ..lineTo(base.dx + across.dx, base.dy + across.dy)
        ..lineTo(base.dx - across.dx, base.dy - across.dy)
        ..close(),
      Paint()..color = color,
    );
  }

  /// A frame for something chosen after it is drawn: a picture, a link, a
  /// stamp, with its name and its size on it.
  void _paintPlaceholder(Canvas canvas, Tool tool, Rect frame, double pixel) {
    _dashRect(
      canvas,
      frame,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.5 * pixel
        ..color = accent,
      dash: 6 * pixel,
    );
    canvas.drawRect(frame, Paint()..color = accent.withValues(alpha: 0.08));

    final label = TextPainter(
      text: TextSpan(
        text:
            '${t(tool.label)}  ${frame.width.round()} × ${frame.height.round()} pt',
        style: TextStyle(
          color: const Color(0xFFFFFFFF),
          fontSize: 11 * pixel,
          fontWeight: FontWeight.w500,
        ),
      ),
      textDirection: TextDirection.ltr,
    )..layout();
    final padding = 4 * pixel;
    // Above the frame where there is room, inside its top edge where there is
    // not: a label off the top of the page is a label nobody reads.
    final top = frame.top - label.height - padding * 2 > 0
        ? frame.top - label.height - padding
        : frame.top + padding;
    final chip = Rect.fromLTWH(
      frame.left,
      top,
      label.width + padding * 2,
      label.height + padding,
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(chip, Radius.circular(3 * pixel)),
      Paint()..color = accent,
    );
    label.paint(canvas, Offset(chip.left + padding, chip.top + padding / 2));
    label.dispose();
  }

  /// A dashed rectangle. Flutter's canvas has no dash, and a dashed frame is
  /// what says "this is where it will go", not "this is a red box".
  void _dashRect(
    Canvas canvas,
    Rect rect,
    Paint paint, {
    required double dash,
  }) {
    if (dash <= 0) {
      canvas.drawRect(rect, paint);
      return;
    }
    void along(Offset from, Offset to) {
      final span = to - from;
      final length = span.distance;
      if (length <= 0) return;
      final unit = span / length;
      for (var at = 0.0; at < length; at += dash * 2) {
        canvas.drawLine(
          from + unit * at,
          from + unit * math.min(at + dash, length),
          paint,
        );
      }
    }

    along(rect.topLeft, rect.topRight);
    along(rect.topRight, rect.bottomRight);
    along(rect.bottomRight, rect.bottomLeft);
    along(rect.bottomLeft, rect.topLeft);
  }

  /// The paragraph under the finger: paper where it was lifted from, its own
  /// pixels where it has got to, and a line down or across the page wherever it
  /// has come level with something.
  void _paintCarried(Canvas canvas, DropPlace place, Size sheet, double pixel) {
    final image = page;
    final ink = carried;
    final paper = carriedPaper;
    if (image != null &&
        paper != null &&
        ink != null &&
        ink.width > 0 &&
        ink.height > 0) {
      canvas.drawRect(ink, Paint()..color = paper);
      final landed = ink.shift(place.delta);
      // A shadow, so a paragraph in mid-air reads as held rather than as
      // already placed.
      canvas.drawRect(
        landed,
        Paint()
          ..color = const Color(0x38000000)
          ..maskFilter = MaskFilter.blur(BlurStyle.normal, 3 * pixel),
      );
      canvas.drawImageRect(
        image,
        Rect.fromLTRB(
          ink.left * pageScale,
          ink.top * pageScale,
          ink.right * pageScale,
          ink.bottom * pageScale,
        ),
        landed,
        Paint()..filterQuality = FilterQuality.medium,
      );
    }
    // Outside the frame: a stroke is centred on the line it is given, and the
    // half of it that fell inside was drawn over the paragraph's first letters.
    canvas.drawRect(
      place.frame.inflate(pixel),
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2 * pixel
        ..color = accent,
    );

    final guide = Paint()
      ..strokeWidth = pixel
      ..color = accent;
    final column = place.verticalGuide;
    if (column != null) {
      canvas.drawLine(Offset(column, 0), Offset(column, sheet.height), guide);
    }
    final row = place.horizontalGuide;
    if (row != null) {
      canvas.drawLine(Offset(0, row), Offset(sheet.width, row), guide);
    }
  }

  /// The words a mark is being dragged across, drawn as the mark itself will
  /// be drawn, a highlighter behind the words, a pen on them, so what is
  /// released is what was seen.
  void _paintMarking(
    Canvas canvas,
    List<Rect> regions,
    pdf.TitanPdfMarkupKind? kind,
    Color markColor,
  ) {
    if (regions.isEmpty || kind == null) return;
    for (final region in regions) {
      switch (kind) {
        case pdf.TitanPdfMarkupKind.highlight:
          canvas.drawRect(
            region,
            Paint()..color = markColor.withValues(alpha: 0.4),
          );
        case pdf.TitanPdfMarkupKind.underline:
          canvas.drawRect(
            Rect.fromLTRB(
              region.left,
              region.bottom - 1.2,
              region.right,
              region.bottom,
            ),
            Paint()..color = markColor,
          );
        case pdf.TitanPdfMarkupKind.strikeOut:
          canvas.drawRect(
            Rect.fromLTRB(
              region.left,
              region.center.dy - 0.6,
              region.right,
              region.center.dy + 0.6,
            ),
            Paint()..color = markColor,
          );
        case pdf.TitanPdfMarkupKind.squiggly:
          // A wave along the foot of the line, a third of its height a step.
          final step = math.max(1.5, region.height / 3);
          final wave = Path()..moveTo(region.left, region.bottom);
          var x = region.left;
          var up = true;
          while (x < region.right) {
            x = math.min(x + step, region.right);
            wave.lineTo(x, up ? region.bottom - step : region.bottom);
            up = !up;
          }
          canvas.drawPath(
            wave,
            Paint()
              ..style = PaintingStyle.stroke
              ..strokeWidth = 1.2
              ..color = markColor,
          );
      }
    }
  }

  /// Corner handles, on the frame the paragraph re-wraps into.
  void _paintHandles(Canvas canvas, double pixel) {
    final bounds = resizePreview ?? selectedBounds;
    if (bounds == null) return;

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

    // The middle of each side, where the frame is lengthened that way.
    final side = radius * 1.2;
    for (final middle in [
      Offset(bounds.left, bounds.center.dy),
      Offset(bounds.right, bounds.center.dy),
    ]) {
      canvas.drawCircle(middle, side, fill);
      canvas.drawCircle(middle, side, edge);
    }

    // The keyframe, on the middle of the top: a diamond, the mark a keyframe
    // carries in After Effects and Premiere, for moving the paragraph.
    final grip = moveGrip(bounds);
    final arm = radius * 1.15;
    final diamond = Path()
      ..moveTo(grip.dx, grip.dy - arm)
      ..lineTo(grip.dx + arm, grip.dy)
      ..lineTo(grip.dx, grip.dy + arm)
      ..lineTo(grip.dx - arm, grip.dy)
      ..close();
    canvas.drawPath(diamond, Paint()..color = accent);
    canvas.drawPath(
      diamond,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.5 * pixel
        ..color = Colors.white,
    );
  }

  @override
  bool shouldRepaint(_OverlayPainter old) =>
      old.factor != factor ||
      old.zoom != zoom ||
      old.blocks != blocks ||
      old.showOutlines != showOutlines ||
      old.tool != tool ||
      old.redactions != redactions ||
      old.draft != draft ||
      old.afterglow != afterglow ||
      old.stroke != stroke ||
      old.strokeClosed != strokeClosed ||
      old.marking != marking ||
      old.markColor != markColor ||
      old.strokeWidth != strokeWidth ||
      old.markKind != markKind ||
      old.drop != drop ||
      old.resizeGuide != resizeGuide ||
      old.page != page ||
      old.pageScale != pageScale ||
      old.carried != carried ||
      old.carriedPaper != carriedPaper ||
      old.resizePreview != resizePreview ||
      old.selectedBounds != selectedBounds;
}
