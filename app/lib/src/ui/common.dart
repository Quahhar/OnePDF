import 'package:flutter/material.dart';

import '../rust/api/pdf_canvas.dart' as pdf;

/// Small shared pieces. Nothing here knows what a PDF is.

Color toColor(pdf.TitanPdfCanvasColor color, [double opacity = 1]) => Color.fromRGBO(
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

class ColorRow extends StatelessWidget {
  const ColorRow({super.key, required this.selected, required this.onChanged});

  final Color selected;
  final ValueChanged<Color> onChanged;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      height: 44,
      child: ListView.separated(
        scrollDirection: Axis.horizontal,
        itemCount: kPalette.length,
        separatorBuilder: (_, _) => const SizedBox(width: 8),
        itemBuilder: (context, index) {
          final color = kPalette[index];
          final isSelected = color.toARGB32() == selected.toARGB32();
          return GestureDetector(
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
          );
        },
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
/// The engine refuses rather than approximating — a refusal is information,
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
}) {
  final controller = TextEditingController(text: initial);
  return showDialog<String>(
    context: context,
    builder: (context) => AlertDialog(
      title: Text(title),
      content: TextField(
        controller: controller,
        autofocus: true,
        maxLines: multiline ? 5 : 1,
        keyboardType: keyboardType,
        decoration: InputDecoration(hintText: hint),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(context, controller.text),
          child: const Text('OK'),
        ),
      ],
    ),
  );
}

Future<bool> confirm(
  BuildContext context, {
  required String title,
  required String message,
  String confirmLabel = 'Continue',
  bool destructive = false,
}) async {
  final result = await showDialog<bool>(
    context: context,
    builder: (context) => AlertDialog(
      title: Text(title),
      content: Text(message),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: const Text('Cancel'),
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
