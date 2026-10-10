import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../rust/api/pdf_canvas.dart' as pdf;
import '../session.dart';
import 'common.dart';
import '../app/i18n.dart';

/// Reading mode: the document and nothing else.
///
/// Pages flow continuously rather than one swipe at a time, because that is
/// how a document is read; no object outlines are drawn over them, no tool is
/// armed, and a tap anywhere puts the chrome away. Editing is a mode you enter
/// deliberately: the reader is what the app opens into, and most sessions
/// never leave it.
///
/// Zoom is per page rather than over the whole list. A transform applied to a
/// scrolling list makes the sides of a zoomed page unreachable; giving each
/// page its own viewer keeps panning honest and leaves the list free to
/// scroll, which is the trade every mobile reader ends up making.
class ReaderView extends StatefulWidget {
  const ReaderView({
    super.key,
    required this.session,
    required this.initialPage,
    required this.onPageChanged,
    this.onTap,
    this.highlight,
    this.highlightCaseSensitive = false,
  });

  final PdfSession session;
  final int initialPage;
  final ValueChanged<int> onPageChanged;

  /// A tap on the page, for the chrome to hide or show itself.
  final VoidCallback? onTap;

  /// A search to mark on the page, from the find panel.
  ///
  /// Drawn over the runs that contain it rather than over the exact
  /// characters: the engine reports a match as an offset into the document's
  /// text and reports geometry per text run, and inventing a sub-run rectangle
  /// from those two would be a guess drawn to three decimal places. The run is
  /// what is actually known, and it is enough to find the line with your eye.
  final String? highlight;

  final bool highlightCaseSensitive;

  @override
  State<ReaderView> createState() => ReaderViewState();
}

class ReaderViewState extends State<ReaderView> {
  static const _renderScale = 2.0;

  /// Page tops in list-space, so the visible page can be derived from one
  /// scroll offset instead of a notification from every page on screen.
  final _offsets = <double>[];

  late final ScrollController _controller = ScrollController(
    initialScrollOffset: 0,
  );

  int _current = 0;
  bool _showPill = false;
  Timer? _pillTimer;
  double _viewportWidth = 0;

  @override
  void initState() {
    super.initState();
    _current = widget.initialPage;
    _controller.addListener(_onScroll);
    // The first frame is what establishes page heights; jumping before it has
    // laid out lands nowhere.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && widget.initialPage > 0) jumpToPage(widget.initialPage);
    });
  }

  @override
  void dispose() {
    _pillTimer?.cancel();
    _controller.dispose();
    super.dispose();
  }

  /// Height of one page at the current viewport width, plus its gap.
  ///
  /// Only pages the session has already read are measured. Everything else is
  /// estimated from the first page, which in all but a handful of documents is
  /// the size of every other page; the estimate is replaced with the real
  /// height the moment the list actually builds that page. Reading the true
  /// geometry of every page up front would mean one blocking bridge call per
  /// page before the first frame, which on a long document is a visible hang
  /// in exchange for a scroll offset nobody has asked for yet.
  double _pageExtent(int index) {
    if (_viewportWidth <= 0) return 1;
    final page = widget.session.cachedPage(index) ?? _reference;
    if (page == null || page.width <= 0) return 1;
    return page.height * (_viewportWidth / page.width) + _gap;
  }

  /// Page one, read once, as the shape every unmeasured page is assumed to be.
  pdf.TitanPdfCanvasPage? get _reference {
    if (_referenceCache != null) return _referenceCache;
    if (widget.session.pageCount == 0) return null;
    return _referenceCache = widget.session.page(0);
  }

  pdf.TitanPdfCanvasPage? _referenceCache;

  static const _gap = 12.0;
  static const _margin = 16.0;

  void _rebuildOffsets(int pageCount) {
    _offsets
      ..clear()
      ..add(0);
    var running = 0.0;
    for (var index = 0; index < pageCount; index++) {
      running += _pageExtent(index);
      _offsets.add(running);
    }
  }

  void jumpToPage(int index) {
    if (index < 0 || index >= _offsets.length - 1) return;
    if (!_controller.hasClients) return;
    _controller.jumpTo(
      _offsets[index].clamp(0, _controller.position.maxScrollExtent),
    );
  }

  void _onScroll() {
    if (_offsets.length < 2) return;
    final offset = _controller.offset + 80;
    var page = 0;
    for (var index = 0; index < _offsets.length - 1; index++) {
      if (offset >= _offsets[index]) page = index;
    }
    _flashPill();
    if (page == _current) return;
    _current = page;
    widget.onPageChanged(page);
    if (mounted) setState(() {});
  }

  /// The page indicator earns its place while you are moving and not
  /// otherwise, so it appears on scroll and fades out a moment after it stops.
  void _flashPill() {
    _pillTimer?.cancel();
    if (!_showPill && mounted) setState(() => _showPill = true);
    _pillTimer = Timer(const Duration(milliseconds: 1200), () {
      if (mounted) setState(() => _showPill = false);
    });
  }

  @override
  Widget build(BuildContext context) {
    final pageCount = widget.session.pageCount;
    final scheme = Theme.of(context).colorScheme;

    return LayoutBuilder(
      builder: (context, constraints) {
        // Pages sit inside a margin, as paper on a desk.
        _viewportWidth = constraints.maxWidth - 2 * _margin;
        _rebuildOffsets(pageCount);

        return ColoredBox(
          // A neutral ground darker than the page, so the sheet reads as paper
          // rather than as the background of the app.
          color: scheme.surfaceContainerLow,
          child: Stack(
            children: [
              // Draggable, so a four-hundred-page document can be crossed with
              // a thumb rather than a hundred flicks.
              Scrollbar(
                controller: _controller,
                interactive: true,
                child: ListView.builder(
                  controller: _controller,
                  padding: const EdgeInsets.fromLTRB(_margin, _margin, _margin, 0),
                  itemCount: pageCount,
                  itemBuilder: (context, index) => _ReaderPage(
                    session: widget.session,
                    pageIndex: index,
                    scale: _renderScale,
                    gap: _gap,
                    highlight: widget.highlight,
                    highlightCaseSensitive: widget.highlightCaseSensitive,
                    onTap: widget.onTap,
                  ),
                ),
              ),
              Positioned(
                right: 16,
                bottom: 16,
                child: IgnorePointer(
                  child: AnimatedOpacity(
                    opacity: _showPill ? 1 : 0,
                    duration: const Duration(milliseconds: 220),
                    child: Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 12,
                        vertical: 6,
                      ),
                      decoration: BoxDecoration(
                        color: scheme.inverseSurface.withValues(alpha: 0.86),
                        borderRadius: BorderRadius.circular(20),
                      ),
                      child: Text(
                        '${_current + 1} / $pageCount',
                        style: TextStyle(
                          color: scheme.onInverseSurface,
                          fontSize: 12,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ),
        );
      },
    );
  }
}

class _ReaderPage extends StatefulWidget {
  const _ReaderPage({
    required this.session,
    required this.pageIndex,
    required this.scale,
    required this.gap,
    this.highlight,
    this.highlightCaseSensitive = false,
    this.onTap,
  });

  final PdfSession session;
  final int pageIndex;

  /// The scale a page is drawn at before anyone zooms.
  final double scale;

  final double gap;
  final String? highlight;
  final bool highlightCaseSensitive;
  final VoidCallback? onTap;

  @override
  State<_ReaderPage> createState() => _ReaderPageState();
}

class _ReaderPageState extends State<_ReaderPage> {
  /// The deepest the page is redrawn at.
  ///
  /// The engine refuses a render past its own pixel ceiling, and an A4 page at
  /// 4× is already eight megapixels. Zooming further still works: the bitmap
  /// is scaled the old way past this point: it simply stops getting sharper.
  static const _maxRenderScale = 4.0;

  /// Below this much change, a redraw costs more than it shows.
  static const _rescaleThreshold = 0.5;

  final _viewer = TransformationController();
  late double _renderScale = widget.scale;

  @override
  void dispose() {
    _viewer.dispose();
    super.dispose();
  }

  /// Redraw the page for the zoom it is now at.
  ///
  /// On interaction end rather than continuously: rendering mid-pinch would
  /// queue a bridge call per frame to throw away, and the scaled bitmap is a
  /// perfectly good preview until the fingers lift.
  void _onInteractionEnd(ScaleEndDetails _) {
    final zoom = _viewer.value.getMaxScaleOnAxis();
    final wanted = (widget.scale * zoom).clamp(widget.scale, _maxRenderScale);
    if ((wanted - _renderScale).abs() < _rescaleThreshold) return;
    setState(() => _renderScale = wanted);
  }

  /// The engine refused the deeper render: its pixel ceiling, most likely.
  /// Fall back to the scale that was working rather than leaving a hole where
  /// the page was.
  void _onRenderFailed() {
    if (!mounted || _renderScale == widget.scale) return;
    setState(() => _renderScale = widget.scale);
  }

  @override
  Widget build(BuildContext context) {
    final page = widget.session.page(widget.pageIndex);
    final aspect = page.width <= 0 ? 0.72 : page.width / page.height;
    final matches = _matches(page);

    return Padding(
      padding: EdgeInsets.only(bottom: widget.gap),
      child: AspectRatio(
        aspectRatio: aspect,
        child: GestureDetector(
          onTap: widget.onTap,
          child: InteractiveViewer(
            maxScale: 6,
            transformationController: _viewer,
            onInteractionEnd: _onInteractionEnd,
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: Colors.white,
                borderRadius: BorderRadius.circular(6),
                boxShadow: [
                  BoxShadow(
                    color: Colors.black.withValues(alpha: 0.12),
                    blurRadius: 10,
                    offset: const Offset(0, 2),
                  ),
                ],
              ),
              child: Stack(
                fit: StackFit.expand,
                children: [
                  _PageBitmap(
                    session: widget.session,
                    pageIndex: widget.pageIndex,
                    scale: _renderScale,
                    onRenderFailed: _onRenderFailed,
                  ),
                  if (matches.isNotEmpty && page.width > 0)
                    LayoutBuilder(
                      builder: (context, constraints) => CustomPaint(
                        painter: _HighlightPainter(
                          runs: matches,
                          // The PDF canvas is top-left origin and so is
                          // Flutter's, so the whole conversion is one factor.
                          factor: constraints.maxWidth / page.width,
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// The text runs on this page that contain the search.
  List<Rect> _matches(pdf.TitanPdfCanvasPage page) {
    final query = widget.highlight;
    if (query == null || query.isEmpty) return const [];
    final sensitive = widget.highlightCaseSensitive;
    final needle = sensitive ? query : query.toLowerCase();
    return [
      for (final element in page.elements)
        // Page content only: a note whose body mentions the word is a comment,
        // not a place on the page where the word is printed.
        if (element.annotationKind == null && element.text != null)
          if ((sensitive ? element.text! : element.text!.toLowerCase())
              .contains(needle))
            Rect.fromLTWH(
              element.bounds.left,
              element.bounds.top,
              element.bounds.width,
              element.bounds.height,
            ),
    ];
  }
}

/// The search marks, drawn in page coordinates and scaled to the widget.
class _HighlightPainter extends CustomPainter {
  const _HighlightPainter({required this.runs, required this.factor});

  final List<Rect> runs;
  final double factor;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.save();
    canvas.scale(factor);
    final fill = Paint()..color = const Color(0x552196F3);
    final edge = Paint()
      ..color = const Color(0xAA1976D2)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1 / factor;
    for (final run in runs) {
      final padded = run.inflate(1);
      canvas.drawRect(padded, fill);
      canvas.drawRect(padded, edge);
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(_HighlightPainter old) =>
      old.factor != factor || !listEquals(old.runs, runs);
}

/// One page, drawn.
///
/// Stateful rather than a `FutureBuilder` so that a failed redraw keeps the
/// picture that was already on screen. Zooming asks for a deeper render, and
/// the deep one is exactly the render the engine may refuse: replacing a page
/// someone is reading with an error message because they pinched is the wrong
/// answer to that.
class _PageBitmap extends StatefulWidget {
  const _PageBitmap({
    required this.session,
    required this.pageIndex,
    required this.scale,
    this.onRenderFailed,
  });

  final PdfSession session;
  final int pageIndex;
  final double scale;
  final VoidCallback? onRenderFailed;

  @override
  State<_PageBitmap> createState() => _PageBitmapState();
}

class _PageBitmapState extends State<_PageBitmap> {
  Uint8List? _image;
  Object? _error;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(_PageBitmap old) {
    super.didUpdateWidget(old);
    // Unconditionally: a render is cached against the document's revision, so
    // asking again after an edit is what redraws it and asking again after
    // anything else is a map lookup.
    _load();
  }

  Future<void> _load() async {
    final scale = widget.scale;
    try {
      final png = await widget.session.render(widget.pageIndex, scale);
      if (!mounted || widget.scale != scale) return;
      setState(() {
        _image = png;
        _error = null;
      });
    } catch (error) {
      if (!mounted || widget.scale != scale) return;
      setState(() => _error = error);
      widget.onRenderFailed?.call();
    }
  }

  @override
  Widget build(BuildContext context) {
    final image = _image;
    if (image != null) {
      return Image.memory(image, fit: BoxFit.fill, gaplessPlayback: true);
    }
    if (_error != null) {
      return EmptyState(
        t('Page not drawn'),
        icon: Icons.broken_image_outlined,
      );
    }
    return const Center(
      child: SizedBox(
        width: 22,
        height: 22,
        child: CircularProgressIndicator(strokeWidth: 2),
      ),
    );
  }
}
