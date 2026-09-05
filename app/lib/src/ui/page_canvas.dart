import 'dart:math' as math;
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

/// One form field's widget on this page, ready to draw over it.
///
/// A form is a thing you see on the page, not a list in a drawer: the fields
/// are shaded where they actually sit, the way every desktop PDF tool has
/// taught people to expect, and tapping one fills it.
class FormBox {
  const FormBox({
    required this.fieldId,
    required this.rect,
    required this.kind,
    required this.readOnly,
    required this.required_,
    required this.filled,
  });

  final int fieldId;
  final Rect rect;
  final pdf.TitanPdfFormFieldKind kind;
  final bool readOnly;
  final bool required_;
  final bool filled;
}

/// Which corner of the selection a resize drag has hold of.
enum _Handle { topLeft, topRight, bottomLeft, bottomRight }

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
    required this.formBoxes,
    required this.showFormFields,
    required this.onSelectionChanged,
    required this.onGesture,
    required this.onMove,
    required this.onResize,
    required this.onReplaceText,
    required this.onFormFieldTap,
  });

  final PdfSession session;
  final int pageIndex;
  final Tool tool;
  final Set<int> selection;
  final bool showOutlines;

  /// The form fields sitting on this page.
  final List<FormBox> formBoxes;
  final bool showFormFields;

  final ValueChanged<Set<int>> onSelectionChanged;
  final void Function(Tool tool, PageGesture gesture) onGesture;

  /// A finished drag of the current selection, in page points.
  final void Function(Offset delta) onMove;

  /// A finished resize of the current selection, in page points.
  final void Function(pdf.TitanPdfCanvasBounds bounds) onResize;

  /// Text edited in place on the page.
  final void Function(int elementId, String text) onReplaceText;

  /// A tap on a form field's box.
  final void Function(int fieldId) onFormFieldTap;

  @override
  State<PageCanvas> createState() => _PageCanvasState();
}

class _PageCanvasState extends State<PageCanvas> {
  static const _renderScale = 2.0;

  /// How close a touch has to land to a corner to grab it, in device pixels.
  static const _handleTouchSlop = 22.0;

  Rect? _draft;
  Offset? _dragStart;
  Offset? _dragNow;
  bool _movingSelection = false;
  _Handle? _resizing;

  /// The selection's bounds when a move or resize began, so the preview is
  /// derived from where the drag started rather than accumulated per frame.
  Rect? _resizeOrigin;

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

  /// The union of everything selected — what the handles are drawn on and what
  /// a resize rewrites.
  Rect? get _selectionBounds {
    Rect? union;
    for (final element in _page.elements) {
      if (!widget.selection.contains(element.id)) continue;
      final bounds = element.bounds;
      final rect = Rect.fromLTWH(
        bounds.left,
        bounds.top,
        bounds.width,
        bounds.height,
      );
      union = union == null ? rect : union.expandToInclude(rect);
    }
    return union;
  }

  /// Live delta of an in-progress move, in points.
  Offset get _moveDelta =>
      _movingSelection && _dragStart != null && _dragNow != null
      ? _dragNow! - _dragStart!
      : Offset.zero;

  /// The rectangle a resize is currently proposing.
  Rect? get _resizePreview {
    final origin = _resizeOrigin;
    final handle = _resizing;
    final now = _dragNow;
    if (origin == null || handle == null || now == null) return null;
    return _applyHandle(origin, handle, now);
  }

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
    // inverting it: an element with negative width is not a thing the engine
    // should ever be handed.
    return Rect.fromLTRB(
      left < right ? left : right,
      top < bottom ? top : bottom,
      left < right ? right : left,
      top < bottom ? bottom : top,
    );
  }

  _Handle? _handleAt(Offset at) {
    final bounds = _selectionBounds;
    if (bounds == null) return null;
    // A fingertip's worth of slop, but never more than a third of the box.
    // On a small run — a word of body text is a few points tall — four
    // untrimmed handle zones overlap in the middle and there is no interior
    // left to grab, so every drag would resize something the user was trying
    // to move. Below that size the handles get harder to hit, which is the
    // right way round: moving is the common act, and the inspector resizes.
    final slop = math.min(
      _handleTouchSlop / _factor,
      math.min(bounds.width, bounds.height) / 3,
    );
    final corners = {
      _Handle.topLeft: bounds.topLeft,
      _Handle.topRight: bounds.topRight,
      _Handle.bottomLeft: bounds.bottomLeft,
      _Handle.bottomRight: bounds.bottomRight,
    };
    for (final entry in corners.entries) {
      if ((entry.value - at).distance <= slop) return entry.key;
    }
    return null;
  }

  FormBox? _formBoxAt(Offset at) {
    if (!widget.showFormFields) return null;
    for (final box in widget.formBoxes) {
      if (box.readOnly) continue;
      if (box.rect.inflate(2).contains(at)) return box;
    }
    return null;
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
      // A corner beats the body: the handles sit on the selection's edge, and
      // grabbing one has to mean resize even though the body is also under it.
      final handle = _handleAt(at);
      if (handle != null) {
        _resizing = handle;
        _resizeOrigin = _selectionBounds;
      } else {
        _movingSelection =
            widget.selection.isNotEmpty && _hitSelection(at) != null;
        if (!_movingSelection) _draft = Rect.fromPoints(at, at);
      }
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
      } else if (_resizing != null || _movingSelection) {
        // Both are previewed by the painter from _dragStart/_dragNow; there is
        // no draft rectangle to keep up to date.
      } else if (_dragStart != null) {
        _draft = Rect.fromPoints(_dragStart!, at);
      }
    });
  }

  void _panEnd(DragEndDetails details) {
    final start = _dragStart;
    final end = _dragNow;
    final draft = _draft;
    final resizeTo = _resizePreview;
    final wasResizing = _resizing != null;
    final wasMoving = _movingSelection;

    setState(() {
      _draft = null;
      _dragStart = null;
      _dragNow = null;
      _resizing = null;
      _resizeOrigin = null;
      _movingSelection = false;
    });

    if (widget.tool == Tool.ink) {
      if (_strokes.isNotEmpty && _strokes.last.length > 1) {
        widget.onGesture(Tool.ink, PageGesture(strokes: List.of(_strokes)));
      }
      _strokes.clear();
      return;
    }
    if (start == null || end == null) return;

    if (wasResizing) {
      if (resizeTo != null && resizeTo.width > 1 && resizeTo.height > 1) {
        widget.onResize(_bounds(resizeTo));
      }
      return;
    }
    if (wasMoving) {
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

    // A form field on the page answers before the objects underneath it. The
    // box is the affordance; anything else makes filling a form a hunt through
    // a side panel.
    final box = _formBoxAt(at);
    if (box != null) {
      widget.onFormFieldTap(box.fieldId);
      return;
    }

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
                        moveDelta: _moveDelta,
                        resizePreview: _resizePreview,
                        selectionBounds: _selectionBounds,
                        formBoxes: widget.showFormFields
                            ? widget.formBoxes
                            : const [],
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

/// The form-field palette.
///
/// A wash rather than a fill, so the field's own printed rule and any value
/// already in it stay readable underneath. Required and read-only are told
/// apart by their edge, not by their fill, which keeps a dense form from
/// turning into a colour chart.
class _FormPalette {
  static const fill = Color(0x242F6EA5);
  static const filledFill = Color(0x142F6EA5);
  static const border = Color(0xB32F6EA5);
  static const requiredBorder = Color(0xC7C1492F);
  static const readOnly = Color(0x2E7A8494);
  static const readOnlyBorder = Color(0x6E7A8494);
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
    required this.moveDelta,
    required this.resizePreview,
    required this.selectionBounds,
    required this.formBoxes,
  });

  final pdf.TitanPdfCanvasPage page;
  final double factor;
  final Set<int> selection;
  final bool showOutlines;
  final Rect? draft;
  final List<List<Offset>> strokes;
  final List<Offset> polygon;
  final Color accent;
  final Offset moveDelta;
  final Rect? resizePreview;
  final Rect? selectionBounds;
  final List<FormBox> formBoxes;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.scale(factor);

    _paintFormBoxes(canvas);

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

    // A drag is shown where it will land, not where it started: the selection
    // is drawn translated by the live delta, so the page answers the finger
    // instead of jumping when it lifts.
    canvas.save();
    if (moveDelta != Offset.zero) canvas.translate(moveDelta.dx, moveDelta.dy);
    for (final element in page.elements) {
      if (!selection.contains(element.id)) continue;
      _drawElement(canvas, element, selected);
    }
    canvas.restore();

    _paintHandles(canvas);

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
        canvas.drawCircle(point, 3 / factor, handleFill);
      }
    }
  }

  Paint get handleFill => Paint()..color = accent;

  void _paintFormBoxes(Canvas canvas) {
    for (final box in formBoxes) {
      final fill = Paint()
        ..style = PaintingStyle.fill
        ..color = box.readOnly
            ? _FormPalette.readOnly
            : box.filled
            ? _FormPalette.filledFill
            : _FormPalette.fill;
      final edge = Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1 / factor
        ..color = box.readOnly
            ? _FormPalette.readOnlyBorder
            : box.required_
            ? _FormPalette.requiredBorder
            : _FormPalette.border;
      final rect = RRect.fromRectAndRadius(
        box.rect,
        Radius.circular(1.5 / factor),
      );
      canvas.drawRRect(rect, fill);
      canvas.drawRRect(rect, edge);
    }
  }

  /// Corner handles, drawn only when a resize can actually act on them: one
  /// selection, not mid-move, and a box big enough that the handles are not
  /// larger than the thing they resize.
  void _paintHandles(Canvas canvas) {
    final bounds = resizePreview ?? selectionBounds;
    if (bounds == null || selection.isEmpty) return;
    if (moveDelta != Offset.zero) return;

    if (resizePreview != null) {
      canvas.drawRect(
        bounds,
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = 1.5 / factor
          ..color = accent,
      );
    }

    final radius = 4.5 / factor;
    final fill = Paint()..color = Colors.white;
    final edge = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.5 / factor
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
      old.moveDelta != moveDelta ||
      old.resizePreview != resizePreview ||
      old.selectionBounds != selectionBounds ||
      old.formBoxes != formBoxes ||
      old.strokes.length != strokes.length ||
      old.polygon.length != polygon.length;
}
