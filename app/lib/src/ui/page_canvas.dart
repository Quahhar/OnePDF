import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../rust/api/pdf_canvas.dart' as pdf;
import '../session.dart';
import 'common.dart';
import 'tools.dart';

/// What a completed gesture produced, in page points.
class PageGesture {
  const PageGesture({this.rect, this.point, this.strokes = const []});

  final Rect? rect;
  final Offset? point;
  final List<List<Offset>> strokes;
}

/// One page: the engine's rasterisation, the objects on it, and the gestures
/// that edit them.
///
/// The page image comes from `renderPdfPagePng`; the outlines come from
/// `pdfCanvasPage`. Coordinates are PDF points with a top-left origin, which is
/// also Flutter's, so the only conversion is a scale factor.
class PageCanvas extends StatefulWidget {
  const PageCanvas({
    super.key,
    required this.session,
    required this.pageIndex,
    required this.tool,
    required this.selection,
    required this.showOutlines,
    required this.onSelectionChanged,
    required this.onGesture,
    required this.onMove,
    required this.onReplaceText,
  });

  final PdfSession session;
  final int pageIndex;
  final Tool tool;
  final Set<int> selection;
  final bool showOutlines;
  final ValueChanged<Set<int>> onSelectionChanged;
  final void Function(Tool tool, PageGesture gesture) onGesture;

  /// A finished drag of the current selection, in page points.
  final void Function(Offset delta) onMove;

  /// Text edited in place on the page.
  final void Function(int elementId, String text) onReplaceText;

  @override
  State<PageCanvas> createState() => _PageCanvasState();
}

class _PageCanvasState extends State<PageCanvas> {
  static const _renderScale = 2.0;

  Rect? _draft;
  Offset? _dragStart;
  Offset? _dragNow;
  bool _movingSelection = false;
  final List<List<Offset>> _strokes = [];
  List<Offset> _polygon = [];

  double _factor = 1;

  pdf.TitanPdfCanvasElement? _editing;
  final _editController = TextEditingController();
  final _editFocus = FocusNode();

  pdf.TitanPdfCanvasPage get _page => widget.session.page(widget.pageIndex);

  @override
  void dispose() {
    _editController.dispose();
    _editFocus.dispose();
    super.dispose();
  }

  /// Open the in-place editor over a text object. Double-tapping text is how
  /// you retype it; the engine replaces the run and reflows nothing else.
  void _editText(TapDownDetails details) {
    if (widget.tool != Tool.select) return;
    final at = _toPoints(details.localPosition);
    final hits = pdf.pdfCanvasHitTest(
      id: widget.session.id,
      pageIndex: widget.pageIndex,
      x: at.dx,
      y: at.dy,
    );
    final element = hits
        .where((hit) => hit.text != null && !hit.locked)
        .firstOrNull;
    if (element == null) return;
    _editController.text = element.text!;
    setState(() => _editing = element);
    _editFocus.requestFocus();
  }

  void _commitEdit() {
    final element = _editing;
    if (element == null) return;
    final text = _editController.text;
    setState(() => _editing = null);
    if (text != element.text) widget.onReplaceText(element.id, text);
  }

  Offset _toPoints(Offset local) => local / _factor;

  void _panStart(DragStartDetails details) {
    final at = _toPoints(details.localPosition);
    _dragStart = at;
    _dragNow = at;
    if (widget.tool == Tool.select) {
      _movingSelection =
          widget.selection.isNotEmpty && _hitSelection(at) != null;
      if (!_movingSelection) _draft = Rect.fromPoints(at, at);
    } else if (widget.tool == Tool.ink) {
      _strokes.add([at]);
    } else if (widget.tool.isDragRectangle) {
      _draft = Rect.fromPoints(at, at);
    }
    setState(() {});
  }

  void _panUpdate(DragUpdateDetails details) {
    final at = _toPoints(details.localPosition);
    setState(() {
      _dragNow = at;
      if (widget.tool == Tool.ink && _strokes.isNotEmpty) {
        _strokes.last.add(at);
      } else if (!_movingSelection && _dragStart != null) {
        _draft = Rect.fromPoints(_dragStart!, at);
      }
    });
  }

  void _panEnd(DragEndDetails details) {
    final start = _dragStart;
    final end = _dragNow;
    final draft = _draft;
    setState(() {
      _draft = null;
      _dragStart = null;
      _dragNow = null;
    });

    if (widget.tool == Tool.ink) {
      if (_strokes.isNotEmpty && _strokes.last.length > 1) {
        widget.onGesture(Tool.ink, PageGesture(strokes: List.of(_strokes)));
      }
      _strokes.clear();
      return;
    }
    if (start == null || end == null) return;

    if (_movingSelection) {
      _movingSelection = false;
      widget.onMove(end - start);
      return;
    }
    if (draft == null) return;
    if (widget.tool == Tool.select) {
      if (draft.width < 2 && draft.height < 2) return;
      final inside = pdf.selectPdfCanvasElements(
        id: widget.session.id,
        pageIndex: widget.pageIndex,
        bounds: _bounds(draft),
        fullyContained: false,
      );
      widget.onSelectionChanged({for (final element in inside) element.id});
      return;
    }
    if (widget.tool.isDragRectangle && (draft.width > 2 || draft.height > 2)) {
      widget.onGesture(widget.tool, PageGesture(rect: draft));
    }
  }

  void _tap(TapUpDetails details) {
    final at = _toPoints(details.localPosition);
    if (widget.tool == Tool.polygon) {
      setState(() => _polygon = [..._polygon, at]);
      return;
    }
    if (widget.tool.isTap) {
      widget.onGesture(widget.tool, PageGesture(point: at));
      return;
    }
    if (widget.tool != Tool.select) return;
    final hits = pdf.pdfCanvasHitTest(
      id: widget.session.id,
      pageIndex: widget.pageIndex,
      x: at.dx,
      y: at.dy,
    );
    if (hits.isEmpty) {
      widget.onSelectionChanged(const {});
    } else {
      widget.onSelectionChanged({hits.first.id});
    }
  }

  pdf.TitanPdfCanvasElement? _hitSelection(Offset at) {
    for (final element in _page.elements) {
      if (!widget.selection.contains(element.id)) continue;
      final bounds = element.bounds;
      final rect = Rect.fromLTWH(
        bounds.left,
        bounds.top,
        bounds.width,
        bounds.height,
      );
      if (rect.inflate(4).contains(at)) return element;
    }
    return null;
  }

  static pdf.TitanPdfCanvasBounds _bounds(Rect rect) =>
      pdf.TitanPdfCanvasBounds(
        left: rect.left,
        top: rect.top,
        width: rect.width,
        height: rect.height,
      );

  void _finishPolygon() {
    if (_polygon.length >= 2) {
      widget.onGesture(Tool.polygon, PageGesture(strokes: [List.of(_polygon)]));
    }
    setState(() => _polygon = []);
  }

  Widget _inlineEditor(pdf.TitanPdfCanvasElement element) {
    final bounds = element.bounds;
    final size = (element.fontSize ?? 12) * _factor;
    return Positioned(
      left: bounds.left * _factor,
      top: bounds.top * _factor,
      width: (bounds.width * _factor).clamp(80, double.infinity),
      height: (bounds.height * _factor).clamp(size * 1.6, double.infinity),
      child: Material(
        color: Theme.of(context).colorScheme.surface,
        elevation: 4,
        child: TextField(
          controller: _editController,
          focusNode: _editFocus,
          maxLines: null,
          expands: true,
          textAlignVertical: TextAlignVertical.top,
          style: TextStyle(fontSize: size),
          decoration: const InputDecoration(
            isDense: true,
            contentPadding: EdgeInsets.all(2),
            border: OutlineInputBorder(),
          ),
          onTapOutside: (_) => _commitEdit(),
          onSubmitted: (_) => _commitEdit(),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final page = _page;
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth;
        _factor = width / page.width;
        final height = page.height * _factor;
        final drawing = widget.tool != Tool.select;

        return Center(
          child: InteractiveViewer(
            maxScale: 8,
            panEnabled: !drawing,
            child: SizedBox(
              width: width,
              height: height,
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTapUp: _tap,
                onDoubleTapDown: _editText,
                onDoubleTap: () {},
                onPanStart: _panStart,
                onPanUpdate: _panUpdate,
                onPanEnd: _panEnd,
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    _PageImage(
                      session: widget.session,
                      pageIndex: widget.pageIndex,
                      scale: _renderScale,
                    ),
                    CustomPaint(
                      painter: _OverlayPainter(
                        page: page,
                        factor: _factor,
                        selection: widget.selection,
                        showOutlines: widget.showOutlines,
                        draft: _draft,
                        strokes: _strokes,
                        polygon: _polygon,
                        accent: Theme.of(context).colorScheme.primary,
                      ),
                    ),
                    if (_editing != null) _inlineEditor(_editing!),
                    if (_polygon.isNotEmpty)
                      Positioned(
                        right: 8,
                        bottom: 8,
                        child: FilledButton.icon(
                          onPressed: _finishPolygon,
                          icon: const Icon(Icons.check),
                          label: Text('Finish (${_polygon.length})'),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

extension _FirstOrNull<T> on Iterable<T> {
  T? get firstOrNull {
    final iterator = this.iterator;
    return iterator.moveNext() ? iterator.current : null;
  }
}

class _PageImage extends StatelessWidget {
  const _PageImage({
    required this.session,
    required this.pageIndex,
    required this.scale,
  });

  final PdfSession session;
  final int pageIndex;
  final double scale;

  @override
  Widget build(BuildContext context) {
    return FutureBuilder<Uint8List>(
      future: session.render(pageIndex, scale),
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          return EmptyState(
            'This page could not be drawn.\n${snapshot.error}',
            icon: Icons.broken_image_outlined,
          );
        }
        if (!snapshot.hasData) {
          return const ColoredBox(
            color: Colors.white,
            child: Center(child: CircularProgressIndicator()),
          );
        }
        return Image.memory(
          snapshot.data!,
          fit: BoxFit.fill,
          gaplessPlayback: true,
        );
      },
    );
  }
}

class _OverlayPainter extends CustomPainter {
  _OverlayPainter({
    required this.page,
    required this.factor,
    required this.selection,
    required this.showOutlines,
    required this.draft,
    required this.strokes,
    required this.polygon,
    required this.accent,
  });

  final pdf.TitanPdfCanvasPage page;
  final double factor;
  final Set<int> selection;
  final bool showOutlines;
  final Rect? draft;
  final List<List<Offset>> strokes;
  final List<Offset> polygon;
  final Color accent;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(factor);

    if (showOutlines) {
      final outline = Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 0.6 / factor
        ..color = accent.withValues(alpha: 0.35);
      for (final element in page.elements) {
        if (selection.contains(element.id)) continue;
        _drawElement(canvas, element, outline);
      }
    }

    final selected = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2 / factor
      ..color = accent;
    final handle = Paint()..color = accent;
    for (final element in page.elements) {
      if (!selection.contains(element.id)) continue;
      _drawElement(canvas, element, selected);
      final bounds = element.bounds;
      for (final corner in [
        Offset(bounds.left, bounds.top),
        Offset(bounds.left + bounds.width, bounds.top),
        Offset(bounds.left, bounds.top + bounds.height),
        Offset(bounds.left + bounds.width, bounds.top + bounds.height),
      ]) {
        canvas.drawCircle(corner, 4 / factor, handle);
      }
    }

    final draftPaint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.5 / factor
      ..color = accent;
    if (draft != null) canvas.drawRect(draft!, draftPaint);

    final inkPaint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2 / factor
      ..strokeCap = StrokeCap.round
      ..color = accent;
    for (final stroke in strokes) {
      if (stroke.length < 2) continue;
      final path = Path()..moveTo(stroke.first.dx, stroke.first.dy);
      for (final point in stroke.skip(1)) {
        path.lineTo(point.dx, point.dy);
      }
      canvas.drawPath(path, inkPaint);
    }

    if (polygon.isNotEmpty) {
      final path = Path()..moveTo(polygon.first.dx, polygon.first.dy);
      for (final point in polygon.skip(1)) {
        path.lineTo(point.dx, point.dy);
      }
      canvas.drawPath(path, inkPaint);
      for (final point in polygon) {
        canvas.drawCircle(point, 3 / factor, handle);
      }
    }
  }

  void _drawElement(
    Canvas canvas,
    pdf.TitanPdfCanvasElement element,
    Paint paint,
  ) {
    // A rotated or sheared placement is not its bounding box: the engine hands
    // back the real corners, and the selection is drawn on those.
    final quad = element.sourceQuad;
    if (quad != null && quad.length >= 3) {
      final path = Path()..moveTo(quad.first.x, quad.first.y);
      for (final point in quad.skip(1)) {
        path.lineTo(point.x, point.y);
      }
      canvas.drawPath(path..close(), paint);
      return;
    }
    final bounds = element.bounds;
    canvas.drawRect(
      Rect.fromLTWH(bounds.left, bounds.top, bounds.width, bounds.height),
      paint,
    );
  }

  @override
  bool shouldRepaint(_OverlayPainter old) =>
      old.page != page ||
      old.factor != factor ||
      old.selection != selection ||
      old.showOutlines != showOutlines ||
      old.draft != draft ||
      old.strokes.length != strokes.length ||
      old.polygon.length != polygon.length;
}
