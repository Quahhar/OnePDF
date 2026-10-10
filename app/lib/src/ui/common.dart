import 'package:flutter/material.dart';

import '../rust/api/pdf_canvas.dart' as pdf;
import '../app/i18n.dart';

/// Small shared pieces. Nothing here knows what a PDF is.

Color toColor(pdf.TitanPdfCanvasColor color, [double opacity = 1]) =>
    Color.fromRGBO(
      (color.red * 255).round(),
      (color.green * 255).round(),
      (color.blue * 255).round(),
      opacity,
    );

pdf.TitanPdfCanvasColor fromColor(Color color) => pdf.TitanPdfCanvasColor(
  red: (color.r * 255).round() / 255,
  green: (color.g * 255).round() / 255,
  blue: (color.b * 255).round() / 255,
);

/// The dozen colours the row under the page offers without being asked.
///
/// A shortlist, not the whole set: it is one row on a phone. Everything else
/// is a tap away in [showColorPicker], which is built from the same hues at
/// every shade rather than from a second hand-written list, so "more colours"
/// cannot drift out of step with this one.
const kPalette = <Color>[
  Color(0xFFFFEB3B),
  Color(0xFFFF9800),
  Color(0xFFF44336),
  Color(0xFFE91E63),
  Color(0xFF9C27B0),
  Color(0xFF3F51B5),
  Color(0xFF2196F3),
  Color(0xFF009688),
  Color(0xFF4CAF50),
  Color(0xFF000000),
  Color(0xFF757575),
  Color(0xFFFFFFFF),
];

/// Every hue the picker offers, each at five shades, plus a row of greys.
///
/// Generated from the Material swatches rather than written out: a palette
/// typed by hand is a palette with gaps in it, and the complaint that started
/// this was that there were not enough colours to choose from.
List<List<Color>> colorShelf() => [
  for (final hue in const <MaterialColor>[
    Colors.red,
    Colors.pink,
    Colors.purple,
    Colors.deepPurple,
    Colors.indigo,
    Colors.blue,
    Colors.lightBlue,
    Colors.cyan,
    Colors.teal,
    Colors.green,
    Colors.lightGreen,
    Colors.lime,
    Colors.yellow,
    Colors.amber,
    Colors.orange,
    Colors.deepOrange,
    Colors.brown,
    Colors.blueGrey,
  ])
    [
      for (final shade in const [100, 300, 500, 700, 900]) hue[shade]!,
    ],
  const [
    Color(0xFFFFFFFF),
    Color(0xFFE0E0E0),
    Color(0xFF9E9E9E),
    Color(0xFF616161),
    Color(0xFF000000),
  ],
];

/// The whole shelf, as one sheet.
///
/// Returns the colour chosen, or null when the sheet is dismissed, which
/// leaves whatever was already chosen alone.
Future<Color?> showColorPicker(BuildContext context, Color selected) {
  return showModalBottomSheet<Color>(
    context: context,
    showDragHandle: true,
    builder: (context) {
      final scheme = Theme.of(context).colorScheme;
      return SafeArea(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: Text(t('Colour')),
            ),
            Flexible(
              child: SingleChildScrollView(
                padding: const EdgeInsets.fromLTRB(12, 0, 12, 16),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    for (final row in colorShelf())
                      Row(
                        children: [
                          for (final color in row)
                            Expanded(
                              child: Semantics(
                                label: _colorName(color),
                                selected:
                                    color.toARGB32() == selected.toARGB32(),
                                child: GestureDetector(
                                  onTap: () => Navigator.pop(context, color),
                                  child: Container(
                                    height: 40,
                                    margin: const EdgeInsets.all(3),
                                    decoration: BoxDecoration(
                                      color: color,
                                      borderRadius: BorderRadius.circular(6),
                                      border: Border.all(
                                        color:
                                            color.toARGB32() ==
                                                selected.toARGB32()
                                            ? scheme.primary
                                            : Theme.of(context).dividerColor,
                                        width:
                                            color.toARGB32() ==
                                                selected.toARGB32()
                                            ? 3
                                            : 1,
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                            ),
                        ],
                      ),
                  ],
                ),
              ),
            ),
          ],
        ),
      );
    },
  );
}

/// A colour as a screen reader should say it: the hex, which is the only name
/// that is true of every colour in the shelf.
String _colorName(Color color) =>
    '#${color.toARGB32().toRadixString(16).padLeft(8, "0").substring(2).toUpperCase()}';

/// The colours a mark can be drawn in: the shortlist, then the rest.
///
/// A colour chosen from the sheet that is not on the shortlist is shown at the
/// front of the row, so what is armed is always visible: a selection the row
/// cannot show is a control that looks like it did nothing.
class ColorRow extends StatelessWidget {
  const ColorRow({super.key, required this.selected, required this.onChanged});

  final Color selected;
  final ValueChanged<Color> onChanged;

  @override
  Widget build(BuildContext context) {
    final palette = <Color>[
      if (!kPalette.any((color) => color.toARGB32() == selected.toARGB32()))
        selected,
      ...kPalette,
    ];
    return SizedBox(
      height: 44,
      child: ListView.separated(
        scrollDirection: Axis.horizontal,
        // One past the palette: the last entry opens the rest of the shelf.
        itemCount: palette.length + 1,
        separatorBuilder: (_, _) => const SizedBox(width: 8),
        itemBuilder: (context, index) {
          if (index == palette.length) {
            return _MoreColors(selected: selected, onChanged: onChanged);
          }
          final color = palette[index];
          final isSelected = color.toARGB32() == selected.toARGB32();
          return Semantics(
            label: _colorName(color),
            selected: isSelected,
            child: GestureDetector(
              onTap: () => onChanged(color),
              child: Container(
                width: 36,
                decoration: BoxDecoration(
                  color: color,
                  shape: BoxShape.circle,
                  border: Border.all(
                    color: isSelected
                        ? Theme.of(context).colorScheme.primary
                        : Theme.of(context).dividerColor,
                    width: isSelected ? 3 : 1,
                  ),
                ),
              ),
            ),
          );
        },
      ),
    );
  }
}

class _MoreColors extends StatelessWidget {
  const _MoreColors({required this.selected, required this.onChanged});

  final Color selected;
  final ValueChanged<Color> onChanged;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: t('More colours'),
      child: InkResponse(
        onTap: () async {
          final chosen = await showColorPicker(context, selected);
          if (chosen != null) onChanged(chosen);
        },
        child: Container(
          width: 36,
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            border: Border.all(color: Theme.of(context).dividerColor),
          ),
          child: const Icon(Icons.palette_outlined, size: 20),
        ),
      ),
    );
  }
}

class SectionHeader extends StatelessWidget {
  const SectionHeader(this.title, {super.key, this.trailing});

  final String title;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 20, 16, 8),
      child: Row(
        children: [
          Expanded(
            child: Text(
              title.toUpperCase(),
              style: Theme.of(context).textTheme.labelSmall?.copyWith(
                letterSpacing: 1.1,
                color: Theme.of(context).colorScheme.primary,
              ),
            ),
          ),
          ?trailing,
        ],
      ),
    );
  }
}

class EmptyState extends StatelessWidget {
  const EmptyState(this.message, {super.key, this.icon = Icons.inbox_outlined});

  final String message;
  final IconData icon;

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(32),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 48, color: Theme.of(context).disabledColor),
            const SizedBox(height: 12),
            Text(
              message,
              textAlign: TextAlign.center,
              style: Theme.of(context).textTheme.bodyMedium,
            ),
          ],
        ),
      ),
    );
  }
}

/// Run an engine call, and put whatever it refuses in front of the user.
///
/// The engine refuses rather than approximating: a refusal is information,
/// not a crash, so it is shown rather than swallowed.
Future<T?> guard<T>(
  BuildContext context,
  Future<T> Function() action, {
  String? success,
}) async {
  final messenger = ScaffoldMessenger.of(context);
  // Captured before the await: the context may be gone by the time this fails.
  final errorColor = Theme.of(context).colorScheme.error;
  try {
    final value = await action();
    if (success != null) {
      messenger.showSnackBar(SnackBar(content: Text(success)));
    }
    return value;
  } catch (error) {
    messenger.showSnackBar(
      SnackBar(
        content: Text('$error'),
        backgroundColor: errorColor,
        duration: const Duration(seconds: 6),
      ),
    );
    return null;
  }
}

/// The synchronous form: most canvas calls are `frb(sync)` and return directly.
T? guardSync<T>(BuildContext context, T Function() action, {String? success}) {
  final messenger = ScaffoldMessenger.of(context);
  try {
    final value = action();
    if (success != null) {
      messenger.showSnackBar(SnackBar(content: Text(success)));
    }
    return value;
  } catch (error) {
    messenger.showSnackBar(
      SnackBar(
        content: Text('$error'),
        backgroundColor: Theme.of(context).colorScheme.error,
        duration: const Duration(seconds: 6),
      ),
    );
    return null;
  }
}

Future<String?> promptText(
  BuildContext context, {
  required String title,
  String initial = '',
  String? hint,
  bool multiline = false,
  TextInputType? keyboardType,

  /// Hide what is typed. For passwords, which must not be left on screen
  /// where anyone standing behind the phone can read them.
  bool obscure = false,
}) {
  final controller = TextEditingController(text: initial);
  return showDialog<String>(
    context: context,
    builder: (context) => AlertDialog(
      title: Text(title),
      content: TextField(
        controller: controller,
        autofocus: true,
        maxLines: multiline && !obscure ? 5 : 1,
        obscureText: obscure,
        keyboardType: keyboardType,
        decoration: InputDecoration(hintText: hint),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(t('Cancel')),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(context, controller.text),
          child: Text(t('OK')),
        ),
      ],
    ),
  );
}

Future<bool> confirm(
  BuildContext context, {
  required String title,
  String message = '',
  String confirmLabel = 'OK',
  bool destructive = false,
}) async {
  final result = await showDialog<bool>(
    context: context,
    builder: (context) => AlertDialog(
      title: Text(title),
      content: message.isEmpty ? null : Text(message),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: Text(t('Cancel')),
        ),
        FilledButton(
          style: destructive
              ? FilledButton.styleFrom(
                  backgroundColor: Theme.of(context).colorScheme.error,
                )
              : null,
          onPressed: () => Navigator.pop(context, true),
          child: Text(confirmLabel),
        ),
      ],
    ),
  );
  return result ?? false;
}

String formatBytes(BigInt bytes) {
  final value = bytes.toDouble();
  if (value < 1024) return '$bytes B';
  if (value < 1024 * 1024) return '${(value / 1024).toStringAsFixed(1)} KB';
  return '${(value / (1024 * 1024)).toStringAsFixed(2)} MB';
}

/// The same, for the sizes that come from the host rather than the engine.
String formatByteCount(int bytes) => formatBytes(BigInt.from(bytes));

/// How long ago, in the roughest terms that are still useful.
///
/// A recents list is read to find one row among a dozen, and "yesterday" does
/// that better than a timestamp does.
String formatWhen(DateTime moment) {
  final elapsed = DateTime.now().difference(moment);
  if (elapsed.inMinutes < 1) return 'just now';
  if (elapsed.inMinutes < 60) return '${elapsed.inMinutes} min ago';
  if (elapsed.inHours < 24) {
    return '${elapsed.inHours} hour${elapsed.inHours == 1 ? "" : "s"} ago';
  }
  if (elapsed.inDays == 1) return 'yesterday';
  if (elapsed.inDays < 7) return '${elapsed.inDays} days ago';
  return '${moment.year}-${_two(moment.month)}-${_two(moment.day)}';
}

String _two(int value) => value.toString().padLeft(2, '0');

/// What a mark is called on screen. The engine reports the PDF's own
/// annotation type ("Square", "Text", "Widget"); a person knows these by the
/// tool that makes them.
String annotationLabel(String kind) => switch (kind) {
  'Highlight' => t('Highlight'),
  'Underline' => t('Underline'),
  'StrikeOut' => t('Strike out'),
  'Squiggly' => t('Squiggly'),
  'Text' => t('Note'),
  'FreeText' => t('Text box'),
  'Ink' => t('Freehand'),
  'Square' => t('Rectangle'),
  'Circle' => t('Ellipse'),
  'Line' => t('Line'),
  'Polygon' || 'PolyLine' => t('Polygon'),
  'Stamp' => t('Stamp'),
  'Link' => t('Link'),
  'Widget' => t('Form field'),
  'Redact' => t('Redact'),
  _ => t('Mark'),
};
