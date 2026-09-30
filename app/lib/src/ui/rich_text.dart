/// Typing into a paragraph that is not all one style.
///
/// A PDF paragraph is drawn word by word, each word in its own face, weight,
/// slant, size, colour and spacing, some words underlined or struck through.
/// A text field shows one style, so this holds the rest: for every unit of the
/// text, which of the paragraph's spans it belongs to and what formatting the
/// person has changed over it. The field asks for the spans through
/// [buildTextSpan]; what is typed keeps the formatting it lands in, as it does
/// in a word processor; and [formats] is what the engine is told at the end.
///
/// Formatting is held as *changes*, never as a copy of what the page already
/// does. Every field of [Formatting] is nullable, and null means "as the page
/// draws it". So a paragraph opened and closed again without a control being
/// touched sends no formatting at all, and a word made bold sends bold for
/// that word and nothing else: the engine keeps its face, size, colour and
/// spacing rather than being told them back, possibly slightly wrong.
library;

import 'package:flutter/material.dart';

import '../rust/api/pdf_canvas.dart' as pdf;
import 'common.dart';

/// One thing about how a stretch of text is drawn that a person can change.
///
/// The enum exists so the toolbar, the "is it on" test and the engine call are
/// driven by one list rather than by three copies of it that can disagree.
enum TextFormat {
  bold('Bold', Icons.format_bold),
  italic('Italic', Icons.format_italic),
  underline('Underline', Icons.format_underlined),
  strikethrough('Strikethrough', Icons.format_strikethrough);

  const TextFormat(this.label, this.icon);

  final String label;
  final IconData icon;
}

/// Where the text sits against the line it is set on.
enum BaselinePlace {
  normal('Normal'),
  superscript('Superscript'),
  subscript('Subscript');

  const BaselinePlace(this.label);

  final String label;

  /// How far off the line this sits, as a fraction of the type's own size,
  /// and how much of that size the smaller type takes. The proportions are
  /// the ones a text face's own superscript is designed at.
  double get riseOverSize => switch (this) {
    BaselinePlace.normal => 0,
    BaselinePlace.superscript => 0.33,
    BaselinePlace.subscript => -0.18,
  };

  double get sizeShare => this == BaselinePlace.normal ? 1 : 0.62;
}

/// How a stretch of text is drawn differently from the way the page draws it.
///
/// Every field is a change, and null is no change. Two stretches with the same
/// changes are drawn by one run, which is why this compares by value.
@immutable
class Formatting {
  const Formatting({
    this.bold,
    this.italic,
    this.underline,
    this.strikethrough,
    this.fontFamily,
    this.fontSize,
    this.color,
    this.letterSpacing,
    this.horizontalScale,
    this.rise,
    this.opacity,
    this.outlineWidth,
    this.outlineColor,
  });

  final bool? bold;
  final bool? italic;
  final bool? underline;
  final bool? strikethrough;

  /// A family from `pdfCanvasFonts`.
  final String? fontFamily;

  /// Points.
  final double? fontSize;
  final Color? color;

  /// Extra space after each letter, in points.
  final double? letterSpacing;

  /// How much wider than its face draws it the text is set: 1 as designed.
  final double? horizontalScale;

  /// Points above the line; negative below.
  final double? rise;

  /// 0 invisible, 1 solid.
  final double? opacity;

  /// Points; 0 for no outline.
  final double? outlineWidth;
  final Color? outlineColor;

  static const none = Formatting();

  bool get isEmpty =>
      bold == null &&
      italic == null &&
      underline == null &&
      strikethrough == null &&
      fontFamily == null &&
      fontSize == null &&
      color == null &&
      letterSpacing == null &&
      horizontalScale == null &&
      rise == null &&
      opacity == null &&
      outlineWidth == null &&
      outlineColor == null;

  /// This with `other`'s changes laid over it. Used when a control is used
  /// twice over the same text.
  Formatting merged(Formatting other) => Formatting(
    bold: other.bold ?? bold,
    italic: other.italic ?? italic,
    underline: other.underline ?? underline,
    strikethrough: other.strikethrough ?? strikethrough,
    fontFamily: other.fontFamily ?? fontFamily,
    fontSize: other.fontSize ?? fontSize,
    color: other.color ?? color,
    letterSpacing: other.letterSpacing ?? letterSpacing,
    horizontalScale: other.horizontalScale ?? horizontalScale,
    rise: other.rise ?? rise,
    opacity: other.opacity ?? opacity,
    outlineWidth: other.outlineWidth ?? outlineWidth,
    outlineColor: other.outlineColor ?? outlineColor,
  );

  bool? operator [](TextFormat format) => switch (format) {
    TextFormat.bold => bold,
    TextFormat.italic => italic,
    TextFormat.underline => underline,
    TextFormat.strikethrough => strikethrough,
  };

  Formatting switched(TextFormat format, {required bool on}) =>
      merged(switch (format) {
        TextFormat.bold => Formatting(bold: on),
        TextFormat.italic => Formatting(italic: on),
        TextFormat.underline => Formatting(underline: on),
        TextFormat.strikethrough => Formatting(strikethrough: on),
      });

  @override
  bool operator ==(Object other) =>
      other is Formatting &&
      other.bold == bold &&
      other.italic == italic &&
      other.underline == underline &&
      other.strikethrough == strikethrough &&
      other.fontFamily == fontFamily &&
      other.fontSize == fontSize &&
      other.color == color &&
      other.letterSpacing == letterSpacing &&
      other.horizontalScale == horizontalScale &&
      other.rise == rise &&
      other.opacity == opacity &&
      other.outlineWidth == outlineWidth &&
      other.outlineColor == outlineColor;

  @override
  int get hashCode => Object.hash(
    bold,
    italic,
    underline,
    strikethrough,
    fontFamily,
    fontSize,
    color,
    letterSpacing,
    horizontalScale,
    rise,
    opacity,
    outlineWidth,
    outlineColor,
  );
}

/// How one stretch of text is drawn once the page and the person's changes are
/// put together: what a toolbar shows and what the editor draws.
@immutable
class ResolvedFormatting {
  const ResolvedFormatting({
    required this.bold,
    required this.italic,
    required this.underline,
    required this.strikethrough,
    required this.fontFamily,
    required this.fontSize,
    required this.color,
    required this.letterSpacing,
    required this.horizontalScale,
    required this.rise,
    required this.opacity,
    required this.outlineWidth,
    required this.outlineColor,
  });

  final bool bold;
  final bool italic;
  final bool underline;
  final bool strikethrough;

  /// Null when the text is in a face the document embeds that no family here
  /// names, which is common: the font list still offers somewhere to go.
  final String? fontFamily;
  final double fontSize;
  final Color? color;
  final double letterSpacing;
  final double horizontalScale;
  final double rise;
  final double opacity;
  final double outlineWidth;
  final Color? outlineColor;

  bool operator [](TextFormat format) => switch (format) {
    TextFormat.bold => bold,
    TextFormat.italic => italic,
    TextFormat.underline => underline,
    TextFormat.strikethrough => strikethrough,
  };

  /// Where this sits against its line. Read from the rise rather than
  /// remembered, so text a producer raised reads as raised too.
  BaselinePlace get baseline {
    if (fontSize <= 0 || rise.abs() < 0.08 * fontSize) {
      return BaselinePlace.normal;
    }
    return rise > 0 ? BaselinePlace.superscript : BaselinePlace.subscript;
  }
}

/// How a paragraph as a whole is set, and what a person changed about it.
@immutable
class BlockLayout {
  const BlockLayout({this.alignment, this.lineHeight, this.firstLineIndent});

  final pdf.TitanPdfTextAlignment? alignment;

  /// Baseline to baseline, in points.
  final double? lineHeight;
  final double? firstLineIndent;

  bool get isEmpty =>
      alignment == null && lineHeight == null && firstLineIndent == null;

  BlockLayout copyWith({
    pdf.TitanPdfTextAlignment? alignment,
    double? lineHeight,
    double? firstLineIndent,
  }) => BlockLayout(
    alignment: alignment ?? this.alignment,
    lineHeight: lineHeight ?? this.lineHeight,
    firstLineIndent: firstLineIndent ?? this.firstLineIndent,
  );

  pdf.TitanPdfTextLayout? get sent => isEmpty
      ? null
      : pdf.TitanPdfTextLayout(
          alignment: alignment,
          lineHeight: lineHeight,
          firstLineIndent: firstLineIndent,
        );
}

/// How one span of a paragraph is drawn, as a text field draws it.
typedef SpanStyling = TextStyle Function(pdf.TitanPdfTextSpan span);

/// A text field's controller that keeps a paragraph's own formatting.
class RichTextController extends TextEditingController {
  RichTextController();

  List<pdf.TitanPdfTextSpan> _spans = const [];
  SpanStyling? _styling;
  pdf.TitanPdfTextBlock? _block;

  /// Which span each unit of the text belongs to, and what the person changed
  /// over it. Both are as long as the text.
  final List<int> _span = [];
  final List<Formatting> _format = [];

  /// What the next thing typed takes, when formatting is changed with nothing
  /// selected.
  Formatting? _typing;

  /// How the paragraph as a whole has been changed.
  BlockLayout _layout = const BlockLayout();

  BlockLayout get layout => _layout;

  /// Whether a commit has anything to say beyond the text.
  ///
  /// Without this, a paragraph made bold but not retyped closed with the
  /// change never reaching the engine. It asks what would actually be sent
  /// rather than whether a control was touched, so switching bold on and off
  /// again, or setting a size for text that was never typed, does not spend
  /// an undo step on a rewrite that changes nothing.
  bool get restyled => !_layout.isEmpty || formats().isNotEmpty;

  /// Open `block` for typing: its text, its spans, and nothing changed yet.
  void openOn(pdf.TitanPdfTextBlock block, SpanStyling styling) {
    _spans = block.spans;
    _styling = styling;
    _block = block;
    // The text first, and past this class's own setter: the records below are
    // what that setter would carry over, and there is nothing to carry yet.
    super.value = TextEditingValue(
      text: block.text,
      selection: TextSelection.collapsed(offset: block.text.length),
    );
    _span
      ..clear()
      ..addAll(List<int>.filled(block.text.length, -1));
    _format
      ..clear()
      ..addAll(List<Formatting>.filled(block.text.length, Formatting.none));
    for (var index = 0; index < _spans.length; index++) {
      final span = _spans[index];
      for (var at = span.start; at < span.end && at < _span.length; at++) {
        _span[at] = index;
      }
    }
    _typing = null;
    _layout = const BlockLayout();
  }

  @override
  set value(TextEditingValue newValue) {
    _reflow(text, newValue.text);
    super.value = newValue;
  }

  /// Keep the per-unit records in step with an edit: what stays keeps its
  /// span and formatting, and what is typed takes the formatting of the text
  /// it lands after, or whatever was switched on for it.
  void _reflow(String before, String after) {
    if (before == after || _span.length != before.length) {
      if (_span.length != before.length) {
        // Anything out of step is rebuilt from the new text alone.
        _span
          ..clear()
          ..addAll(List<int>.filled(after.length, -1));
        _format
          ..clear()
          ..addAll(List<Formatting>.filled(after.length, Formatting.none));
      }
      return;
    }
    var prefix = 0;
    while (prefix < before.length &&
        prefix < after.length &&
        before.codeUnitAt(prefix) == after.codeUnitAt(prefix)) {
      prefix++;
    }
    var suffix = 0;
    while (suffix < before.length - prefix &&
        suffix < after.length - prefix &&
        before.codeUnitAt(before.length - 1 - suffix) ==
            after.codeUnitAt(after.length - 1 - suffix)) {
      suffix++;
    }
    final removed = before.length - prefix - suffix;
    final added = after.length - prefix - suffix;
    // What the typed text takes: what was switched on for it, else the
    // formatting of the character before it, else of the one after.
    final inherited =
        _typing ??
        (prefix > 0
            ? _format[prefix - 1]
            : (prefix + removed < _format.length
                  ? _format[prefix + removed]
                  : Formatting.none));
    final inheritedSpan = prefix > 0
        ? _span[prefix - 1]
        : (prefix + removed < _span.length ? _span[prefix + removed] : -1);
    _span.replaceRange(
      prefix,
      prefix + removed,
      List.filled(added, inheritedSpan),
    );
    _format.replaceRange(
      prefix,
      prefix + removed,
      List.filled(added, inherited),
    );
    if (added > 0) _typing = null;
  }

  /// The span covering `at`.
  ///
  /// Text typed into a paragraph belongs to no span of its own, so the nearest
  /// one stands for it: the one before it, or the one after it at the start.
  /// That is what the engine does with it too: a new character is drawn like
  /// the character it was typed beside. Without this, typing at the very end
  /// of a paragraph made the toolbar show the *block's* type rather than the
  /// type of the words the caret is sitting after.
  pdf.TitanPdfTextSpan? _spanAt(int at) {
    if (_span.isEmpty) return null;
    final start = at.clamp(0, _span.length - 1);
    for (var index = start; index >= 0; index--) {
      final span = _span[index];
      if (span >= 0 && span < _spans.length) return _spans[span];
    }
    for (var index = start + 1; index < _span.length; index++) {
      final span = _span[index];
      if (span >= 0 && span < _spans.length) return _spans[span];
    }
    return null;
  }

  /// How the text at `at` is drawn once the page and the changes over it are
  /// put together, with `over` laid on top of both.
  ResolvedFormatting resolvedAt(int at, {Formatting? over}) {
    final block = _block;
    final span = _spanAt(at);
    final change =
        (at >= 0 && at < _format.length ? _format[at] : Formatting.none).merged(
          over ?? Formatting.none,
        );
    final size = change.fontSize ?? span?.fontSize ?? block?.fontSize ?? 12;
    return ResolvedFormatting(
      bold:
          change.bold ??
          ((span?.fontWeight ?? (block?.fontWeight ?? 400)) >= 600),
      italic: change.italic ?? span?.italic ?? block?.italic ?? false,
      underline: change.underline ?? span?.underline ?? false,
      strikethrough: change.strikethrough ?? span?.strikethrough ?? false,
      fontFamily: change.fontFamily ?? span?.fontFamily ?? block?.fontFamily,
      fontSize: size > 0 ? size : 12,
      color: change.color ?? colorOf(span?.color ?? block?.color),
      letterSpacing: change.letterSpacing ?? span?.letterSpacing ?? 0,
      horizontalScale: change.horizontalScale ?? span?.horizontalScale ?? 1,
      rise: change.rise ?? span?.rise ?? 0,
      opacity: change.opacity ?? span?.opacity ?? 1,
      outlineWidth: change.outlineWidth ?? span?.outlineWidth ?? 0,
      outlineColor: change.outlineColor ?? colorOf(span?.outlineColor),
    );
  }

  /// The formatting the selection shows: what the text at the caret is drawn
  /// with, or, with a selection, what its first character is drawn with.
  ///
  /// Where a selection is not all one way, its opening stands for it. A toggle
  /// asks [showsEverywhere] rather than this, so making a mixed selection bold
  /// makes all of it bold instead of half of it plain.
  ResolvedFormatting get formattingNow {
    final range = selection;
    if (!range.isValid) return resolvedAt(0, over: _typing);
    if (range.isCollapsed) {
      // What is typed next is drawn like the character before the caret, with
      // whatever was switched on for it over the top, so a control used twice
      // with nothing selected works from its own last value, not from the
      // page's.
      final at = range.start - 1;
      return resolvedAt(at >= 0 ? at : 0, over: _typing);
    }
    return resolvedAt(range.start);
  }

  /// Whether every unit of the selection shows `format`.
  bool showsEverywhere(TextFormat format) {
    final range = selection;
    if (!range.isValid || range.isCollapsed) return formattingNow[format];
    for (var at = range.start; at < range.end && at < _format.length; at++) {
      if (!resolvedAt(at)[format]) return false;
    }
    return true;
  }

  /// Whether every unit of the selection reads the same for `of`; null when
  /// they differ, which is what a control shows as "mixed".
  T? uniform<T>(T Function(ResolvedFormatting) of) {
    final range = selection;
    if (!range.isValid || range.isCollapsed) return of(formattingNow);
    T? seen;
    for (var at = range.start; at < range.end && at < _format.length; at++) {
      final here = of(resolvedAt(at));
      if (at == range.start) {
        seen = here;
      } else if (seen != here) {
        return null;
      }
    }
    return seen;
  }

  /// Switch `format` on or off over the selection, or for what is typed next.
  void toggle(TextFormat format) {
    final on = !showsEverywhere(format);
    apply((_) => Formatting.none.switched(format, on: on));
  }

  /// Lay `change` over the selection, or over what is typed next.
  ///
  /// `change` is asked for each character rather than given once, so a control
  /// whose new value depends on the old one: a size step, a superscript that
  /// shrinks the type it is applied to: works over a selection that is not
  /// all one size to begin with.
  void apply(Formatting Function(ResolvedFormatting now) change) {
    final range = selection;
    if (!range.isValid || range.isCollapsed) {
      _typing = (_typing ?? Formatting.none).merged(change(formattingNow));
      notifyListeners();
      return;
    }
    for (var at = range.start; at < range.end && at < _format.length; at++) {
      _format[at] = _format[at].merged(change(resolvedAt(at)));
    }
    _typing = null;
    notifyListeners();
  }

  /// Put the selection back to the paragraph's own type: no weight, slant,
  /// lines, raising, tracking, stretch, outline or transparency of its own,
  /// at the paragraph's face, size and colour.
  void clearFormatting() {
    final block = _block;
    if (block == null) return;
    apply(
      (_) => Formatting(
        bold: block.bold,
        italic: block.italic,
        underline: false,
        strikethrough: false,
        fontFamily: block.fontFamily,
        fontSize: block.fontSize > 0 ? block.fontSize : 12,
        color: colorOf(block.color) ?? Colors.black,
        letterSpacing: 0,
        horizontalScale: 1,
        rise: 0,
        opacity: 1,
        outlineWidth: 0,
      ),
    );
  }

  /// Raise or lower the selection, shrinking it as a superscript is shrunk and
  /// giving it its size back when it comes down again.
  void setBaseline(BaselinePlace baseline) {
    apply((now) {
      // Back to the size the text would be if it were not raised: a second
      // superscript must not shrink it again.
      final full = now.baseline == BaselinePlace.normal
          ? now.fontSize
          : now.fontSize / BaselinePlace.superscript.sizeShare;
      final size = full * baseline.sizeShare;
      return Formatting(
        fontSize: double.parse(size.toStringAsFixed(2)),
        rise: double.parse((full * baseline.riseOverSize).toStringAsFixed(2)),
      );
    });
  }

  /// Multiply the size of everything selected. A selection of several sizes
  /// keeps its proportions, which is what a size step means in an editor.
  void scaleSize(double by) {
    apply((now) {
      final size = (now.fontSize * by).clamp(1.0, 720.0);
      return Formatting(fontSize: double.parse(size.toStringAsFixed(2)));
    });
  }

  void setSize(double points) =>
      apply((_) => Formatting(fontSize: points.clamp(1.0, 720.0)));

  /// Change the paragraph as a whole.
  void setLayout(BlockLayout Function(BlockLayout now) change) {
    _layout = change(_layout);
    notifyListeners();
  }

  /// Replace the selected text, keeping its formatting: what a case change is.
  ///
  /// The formatting records are re-laid by [_reflow] as the text goes in, and
  /// a case change is the same length, so every character keeps what it had.
  void transformSelection(String Function(String) change) {
    final range = selection;
    if (!range.isValid || range.isCollapsed) return;
    final replaced = change(text.substring(range.start, range.end));
    if (replaced == text.substring(range.start, range.end)) return;
    value = value.replaced(range, replaced);
    selection = TextSelection(
      baseOffset: range.start,
      extentOffset: range.start + replaced.length,
    );
  }

  /// What the engine is told: every stretch of the text that was changed, and
  /// how. Stretches nobody touched are left out: the engine keeps the style
  /// of the text they replaced.
  List<pdf.TitanPdfTextFormat> formats() {
    final out = <pdf.TitanPdfTextFormat>[];
    var start = 0;
    while (start < _format.length) {
      final here = _format[start];
      var end = start + 1;
      while (end < _format.length && _format[end] == here) {
        end++;
      }
      if (!here.isEmpty) {
        out.add(
          pdf.TitanPdfTextFormat(
            start: start,
            end: end,
            bold: here.bold,
            italic: here.italic,
            underline: here.underline,
            strikethrough: here.strikethrough,
            fontFamily: here.fontFamily,
            fontSize: here.fontSize,
            color: here.color == null ? null : fromColor(here.color!),
            letterSpacing: here.letterSpacing,
            horizontalScale: here.horizontalScale,
            rise: here.rise,
            opacity: here.opacity,
            outlineWidth: here.outlineWidth,
            outlineColor: here.outlineColor == null
                ? null
                : fromColor(here.outlineColor!),
          ),
        );
      }
      start = end;
    }
    return out;
  }

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    return spansOver(text, style: style) ??
        super.buildTextSpan(
          context: context,
          style: style,
          withComposing: withComposing,
        );
  }

  /// [text] drawn the way this paragraph draws its own, every stretch in its
  /// face, size, spacing and formatting, or null when the paragraph's styles
  /// are not known, or [text] is not as long as the paragraph.
  ///
  /// [text] may differ from the paragraph's in its characters, which is how
  /// the canvas measures each of the page's lines on a line of its own: the
  /// same text with the spaces the lines wrapped at made into line breaks.
  TextSpan? spansOver(String text, {TextStyle? style}) {
    final styling = _styling;
    if (styling == null ||
        _format.length != text.length ||
        _span.length != text.length) {
      return null;
    }
    final children = <TextSpan>[];
    var start = 0;
    TextStyle styleAt(int at) {
      final span = _spanAt(at);
      final base = span == null ? const TextStyle() : styling(span);
      final here = resolvedAt(at);
      final decorations = <TextDecoration>[
        if (here.underline) TextDecoration.underline,
        if (here.strikethrough) TextDecoration.lineThrough,
      ];
      final color = here.color ?? base.color;
      return base.copyWith(
        fontFamily: here.fontFamily == null ? base.fontFamily : null,
        fontFamilyFallback: here.fontFamily == null
            ? base.fontFamilyFallback
            : [here.fontFamily!],
        fontSize: here.fontSize * _unit,
        fontWeight: here.bold ? FontWeight.w700 : FontWeight.w400,
        fontStyle: here.italic ? FontStyle.italic : FontStyle.normal,
        letterSpacing: here.letterSpacing * _unit,
        decoration: TextDecoration.combine(decorations),
        decorationColor: color,
        color: color?.withValues(alpha: here.opacity.clamp(0.0, 1.0)),
      );
    }

    bool sameRun(int a, int b) =>
        _span[a] == _span[b] && _format[a] == _format[b];
    for (var at = 1; at <= text.length; at++) {
      if (at == text.length || !sameRun(at - 1, at)) {
        children.add(
          TextSpan(text: text.substring(start, at), style: styleAt(start)),
        );
        start = at;
      }
    }
    return TextSpan(style: style, children: children);
  }

  /// Screen pixels to the point, so a size in points is drawn at the size the
  /// engine will draw it. Set by the canvas before it builds the editor.
  double _unit = 1;

  set unit(double value) => _unit = value;
}

/// A PDF colour as Flutter draws it, or null when the page states none.
Color? colorOf(pdf.TitanPdfCanvasColor? color) =>
    color == null ? null : toColor(color);
