import 'package:flutter/material.dart';

/// What a drag on the page does.
///
/// Every tool but [select] draws a rectangle or a stroke and hands it to one
/// engine call; none of them carries PDF knowledge of its own.
enum Tool {
  select('Select', Icons.near_me_outlined),
  text('Text', Icons.title),
  textBox('Text box', Icons.crop_square_outlined),
  ink('Draw', Icons.gesture),
  highlight('Highlight', Icons.highlight),
  underline('Underline', Icons.format_underlined),
  strikeOut('Strike out', Icons.format_strikethrough),
  squiggly('Squiggly', Icons.waves),
  note('Note', Icons.sticky_note_2_outlined),
  rectangle('Rectangle', Icons.rectangle_outlined),
  ellipse('Ellipse', Icons.circle_outlined),
  line('Line', Icons.horizontal_rule),
  arrow('Arrow', Icons.arrow_right_alt),
  polygon('Polygon', Icons.polyline_outlined),
  stamp('Stamp', Icons.approval_outlined),
  image('Image', Icons.image_outlined),
  link('Link', Icons.link),
  redact('Redact', Icons.block_flipped);

  const Tool(this.label, this.icon);

  final String label;
  final IconData icon;

  /// Tools that need a dragged rectangle rather than a tap or a free stroke.
  bool get isDragRectangle => const {
    Tool.text,
    Tool.textBox,
    Tool.highlight,
    Tool.underline,
    Tool.strikeOut,
    Tool.squiggly,
    Tool.rectangle,
    Tool.ellipse,
    Tool.line,
    Tool.arrow,
    Tool.stamp,
    Tool.image,
    Tool.link,
    Tool.redact,
  }.contains(this);

  bool get isFreehand => this == Tool.ink || this == Tool.polygon;

  bool get isTap => this == Tool.note;
}

/// The families the tool rail is divided into.
///
/// Named for what someone is trying to do rather than for what the objects
/// are: "comment" is a task, "annotation" is an implementation detail.
enum ToolGroup {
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
  insert('Insert', Icons.add_box_outlined, [
    Tool.text,
    Tool.image,
    Tool.link,
    Tool.stamp,
  ]),
  protect('Protect', Icons.shield_outlined, [Tool.redact]);

  const ToolGroup(this.label, this.icon, this.tools);

  final String label;
  final IconData icon;
  final List<Tool> tools;
}
