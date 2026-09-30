/// The fonts a document embeds, loaded so text being typed is shown in them.
///
/// A paragraph opened for typing is drawn by Flutter, not by the engine, so
/// the face the page draws has to be loaded into the app. A PDF font is
/// usually a subset: Flutter draws the characters it has and falls back for
/// the rest, which is why every style names the family the font belongs to
/// after it. A program that will not load is left out and the fallbacks show
/// the text.
library;

import 'dart:async';

import 'package:flutter/services.dart';

import '../rust/api/pdf_canvas.dart' as pdf;

class DocumentFonts {
  DocumentFonts(this._documentId);

  final int _documentId;

  /// The family each font key was loaded under.
  final Map<String, String> _loaded = {};
  final Map<String, Future<void>> _loading = {};
  static int _counter = 0;

  /// The family to draw `key` with, once it is loaded; null until then.
  String? familyFor(String? key) => key == null ? null : _loaded[key];

  /// Load the fonts `keys` name. Returns true when something new arrived, so
  /// a caller can draw again.
  Future<bool> load(Iterable<String?> keys) async {
    final wanted = keys
        .whereType<String>()
        .where((key) => !_loaded.containsKey(key))
        .toSet();
    if (wanted.isEmpty) return false;
    await Future.wait(
      wanted.map((key) => _loading.putIfAbsent(key, () => _loadOne(key))),
    );
    return wanted.any(_loaded.containsKey);
  }

  Future<void> _loadOne(String key) async {
    try {
      final program = pdf.pdfDocumentFontProgram(id: _documentId, fontKey: key);
      if (program == null) return;
      final family = 'OnePDF Document ${++_counter}';
      final loader = FontLoader(family)
        ..addFont(Future.value(ByteData.sublistView(program.bytes)));
      await loader.load();
      _loaded[key] = family;
    } catch (_) {
      // A font the app cannot load is shown in the nearest face instead.
    }
  }
}
