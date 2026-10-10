import 'package:flutter/material.dart';

import 'i18n.dart';
import 'theme.dart';

/// A heading over a group: small capitals, as on the web.
class SectionLabel extends StatelessWidget {
  const SectionLabel(this.text, {super.key, this.padding});

  final String text;
  final EdgeInsetsGeometry? padding;

  @override
  Widget build(BuildContext context) => Padding(
    padding: padding ?? const EdgeInsets.fromLTRB(4, 24, 4, 10),
    child: Text(
      text.toUpperCase(),
      style: Theme.of(context).textTheme.labelSmall,
    ),
  );
}

/// The square an icon sits in on a tile.
class IconBadge extends StatelessWidget {
  const IconBadge(this.icon, {super.key, this.size = 44});

  final IconData icon;
  final double size;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Container(
      width: size,
      height: size,
      decoration: BoxDecoration(
        color: p.accent100,
        borderRadius: BorderRadius.circular(size * 0.3),
      ),
      child: Icon(icon, size: size * 0.5, color: p.accent700),
    );
  }
}

/// A wide tile: an icon and a name, two to a row on the Tools tab.
class RowTile extends StatelessWidget {
  const RowTile({
    super.key,
    required this.icon,
    required this.label,
    required this.onTap,
  });

  final IconData icon;
  final String label;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Material(
      color: p.surface,
      borderRadius: BorderRadius.circular(Radii.tile),
      child: InkWell(
        borderRadius: BorderRadius.circular(Radii.tile),
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 12),
          child: Row(
            children: [
              IconBadge(icon, size: 40),
              const SizedBox(width: 12),
              Expanded(
                child: Text(
                  label,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(fontSize: 15, height: 1.2),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// A square tile: an icon over its name, four to a row in the tools sheet.
class SquareTile extends StatelessWidget {
  const SquareTile({
    super.key,
    required this.icon,
    required this.label,
    required this.onTap,
    this.selected = false,
  });

  final IconData icon;
  final String label;
  final VoidCallback onTap;
  final bool selected;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Material(
      color: selected ? p.accent200 : p.n100,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Radii.tile),
        side: BorderSide(color: selected ? p.accent300 : p.n300),
      ),
      child: InkWell(
        borderRadius: BorderRadius.circular(Radii.tile),
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(4, 14, 4, 10),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(icon, size: 24, color: selected ? p.accent800 : p.n800),
              const SizedBox(height: 8),
              Text(
                label,
                maxLines: 2,
                textAlign: TextAlign.center,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 13,
                  height: 1.15,
                  fontWeight: selected ? FontWeight.w600 : FontWeight.w500,
                  color: selected ? p.accent800 : p.text,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Lays tiles out [columns] to a row, each row as tall as its tallest.
class TileGrid extends StatelessWidget {
  const TileGrid({
    super.key,
    required this.children,
    this.columns = 2,
    this.spacing = 10,
  });

  final List<Widget> children;
  final int columns;
  final double spacing;

  @override
  Widget build(BuildContext context) {
    final rows = <Widget>[];
    for (var i = 0; i < children.length; i += columns) {
      final cells = <Widget>[];
      for (var j = 0; j < columns; j++) {
        if (j > 0) cells.add(SizedBox(width: spacing));
        cells.add(
          Expanded(
            child: i + j < children.length ? children[i + j] : const SizedBox(),
          ),
        );
      }
      if (rows.isNotEmpty) rows.add(SizedBox(height: spacing));
      rows.add(
        IntrinsicHeight(
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: cells,
          ),
        ),
      );
    }
    return Column(children: rows);
  }
}

/// One of a few choices, as a card that shows which is chosen.
class ChoiceCard extends StatelessWidget {
  const ChoiceCard({
    super.key,
    required this.label,
    required this.chosen,
    required this.onTap,
    this.icon,
    this.trailing,
  });

  final String label;
  final bool chosen;
  final VoidCallback onTap;
  final IconData? icon;
  final String? trailing;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Material(
      color: chosen ? p.accent100 : p.n100,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Radii.field),
        side: BorderSide(
          color: chosen ? p.accent : p.n300,
          width: chosen ? 1.6 : 1,
        ),
      ),
      child: InkWell(
        borderRadius: BorderRadius.circular(Radii.field),
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 14),
          child: Row(
            children: [
              if (icon != null) ...[
                Icon(icon, size: 22, color: chosen ? p.accent700 : p.n700),
                const SizedBox(width: 12),
              ],
              Expanded(
                child: Text(
                  label,
                  style: TextStyle(
                    fontSize: 15,
                    fontWeight: chosen ? FontWeight.w600 : FontWeight.w500,
                    color: chosen ? p.accent800 : p.text,
                  ),
                ),
              ),
              if (trailing != null)
                Text(trailing!, style: TextStyle(fontSize: 13, color: p.n700)),
              const SizedBox(width: 8),
              Icon(
                chosen ? Icons.radio_button_checked : Icons.radio_button_off,
                size: 20,
                color: chosen ? p.accent : p.n500,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Choices, one under the other.
class Choices<T> extends StatelessWidget {
  const Choices({
    super.key,
    required this.values,
    required this.chosen,
    required this.label,
    required this.onChanged,
    this.icon,
    this.trailing,
  });

  final List<T> values;
  final T chosen;
  final String Function(T) label;
  final IconData Function(T)? icon;
  final String? Function(T)? trailing;
  final ValueChanged<T> onChanged;

  @override
  Widget build(BuildContext context) => Column(
    children: [
      for (final value in values) ...[
        if (value != values.first) const SizedBox(height: 8),
        ChoiceCard(
          label: label(value),
          icon: icon?.call(value),
          trailing: trailing?.call(value),
          chosen: value == chosen,
          onTap: () => onChanged(value),
        ),
      ],
    ],
  );
}

/// A full-screen page for one job on the open file: its title, what it asks,
/// and the button that does it, kept at the foot where a thumb is.
class PanelPage extends StatelessWidget {
  const PanelPage({
    super.key,
    required this.title,
    required this.children,
    this.action,
    this.actions = const [],
  });

  final String title;
  final List<Widget> children;

  /// The button at the foot, or null for none.
  final Widget? action;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Scaffold(
      appBar: AppBar(title: Text(title), actions: actions),
      body: ListView(
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 24),
        children: children,
      ),
      bottomNavigationBar: action == null
          ? null
          : DecoratedBox(
              decoration: BoxDecoration(
                color: p.bg,
                border: Border(top: BorderSide(color: p.n300)),
              ),
              child: SafeArea(
                top: false,
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
                  child: action,
                ),
              ),
            ),
    );
  }
}

/// The wide button a panel acts with, with a spinner while it works.
class ActionButton extends StatelessWidget {
  const ActionButton({
    super.key,
    required this.label,
    required this.onPressed,
    this.working = false,
    this.icon,
  });

  final String label;
  final VoidCallback? onPressed;
  final bool working;
  final IconData? icon;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: 52,
    child: FilledButton.icon(
      onPressed: working ? null : onPressed,
      icon: working
          ? const SizedBox.square(
              dimension: 18,
              child: CircularProgressIndicator(strokeWidth: 2.2, color: Colors.white),
            )
          : Icon(icon ?? Icons.check_rounded, size: 20),
      label: Text(label),
    ),
  );
}

/// What a panel shows once its job is done.
class DoneCard extends StatelessWidget {
  const DoneCard({
    super.key,
    required this.title,
    this.detail,
    this.actions = const [],
  });

  final String title;
  final String? detail;
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Container(
      margin: const EdgeInsets.only(top: 8),
      padding: const EdgeInsets.all(20),
      decoration: BoxDecoration(
        color: p.sage200,
        borderRadius: BorderRadius.circular(Radii.card),
      ),
      child: Column(
        children: [
          Icon(Icons.check_circle_rounded, size: 40, color: p.sage800),
          const SizedBox(height: 10),
          Text(
            title,
            textAlign: TextAlign.center,
            style: TextStyle(
              fontSize: 17,
              fontWeight: FontWeight.w600,
              color: p.sage800,
            ),
          ),
          if (detail != null) ...[
            const SizedBox(height: 4),
            Text(detail!, textAlign: TextAlign.center, style: TextStyle(color: p.sage800)),
          ],
          if (actions.isNotEmpty) ...[
            const SizedBox(height: 14),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              alignment: WrapAlignment.center,
              children: actions,
            ),
          ],
        ],
      ),
    );
  }
}

/// A big number with its name under it: a file's size, a page count.
class Stat extends StatelessWidget {
  const Stat({super.key, required this.value, required this.label});

  final String value;
  final String label;

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(Radii.card),
      ),
      child: Row(
        children: [
          Expanded(
            child: Text(label, style: TextStyle(color: p.n700, fontSize: 14)),
          ),
          Text(
            value,
            style: const TextStyle(
              fontFamily: kHeadingFont,
              fontSize: 22,
              fontWeight: FontWeight.w500,
            ),
          ),
        ],
      ),
    );
  }
}

/// A short message at the foot of the screen.
void toast(BuildContext context, String message) {
  final messenger = ScaffoldMessenger.maybeOf(context);
  messenger
    ?..hideCurrentSnackBar()
    ..showSnackBar(SnackBar(content: Text(message)));
}

/// A field with its name over it.
class LabeledField extends StatelessWidget {
  const LabeledField({super.key, required this.label, required this.child});

  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 12),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Padding(
          padding: const EdgeInsets.only(left: 4, bottom: 6),
          child: Text(
            label,
            style: TextStyle(
              fontSize: 14,
              fontWeight: FontWeight.w600,
              color: Palette.of(context).n800,
            ),
          ),
        ),
        child,
      ],
    ),
  );
}

/// "Close" for the app bar of a page that was opened over another.
Widget closeButton(BuildContext context) => IconButton(
  tooltip: t('Close'),
  icon: const Icon(Icons.close_rounded),
  onPressed: () => Navigator.of(context).maybePop(),
);
