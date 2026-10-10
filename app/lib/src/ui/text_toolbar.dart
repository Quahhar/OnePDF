/// The controls over a paragraph being typed into.
///
/// Everything a word processor puts above a document is here: the face, the
/// size, weight and slant, the lines drawn with the text, its colour, where it
/// sits on its line, how far apart its letters are set, how wide and how solid
/// it is drawn, the case of the letters, and how the paragraph as a whole is
/// set. The row holds what is reached most; the rest is one tap away in the
/// sheet, which is the only way a phone's width carries this many controls.
///
/// Nothing here knows what a PDF is. Each control asks [TextEditingTarget] for
/// the value it shows and hands back a change; the canvas applies it to
/// whatever is selected, and the engine is told at Done.
library;

import 'package:flutter/material.dart';

import '../rust/api/pdf_canvas.dart' as pdf;
import 'common.dart';
import 'rich_text.dart';
import '../app/i18n.dart';

/// The sizes the size control offers without being asked. A shortlist: every
/// other size is reached with the two steppers beside it.
const _sizes = <double>[
  6,
  8,
  9,
  10,
  11,
  12,
  14,
  16,
  18,
  20,
  24,
  28,
  32,
  36,
  48,
  60,
  72,
  96,
];

/// How much one tap of the size stepper changes the type.
///
/// A ratio rather than a point, so the control means the same thing on 8pt
/// body text as on a 72pt title: a point is a tenth of the first and a
/// seventieth of the second.
const _sizeStep = 1.15;

/// What the toolbar is looking at, and how it changes it.
///
/// One object rather than a dozen callbacks: every control needs the same few
/// things, and a control added later needs nothing new wired up to it.
@immutable
class TextEditingTarget {
  const TextEditingTarget({
    required this.formatting,
    required this.uniform,
    required this.alignment,
    required this.lineHeight,
    required this.firstLineIndent,
    required this.blockSize,
    required this.fonts,
    required this.shows,
    required this.change,
    required this.changeInSheet,
    required this.changeLayout,
    required this.addFont,
  });

  /// How the text at the caret is drawn.
  final ResolvedFormatting formatting;

  /// A property of the selection, or null where the selection is not all one
  /// way, which a control shows as no value rather than as one that is true
  /// of only part of what is selected.
  final T? Function<T>(T Function(ResolvedFormatting)) uniform;

  final pdf.TitanPdfTextAlignment alignment;
  final double lineHeight;
  final double firstLineIndent;

  /// The paragraph's own size, which line spacing is shown as a multiple of.
  final double blockSize;

  /// The families text can be set in.
  final List<pdf.TitanPdfFontChoice> fonts;

  /// Whether every unit of the selection shows a format.
  final bool Function(TextFormat) shows;

  /// Change the selection, putting the caret back in the paragraph.
  final void Function(void Function(RichTextController)) change;

  /// The same, without taking the focus back: what a control inside the sheet
  /// uses, so the keyboard does not come up over it.
  final void Function(void Function(RichTextController)) changeInSheet;

  /// Change the paragraph as a whole.
  final void Function(BlockLayout Function(BlockLayout)) changeLayout;

  /// Offer a font from the device and add it to [fonts].
  final Future<void> Function() addFont;

  /// The family the toolbar names: null when the selection is not all one
  /// family, or when the face is one no family here can name.
  String? get family => uniform<String?>((style) => style.fontFamily);

  /// The size the toolbar shows; null when the selection is not all one size.
  double? get size => uniform<double?>((style) => style.fontSize);
}

/// The row of controls under the page while a paragraph is open.
class TextToolbar extends StatelessWidget {
  const TextToolbar({super.key, required this.target, required this.live});

  /// What the controls show now.
  final TextEditingTarget target;

  /// The same thing, read again: the options sheet stays open across changes,
  /// so it has to re-read rather than hold the values it opened with.
  final ValueGetter<TextEditingTarget> live;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return SizedBox(
      height: 44,
      child: ListView(
        scrollDirection: Axis.horizontal,
        padding: const EdgeInsets.symmetric(horizontal: 4),
        children: [
          _FontButton(target: target),
          _Divider(scheme: scheme),
          _SizeControl(target: target),
          _Divider(scheme: scheme),
          for (final format in TextFormat.values)
            _FormatToggle(
              icon: format.icon,
              label: t(format.label),
              on: target.shows(format),
              onPressed: () =>
                  target.change((controller) => controller.toggle(format)),
            ),
          _Divider(scheme: scheme),
          _ColorButton(target: target),
          _AlignButton(target: target),
          _Divider(scheme: scheme),
          _FormatToggle(
            icon: Icons.tune,
            label: t('More text options'),
            on: false,
            onPressed: () => showTextOptions(context, live),
          ),
        ],
      ),
    );
  }
}

class _Divider extends StatelessWidget {
  const _Divider({required this.scheme});

  final ColorScheme scheme;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 10),
    child: VerticalDivider(width: 1, color: scheme.outlineVariant),
  );
}

/// One piece of formatting, on or off over what is being typed.
class _FormatToggle extends StatelessWidget {
  const _FormatToggle({
    required this.icon,
    required this.label,
    required this.on,
    required this.onPressed,
  });

  final IconData icon;
  final String label;
  final bool on;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return IconButton(
      icon: Icon(icon, size: 20),
      tooltip: label,
      visualDensity: VisualDensity.compact,
      isSelected: on,
      style: IconButton.styleFrom(
        foregroundColor: on ? scheme.onPrimaryContainer : scheme.onSurface,
        backgroundColor: on ? scheme.primaryContainer : null,
      ),
      // Keeps the selection where it is: a toolbar button must not take the
      // caret, or the text it was about stops being selected.
      onPressed: onPressed,
    );
  }
}

/// The face the selected text is set in.
class _FontButton extends StatelessWidget {
  const _FontButton({required this.target});

  final TextEditingTarget target;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final family = target.family;
    return MenuAnchor(
      menuChildren: [
        for (final source in pdf.TitanPdfFontSource.values)
          ...() {
            final group = target.fonts
                .where((font) => font.source == source)
                .toList();
            if (group.isEmpty) return const <Widget>[];
            return <Widget>[
              _MenuHeading(label: _sourceLabel(source)),
              for (final font in group)
                MenuItemButton(
                  leadingIcon: Icon(
                    font.family == family ? Icons.check : null,
                    size: 18,
                  ),
                  // A family of the font library not on this device yet: it
                  // is fetched when text set in it is committed.
                  trailingIcon: font.needsDownload
                      ? const Icon(Icons.download_outlined, size: 16)
                      : null,
                  onPressed: () => target.change(
                    (controller) => controller.apply(
                      (_) => Formatting(fontFamily: font.family),
                    ),
                  ),
                  child: Text(font.family),
                ),
            ];
          }(),
        const Divider(height: 1),
        MenuItemButton(
          leadingIcon: const Icon(Icons.add, size: 18),
          onPressed: target.addFont,
          child: Text(t('Add a font from this device…')),
        ),
      ],
      builder: (context, controller, child) => TextButton.icon(
        onPressed: () =>
            controller.isOpen ? controller.close() : controller.open(),
        icon: const Icon(Icons.text_format, size: 18),
        label: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 108),
          child: Text(
            family ?? t('Font'),
            overflow: TextOverflow.ellipsis,
            softWrap: false,
            style: TextStyle(
              color: family == null ? scheme.onSurfaceVariant : null,
            ),
          ),
        ),
      ),
    );
  }

  static String _sourceLabel(pdf.TitanPdfFontSource source) => switch (source) {
    pdf.TitanPdfFontSource.document => t('In this document'),
    pdf.TitanPdfFontSource.standard => t('Standard faces'),
    pdf.TitanPdfFontSource.registered => t('Added here'),
    pdf.TitanPdfFontSource.library_ => t('Font library'),
  };
}

class _MenuHeading extends StatelessWidget {
  const _MenuHeading({required this.label});

  final String label;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 10, 12, 4),
      child: Text(
        label,
        style: theme.textTheme.labelSmall?.copyWith(
          color: theme.colorScheme.onSurfaceVariant,
        ),
      ),
    );
  }
}

/// Smaller, the size itself, bigger.
class _SizeControl extends StatelessWidget {
  const _SizeControl({required this.target});

  final TextEditingTarget target;

  @override
  Widget build(BuildContext context) {
    final size = target.size;
    return Row(
      children: [
        _FormatToggle(
          icon: Icons.remove,
          label: t('Smaller'),
          on: false,
          onPressed: () => target.change(
            (controller) => controller.scaleSize(1 / _sizeStep),
          ),
        ),
        MenuAnchor(
          menuChildren: [
            for (final choice in _sizes)
              MenuItemButton(
                leadingIcon: Icon(
                  size != null && (size - choice).abs() < 0.05
                      ? Icons.check
                      : null,
                  size: 18,
                ),
                onPressed: () =>
                    target.change((controller) => controller.setSize(choice)),
                child: Text('${choice.toStringAsFixed(0)} pt'),
              ),
          ],
          builder: (context, controller, child) => TextButton(
            onPressed: () =>
                controller.isOpen ? controller.close() : controller.open(),
            child: Text(size == null ? t('Mixed') : _points(size)),
          ),
        ),
        _FormatToggle(
          icon: Icons.add,
          label: t('Bigger'),
          on: false,
          onPressed: () =>
              target.change((controller) => controller.scaleSize(_sizeStep)),
        ),
      ],
    );
  }
}

/// A size in points, without a decimal place it does not need.
String _points(double value) => value == value.roundToDouble()
    ? value.toStringAsFixed(0)
    : value.toStringAsFixed(1);

/// The colour the selected text is drawn in.
class _ColorButton extends StatelessWidget {
  const _ColorButton({required this.target});

  final TextEditingTarget target;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final color = target.uniform<Color?>((style) => style.color);
    return IconButton(
      tooltip: t('Text colour'),
      visualDensity: VisualDensity.compact,
      icon: Column(
        mainAxisAlignment: MainAxisAlignment.center,
        mainAxisSize: MainAxisSize.min,
        children: [
          const Icon(Icons.format_color_text, size: 17),
          Container(
            width: 18,
            height: 3,
            margin: const EdgeInsets.only(top: 1),
            decoration: BoxDecoration(
              color: color ?? Colors.transparent,
              border: color == null
                  ? Border.all(color: scheme.outline, width: 1)
                  : null,
              borderRadius: BorderRadius.circular(2),
            ),
          ),
        ],
      ),
      onPressed: () async {
        final chosen = await showColorPicker(context, color ?? Colors.black);
        if (chosen == null) return;
        target.change(
          (controller) => controller.apply((_) => Formatting(color: chosen)),
        );
      },
    );
  }
}

/// How the paragraph is set against its frame.
class _AlignButton extends StatelessWidget {
  const _AlignButton({required this.target});

  final TextEditingTarget target;

  static const _icons = {
    pdf.TitanPdfTextAlignment.left: Icons.format_align_left,
    pdf.TitanPdfTextAlignment.center: Icons.format_align_center,
    pdf.TitanPdfTextAlignment.right: Icons.format_align_right,
    pdf.TitanPdfTextAlignment.justify: Icons.format_align_justify,
  };

  static const _labels = {
    pdf.TitanPdfTextAlignment.left: 'Left',
    pdf.TitanPdfTextAlignment.center: 'Centred',
    pdf.TitanPdfTextAlignment.right: 'Right',
    pdf.TitanPdfTextAlignment.justify: 'Justified',
  };

  @override
  Widget build(BuildContext context) => MenuAnchor(
    menuChildren: [
      for (final entry in _icons.entries)
        MenuItemButton(
          leadingIcon: Icon(entry.value, size: 18),
          trailingIcon: Icon(
            target.alignment == entry.key ? Icons.check : null,
            size: 18,
          ),
          onPressed: () => target.changeLayout(
            (layout) => BlockLayout(
              alignment: entry.key,
              lineHeight: layout.lineHeight,
              firstLineIndent: layout.firstLineIndent,
            ),
          ),
          child: Text(t(_labels[entry.key]!)),
        ),
    ],
    builder: (context, controller, child) => IconButton(
      icon: Icon(_icons[target.alignment], size: 20),
      tooltip: t('Alignment'),
      visualDensity: VisualDensity.compact,
      onPressed: () =>
          controller.isOpen ? controller.close() : controller.open(),
    ),
  );
}

/// Everything the row has no width for.
///
/// It stays open while the controls are used: a person setting the tracking
/// on a heading wants to see each tap land, so it re-reads the target on
/// every rebuild rather than holding the one it opened with.
Future<void> showTextOptions(
  BuildContext context,
  ValueGetter<TextEditingTarget> live,
) => showModalBottomSheet<void>(
  context: context,
  showDragHandle: true,
  isScrollControlled: true,
  builder: (context) => StatefulBuilder(
    builder: (context, setSheetState) {
      final target = live();
      final scheme = Theme.of(context).colorScheme;
      void change(void Function(RichTextController) use) {
        target.changeInSheet(use);
        setSheetState(() {});
      }

      void changeLayout(BlockLayout Function(BlockLayout) use) {
        target.changeLayout(use);
        setSheetState(() {});
      }

      final baseline = target.uniform<BaselinePlace?>(
        (style) => style.baseline,
      );
      final spacing = target.uniform<double?>((style) => style.letterSpacing);
      final stretch = target.uniform<double?>((style) => style.horizontalScale);
      final opacity = target.uniform<double?>((style) => style.opacity);
      final outline = target.uniform<double?>((style) => style.outlineWidth);
      final size = target.blockSize > 0 ? target.blockSize : 12.0;

      return SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxHeight: MediaQuery.sizeOf(context).height * 0.7,
          ),
          child: ListView(
            shrinkWrap: true,
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 16),
            children: [
              _SheetHeading(label: t('The selected text')),
              _Labelled(
                label: t('On the line'),
                child: SegmentedButton<BaselinePlace>(
                  showSelectedIcon: false,
                  style: const ButtonStyle(
                    visualDensity: VisualDensity.compact,
                  ),
                  segments: [
                    for (final place in BaselinePlace.values)
                      ButtonSegment(value: place, label: Text(t(place.label))),
                  ],
                  selected: {baseline ?? BaselinePlace.normal},
                  onSelectionChanged: (chosen) =>
                      change((c) => c.setBaseline(chosen.first)),
                ),
              ),
              _Stepper(
                label: t('Letter spacing'),
                value: spacing,
                format: (value) => '${_points(value)} pt',
                onChanged: (by) => change(
                  (c) => c.apply(
                    (now) => Formatting(
                      letterSpacing: double.parse(
                        (now.letterSpacing + by * 0.2).toStringAsFixed(2),
                      ),
                    ),
                  ),
                ),
                onReset: () => change(
                  (c) => c.apply((_) => const Formatting(letterSpacing: 0)),
                ),
              ),
              _Stepper(
                label: t('Width'),
                value: stretch,
                format: (value) => '${(value * 100).round()}%',
                onChanged: (by) => change(
                  (c) => c.apply(
                    (now) => Formatting(
                      horizontalScale: (now.horizontalScale + by * 0.05).clamp(
                        0.2,
                        4.0,
                      ),
                    ),
                  ),
                ),
                onReset: () => change(
                  (c) => c.apply((_) => const Formatting(horizontalScale: 1)),
                ),
              ),
              _Stepper(
                label: t('Solidity'),
                value: opacity,
                format: (value) => '${(value * 100).round()}%',
                onChanged: (by) => change(
                  (c) => c.apply(
                    (now) => Formatting(
                      opacity: (now.opacity + by * 0.1).clamp(0.05, 1.0),
                    ),
                  ),
                ),
                onReset: () =>
                    change((c) => c.apply((_) => const Formatting(opacity: 1))),
              ),
              _Stepper(
                label: t('Outline'),
                value: outline,
                format: (value) => value <= 0 ? t('None') : '${_points(value)} pt',
                onChanged: (by) => change(
                  (c) => c.apply(
                    (now) => Formatting(
                      outlineWidth: (now.outlineWidth + by * 0.25).clamp(
                        0.0,
                        10.0,
                      ),
                    ),
                  ),
                ),
                onReset: () async {
                  final chosen = await showColorPicker(
                    context,
                    target.formatting.outlineColor ?? Colors.black,
                  );
                  if (chosen == null) return;
                  change(
                    (c) => c.apply(
                      (now) => Formatting(
                        outlineColor: chosen,
                        // Choosing a colour for an outline nothing has yet is
                        // asking for one.
                        outlineWidth: now.outlineWidth > 0
                            ? null
                            : (0.05 * now.fontSize).clamp(0.25, 2.0),
                      ),
                    ),
                  );
                },
                resetIcon: Icons.palette_outlined,
                resetLabel: t('Outline colour'),
              ),
              _Labelled(
                label: t('Case'),
                child: Wrap(
                  spacing: 8,
                  children: [
                    OutlinedButton(
                      onPressed: () => change(
                        (c) =>
                            c.transformSelection((text) => text.toUpperCase()),
                      ),
                      child: Text(t('UPPER')),
                    ),
                    OutlinedButton(
                      onPressed: () => change(
                        (c) =>
                            c.transformSelection((text) => text.toLowerCase()),
                      ),
                      child: Text(t('lower')),
                    ),
                    OutlinedButton(
                      onPressed: () =>
                          change((c) => c.transformSelection(titleCase)),
                      child: Text(t('Title')),
                    ),
                  ],
                ),
              ),
              Padding(
                padding: const EdgeInsets.only(top: 8),
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: TextButton.icon(
                    onPressed: () => change((c) => c.clearFormatting()),
                    icon: const Icon(Icons.format_clear, size: 18),
                    label: Text(t('Clear formatting')),
                  ),
                ),
              ),
              Divider(height: 24, color: scheme.outlineVariant),
              _SheetHeading(label: t('The whole paragraph')),
              _Stepper(
                label: t('Line spacing'),
                value: target.lineHeight / size,
                format: (value) => '${value.toStringAsFixed(2)}×',
                onChanged: (by) => changeLayout(
                  (layout) => layout.copyWith(
                    lineHeight: (target.lineHeight + by * 0.1 * size).clamp(
                      0.5 * size,
                      4.0 * size,
                    ),
                  ),
                ),
                onReset: () => changeLayout(
                  (layout) => layout.copyWith(lineHeight: size * 1.2),
                ),
              ),
              _Stepper(
                label: t('First line'),
                value: target.firstLineIndent,
                format: (value) => '${_points(value)} pt',
                onChanged: (by) => changeLayout(
                  (layout) => layout.copyWith(
                    firstLineIndent: double.parse(
                      (target.firstLineIndent + by * 6).toStringAsFixed(1),
                    ),
                  ),
                ),
                onReset: () => changeLayout(
                  (layout) => layout.copyWith(firstLineIndent: 0),
                ),
              ),
            ],
          ),
        ),
      );
    },
  ),
);

/// Every word's first letter up, the rest down.
///
/// A word runs on across an apostrophe, "fox's", not "Fox'S", and starts
/// again after anything else that is not part of one.
String titleCase(String text) {
  final letter = RegExp(r'[^\W\d_]');
  final within = RegExp("['’]");
  final out = StringBuffer();
  var starting = true;
  for (final rune in text.runes) {
    final character = String.fromCharCode(rune);
    final isLetter = letter.hasMatch(character);
    out.write(
      starting && isLetter ? character.toUpperCase() : character.toLowerCase(),
    );
    starting = !isLetter && !within.hasMatch(character) && !_isDigit(character);
  }
  return out.toString();
}

bool _isDigit(String character) {
  final code = character.codeUnitAt(0);
  return code >= 0x30 && code <= 0x39;
}

class _SheetHeading extends StatelessWidget {
  const _SheetHeading({required this.label});

  final String label;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.only(top: 4, bottom: 4),
      child: Text(
        label,
        style: theme.textTheme.labelLarge?.copyWith(
          color: theme.colorScheme.primary,
        ),
      ),
    );
  }
}

class _Labelled extends StatelessWidget {
  const _Labelled({required this.label, required this.child});

  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 6),
    child: Row(
      children: [
        SizedBox(width: 108, child: Text(label)),
        Expanded(
          child: Align(alignment: Alignment.centerLeft, child: child),
        ),
      ],
    ),
  );
}

/// A label, the value it stands for, and one step either way.
///
/// The value is null when the selection is not all one way, and the steps
/// still work: each character moves from whatever it was, which is what a
/// step means over a mixed selection.
class _Stepper extends StatelessWidget {
  const _Stepper({
    required this.label,
    required this.value,
    required this.format,
    required this.onChanged,
    required this.onReset,
    this.resetIcon = Icons.restart_alt,
    this.resetLabel,
  });

  final String label;
  final double? value;
  final String Function(double) format;
  final void Function(int step) onChanged;
  final VoidCallback onReset;
  final IconData resetIcon;
  final String? resetLabel;

  @override
  Widget build(BuildContext context) => _Labelled(
    label: label,
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        IconButton(
          icon: const Icon(Icons.remove, size: 18),
          visualDensity: VisualDensity.compact,
          tooltip: t('Less'),
          onPressed: () => onChanged(-1),
        ),
        SizedBox(
          width: 66,
          child: Text(
            value == null ? t('Mixed') : format(value!),
            textAlign: TextAlign.center,
          ),
        ),
        IconButton(
          icon: const Icon(Icons.add, size: 18),
          visualDensity: VisualDensity.compact,
          tooltip: t('More'),
          onPressed: () => onChanged(1),
        ),
        IconButton(
          icon: Icon(resetIcon, size: 18),
          visualDensity: VisualDensity.compact,
          tooltip: resetLabel ?? t('Back to normal'),
          onPressed: onReset,
        ),
      ],
    ),
  );
}
