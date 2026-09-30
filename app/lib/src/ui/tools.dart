import 'package:flutter/material.dart';

import '../rust/api/pdf_canvas.dart' as pdf;

/// A drag across the page, in page points: where the finger went down and
/// where it came up.
///
/// Both ends are kept rather than only the rectangle between them. A rectangle
/// has no direction, its corners are sorted, and a line or an arrow *is* a
/// direction: one drawn up and to the left must keep its head at the end the
/// finger finished on. Handing every tool a normalised box is what made every
/// arrow this app drew point south-east.
@immutable
class DragBox {
  const DragBox({required this.from, required this.to});

  final Offset from;
  final Offset to;

  /// The two ends sorted into a rectangle, for the tools that fill one.
  Rect get rect => Rect.fromPoints(from, to);

  /// How far the finger actually travelled.
  ///
  /// A line drawn dead flat has no height, so the "is this big enough to mean
  /// anything" test a box tool uses would throw it away. This is what a line
  /// is measured by instead.
  double get length => (to - from).distance;

  pdf.TitanPdfCanvasBounds get bounds => pdf.TitanPdfCanvasBounds(
    left: rect.left,
    top: rect.top,
    width: rect.width,
    height: rect.height,
  );

  pdf.TitanPdfCanvasPoint get start =>
      pdf.TitanPdfCanvasPoint(x: from.dx, y: from.dy);

  pdf.TitanPdfCanvasPoint get end =>
      pdf.TitanPdfCanvasPoint(x: to.dx, y: to.dy);

  @override
  bool operator ==(Object other) =>
      other is DragBox && other.from == from && other.to == to;

  @override
  int get hashCode => Object.hash(from, to);
}

/// The size new text is drawn at, from the height of the box it was drawn in.
///
/// A box dragged tall gets big letters and a shallow one gets small letters,
/// which is the only thing the drag can be saying: the engine draws a line of
/// new text at its own natural width, so the box's *width* says nothing about
/// its size. Clamped at both ends: a flick of the finger should not produce
/// type too small to see or a single letter filling the page.
///
/// The browser keeps the same rule in `OnePDFWeb/web/src/app/tools.ts`.
double newTextSize(double boxHeight) =>
    boxHeight.isFinite ? boxHeight.clamp(6.0, 96.0) : 12.0;

/// How a tool is used on the page.
///
/// Every tool names one of these, and [PageCanvas] dispatches on it rather
/// than on the tool itself. That is deliberate: a tool added without a gesture
/// does not compile, and a tool added with one is reachable the moment it
/// exists. Eighteen working features were unreachable before because arming
/// them was written out by hand, one `if` at a time.
enum ToolGesture {
  /// Reach what is already on the page: tap to retype, drag to move.
  select,

  /// Drag a rectangle, and the tool fills it.
  rectangle,

  /// Drag from one point to another, and the tool draws between them the way
  /// round the finger went. A line and an arrow are not boxes: a box sorts its
  /// corners, and which corner the finger finished on is exactly what these
  /// two need to know.
  segment,

  /// Tap once, and the tool goes there.
  tap,

  /// Drag across words, following the lines of print.
  markup,

  /// Draw with the finger, keeping every point.
  freehand,
}

/// What a touch on the page does.
///
/// No tool here carries PDF knowledge: each names a gesture and an engine call
/// that [_EditorScreenState] makes for it.
enum Tool {
  select('Select', Icons.near_me_outlined, ToolGesture.select),
  text('Add text', Icons.text_fields, ToolGesture.rectangle),
  textBox('Text box', Icons.crop_square_outlined, ToolGesture.rectangle),
  highlight('Highlight', Icons.format_color_fill, ToolGesture.markup),
  underline('Underline', Icons.format_underlined, ToolGesture.markup),
  strikeOut('Strike out', Icons.format_strikethrough, ToolGesture.markup),
  squiggly('Squiggly', Icons.gesture, ToolGesture.markup),
  note('Note', Icons.sticky_note_2_outlined, ToolGesture.tap),
  ink('Freehand', Icons.draw_outlined, ToolGesture.freehand),
  rectangle('Rectangle', Icons.rectangle_outlined, ToolGesture.rectangle),
  ellipse('Ellipse', Icons.circle_outlined, ToolGesture.rectangle),
  line('Line', Icons.horizontal_rule, ToolGesture.segment),
  arrow('Arrow', Icons.arrow_right_alt, ToolGesture.segment),
  polygon('Polygon', Icons.polyline_outlined, ToolGesture.freehand),
  stamp('Stamp', Icons.approval_outlined, ToolGesture.rectangle),
  image('Image', Icons.image_outlined, ToolGesture.rectangle),
  link('Link', Icons.link, ToolGesture.rectangle),
  redact('Redact', Icons.block_flipped, ToolGesture.rectangle);

  const Tool(this.label, this.icon, this.gesture);

  final String label;
  final IconData icon;
  final ToolGesture gesture;

  /// Needs a drag across the page to say where it goes: a box for most
  /// tools, a direction for a line or an arrow.
  bool get isDragged =>
      gesture == ToolGesture.rectangle || gesture == ToolGesture.segment;

  /// The drag is a direction rather than a box, so which way round the finger
  /// went is part of the mark.
  bool get isSegment => gesture == ToolGesture.segment;

  /// Draws a box whose contents are chosen after it is drawn: a picture, a
  /// link, some typing. There is nothing to show inside the frame while it is
  /// being dragged, so the frame has to say what is going in it.
  bool get isPlaceholder => switch (this) {
    Tool.text || Tool.textBox || Tool.stamp || Tool.image || Tool.link => true,
    _ => false,
  };

  /// Drawn over words by dragging across them, and which mark it makes.
  pdf.TitanPdfMarkupKind? get markup => switch (this) {
    Tool.highlight => pdf.TitanPdfMarkupKind.highlight,
    Tool.underline => pdf.TitanPdfMarkupKind.underline,
    Tool.strikeOut => pdf.TitanPdfMarkupKind.strikeOut,
    Tool.squiggly => pdf.TitanPdfMarkupKind.squiggly,
    _ => null,
  };

  /// The shape a dragged box becomes, when it becomes one.
  pdf.TitanPdfShapeKind? get shape => switch (this) {
    Tool.rectangle => pdf.TitanPdfShapeKind.rectangle,
    Tool.ellipse => pdf.TitanPdfShapeKind.ellipse,
    Tool.line => pdf.TitanPdfShapeKind.line,
    Tool.arrow => pdf.TitanPdfShapeKind.arrow,
    _ => null,
  };

  /// What this tool draws in until someone chooses otherwise.
  ///
  /// A highlighter is yellow and a pen is red because that is what those
  /// objects are; a shape follows no such convention, so it keeps whatever
  /// colour the last one was drawn in. Arming a tool seeds the colour row from
  /// this, and the row then overrides it. The two used to disagree outright:
  /// the row offered twelve colours and highlighting ignored every one of
  /// them, always writing the same yellow.
  Color? get defaultColor => switch (this) {
    Tool.highlight => const Color(0xFFFFEB3B),
    Tool.underline ||
    Tool.strikeOut ||
    Tool.squiggly => const Color(0xFFF44336),
    _ => null,
  };

  /// How solid this tool's mark is. A highlighter has to let the words it
  /// covers through; everything else is drawn as it is chosen.
  double get markOpacity => this == Tool.highlight ? 0.4 : 1;
}

/// The families the tool row is divided into.
///
/// Named for what someone is trying to do rather than for what the objects
/// are: "comment" is a task, "annotation" is an implementation detail.
///
/// Every tool must appear in exactly one group. [ToolGroup.check] proves it,
/// and a test calls it: a tool left out of every group would be armed by
/// nothing, which is the failure this whole file exists to prevent.
enum ToolGroup {
  edit('Edit', Icons.near_me_outlined, [Tool.select, Tool.text]),
  comment('Comment', Icons.comment_outlined, [
    Tool.highlight,
    Tool.underline,
    Tool.strikeOut,
    Tool.squiggly,
    Tool.note,
    Tool.textBox,
  ]),
  draw('Draw', Icons.gesture, [
    Tool.ink,
    Tool.rectangle,
    Tool.ellipse,
    Tool.line,
    Tool.arrow,
    Tool.polygon,
  ]),
  insert('Insert', Icons.add_box_outlined, [Tool.image, Tool.link, Tool.stamp]),
  protect('Protect', Icons.shield_outlined, [Tool.redact]);

  const ToolGroup(this.label, this.icon, this.tools);

  final String label;
  final IconData icon;
  final List<Tool> tools;

  /// Tools named by no group, and tools named by more than one.
  ///
  /// Returns empty when the grouping is sound. Exposed rather than asserted so
  /// a test can name exactly what is wrong.
  static ({List<Tool> missing, List<Tool> duplicated}) check() {
    final counts = <Tool, int>{for (final tool in Tool.values) tool: 0};
    for (final group in ToolGroup.values) {
      for (final tool in group.tools) {
        counts[tool] = (counts[tool] ?? 0) + 1;
      }
    }
    return (
      missing: [
        for (final entry in counts.entries)
          if (entry.value == 0) entry.key,
      ],
      duplicated: [
        for (final entry in counts.entries)
          if (entry.value > 1) entry.key,
      ],
    );
  }
}
