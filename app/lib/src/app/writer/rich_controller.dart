import 'package:flutter/material.dart';

/// Bold, italic and underline, as bits.
abstract final class Marks {
  static const bold = 1;
  static const italic = 2;
  static const underline = 4;
}

/// The words of one paragraph, with bold, italic and underline per letter.
///
/// The text always starts with [sentinel], an invisible letter the caret
/// cannot pass: deleting it is how a phone keyboard's backspace at the start
/// of a paragraph is seen (it sends no key), and the writer joins the
/// paragraph to the one before.
class RichController extends TextEditingController {
  RichController([String text = '', List<int>? marks])
    : _marks = [0, ...(marks ?? List.filled(text.length, 0))],
      super(text: '$sentinel$text') {
    value = value.copyWith(selection: TextSelection.collapsed(offset: this.text.length));
  }

  static const sentinel = '​';

  List<int> _marks;

  /// What the next letters typed are, when chosen with nothing selected.
  int? _typing;

  /// Called when the sentinel was deleted: join with the paragraph before.
  VoidCallback? onJoin;

  /// The words, without the sentinel.
  String get words => text.startsWith(sentinel) ? text.substring(1) : text;

  /// Marks of [words], letter by letter.
  List<int> get wordMarks => startsWithSentinel
      ? (_marks.length > 1 ? _marks.sublist(1) : const [])
      : List.of(_marks);

  bool get startsWithSentinel => text.startsWith(sentinel);

  @override
  set value(TextEditingValue next) {
    final old = super.value.text;
    final now = next.text;
    if (old != now) {
      var prefix = 0;
      final shortest = old.length < now.length ? old.length : now.length;
      while (prefix < shortest && old.codeUnitAt(prefix) == now.codeUnitAt(prefix)) {
        prefix++;
      }
      var suffix = 0;
      while (suffix < shortest - prefix &&
          old.codeUnitAt(old.length - 1 - suffix) == now.codeUnitAt(now.length - 1 - suffix)) {
        suffix++;
      }
      final inserted = now.length - prefix - suffix;
      final typing = _typing ?? (prefix > 0 && prefix <= _marks.length ? _marks[prefix - 1] : 0);
      _marks = [
        ..._marks.take(prefix),
        ...List.filled(inserted, typing),
        ..._marks.skip(_marks.length - suffix),
      ];
      if (_marks.length != now.length) {
        _marks = List.filled(now.length, 0);
      }
    } else if (next.selection != super.value.selection) {
      _typing = null;
    }
    // The caret never goes before the sentinel.
    var selection = next.selection;
    if (now.startsWith(sentinel) && selection.isValid) {
      selection = selection.copyWith(
        baseOffset: selection.baseOffset < 1 ? 1 : selection.baseOffset,
        extentOffset: selection.extentOffset < 1 ? 1 : selection.extentOffset,
      );
    }
    super.value = next.copyWith(selection: selection);
    if (!now.startsWith(sentinel)) {
      final join = onJoin;
      if (join != null) {
        WidgetsBinding.instance.addPostFrameCallback((_) => join());
      } else {
        // Nothing before to join: put the sentinel back.
        _marks = [0, ..._marks];
        super.value = TextEditingValue(
          text: '$sentinel$now',
          selection: const TextSelection.collapsed(offset: 1),
        );
      }
    }
  }

  /// Replaces everything, keeping the sentinel first.
  void setWords(String words, List<int> marks, {int? caret}) {
    _marks = [0, ...marks];
    _typing = null;
    super.value = TextEditingValue(
      text: '$sentinel$words',
      selection: TextSelection.collapsed(offset: 1 + (caret ?? words.length)),
    );
  }

  /// Whether the selection (or the next letter typed) has [mark].
  bool has(int mark) {
    final s = selection;
    if (!s.isValid) return false;
    if (s.isCollapsed) {
      final typing = _typing ?? (s.start > 0 && s.start <= _marks.length ? _marks[s.start - 1] : 0);
      return typing & mark != 0;
    }
    for (var i = s.start; i < s.end && i < _marks.length; i++) {
      if (_marks[i] & mark == 0) return false;
    }
    return true;
  }

  void toggle(int mark) {
    final s = selection;
    if (!s.isValid) return;
    final on = !has(mark);
    if (s.isCollapsed) {
      final typing = _typing ?? (s.start > 0 && s.start <= _marks.length ? _marks[s.start - 1] : 0);
      _typing = on ? typing | mark : typing & ~mark;
    } else {
      for (var i = s.start; i < s.end && i < _marks.length; i++) {
        _marks[i] = on ? _marks[i] | mark : _marks[i] & ~mark;
      }
    }
    notifyListeners();
  }

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    final spans = <TextSpan>[];
    var start = 0;
    for (var i = 1; i <= text.length; i++) {
      if (i == text.length || _marks[i] != _marks[start]) {
        final mark = start < _marks.length ? _marks[start] : 0;
        spans.add(TextSpan(
          text: text.substring(start, i),
          style: TextStyle(
            fontWeight: mark & Marks.bold != 0 ? FontWeight.w700 : null,
            fontStyle: mark & Marks.italic != 0 ? FontStyle.italic : null,
            decoration: mark & Marks.underline != 0 ? TextDecoration.underline : null,
          ),
        ));
        start = i;
      }
    }
    return TextSpan(style: style, children: spans);
  }
}
