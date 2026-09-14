import 'package:flutter/material.dart';

/// What a touch on the page does.
///
/// The app is text editing and nothing else for now. [select] reaches the text
/// already on the page — tap a paragraph to select it, tap again to retype it,
/// drag it to move it. [text] adds a new paragraph inside a box you draw.
///
/// Every other tool the editor used to arm — markup, notes, drawing, shapes,
/// stamps, images, links, redaction — is listed in `REMOVED_FEATURES.md` with
/// the engine call still behind it. The engine kept all of them; the page put
/// them in front of a text editor that could not yet edit text.
enum Tool {
  select('Select', Icons.near_me_outlined),
  text('Add text', Icons.text_fields);

  const Tool(this.label, this.icon);

  final String label;
  final IconData icon;

  /// Needs a dragged rectangle to say where it goes.
  bool get isDragRectangle => this == Tool.text;
}
