import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../files.dart';
import '../rust/api/document.dart' as doc;
import '../rust/api/pdf_canvas.dart' as pdf;
import '../session.dart';
import '../ui/common.dart' show promptText;
import '../ui/editor_screen.dart';
import 'catalog.dart';
import 'i18n.dart';
import 'library.dart';
import 'widgets.dart';

/// Every way into the editor: a picked file of any kind OnePDF opens, a file
/// from the library, a file another app sent, a new document.
///
/// The web does the same in `openFiles` (OnePDFWeb/web/src/app/App.tsx):
/// several PDFs at once open the first with the rest waiting in Merge; pictures,
/// text, Word, Excel and PowerPoint are made into a PDF first.
class Opener {
  Opener._();

  /// Above this, a document is refused rather than opened: held three times
  /// over while open, it would run a phone out of memory.
  static const maxBytes = 128 * 1024 * 1024;

  /// Shown while something is being opened or made.
  static final busy = ValueNotifier<String?>(null);

  static const _pdf = ['pdf'];
  static const _images = ['jpg', 'jpeg', 'png'];
  static const _word = ['docx'];
  static const _excel = ['xlsx', 'xlsm', 'xlsb', 'xls', 'ods'];
  static const _powerpoint = ['pptx'];
  static const _text = ['txt', 'md', 'markdown'];

  /// Everything the Open button takes.
  static const anything = [
    ..._pdf, ..._images, ..._word, ..._excel, ..._powerpoint, ..._text,
  ];

  static Future<List<PickedFile>> pick(Input input) => switch (input) {
    Input.pdf => Files.pick(_pdf),
    Input.pdfs => Files.pick(_pdf, multiple: true),
    Input.images => Files.pick(_images, multiple: true),
    Input.word => Files.pick(_word),
    Input.excel => Files.pick(_excel),
    Input.powerpoint => Files.pick(_powerpoint),
    Input.text => Files.pick(_text),
    Input.none => Future.value(const <PickedFile>[]),
  };

  /// The Open button: any file OnePDF opens.
  static Future<void> openPicked(BuildContext context) async {
    final files = await Files.pick(anything, multiple: true);
    if (files.isEmpty || !context.mounted) return;
    await openFiles(context, files);
  }

  /// A job from the Tools tab: ask for its kind of file, then open onto it.
  static Future<void> runJob(BuildContext context, ToolJob job) async {
    if (job.input == Input.none) return;
    final files = await pick(job.input);
    if (files.isEmpty || !context.mounted) return;
    await openFiles(context, files, target: job.target);
  }

  static bool _isPdf(PickedFile f) => _has(f, _pdf) || _startsPdf(f.bytes);
  static bool _has(PickedFile f, List<String> extensions) =>
      extensions.any((e) => f.name.toLowerCase().endsWith('.$e'));
  static bool _startsPdf(Uint8List bytes) =>
      bytes.length > 4 &&
      bytes[0] == 0x25 && bytes[1] == 0x50 && bytes[2] == 0x44 && bytes[3] == 0x46;

  static String _stem(String name) => name.replaceAll(RegExp(r'\.[^.]+$'), '');

  static Future<void> openFiles(
    BuildContext context,
    List<PickedFile> files, {
    Target? target,
  }) async {
    final pdfs = files.where(_isPdf).toList();
    try {
      if (pdfs.isNotEmpty) {
        // Several PDFs at once are there to be merged: the first opens, and
        // the rest wait in Merge's list in the order they came.
        final others = pdfs.skip(1).toList();
        await openBytes(
          context,
          pdfs.first.bytes,
          pdfs.first.name,
          target: others.isNotEmpty ? const Target.panel(PanelName.merge) : target,
          mergeFiles: others,
        );
        return;
      }
      final pictures = files.where((f) => _has(f, _images)).toList();
      if (pictures.isNotEmpty) {
        busy.value = t('Making a PDF of {name}…', {'name': pictures.first.name});
        final made = await doc.imagesToPdfDocument(
          images: [for (final p in pictures) p.bytes],
          options: const doc.TitanPdfImageDocumentOptions(dpi: 150, margin: 0),
        );
        if (!context.mounted) return;
        await openBytes(context, made.bytes, '${_stem(pictures.first.name)}.pdf',
            target: target, made: true);
        return;
      }
      final text = files.where((f) => _has(f, _text)).firstOrNull;
      if (text != null) {
        busy.value = t('Making a PDF of {name}…', {'name': text.name});
        final markdown = _has(text, const ['md', 'markdown']);
        final made = await doc.convertDocumentToPdf(
          bytes: text.bytes,
          from: markdown ? doc.TitanFormat.markdown : doc.TitanFormat.plainText,
        );
        if (!context.mounted) return;
        await openBytes(context, made.bytes, '${_stem(text.name)}.pdf',
            target: target, made: true);
        return;
      }
      for (final file in files) {
        final named = _has(file, [..._word, ..._excel, ..._powerpoint, 'doc', 'ppt']);
        if (!named && doc.officeDocumentFormat(bytes: file.bytes) == null) continue;
        busy.value = t('Making a PDF of {name}…', {'name': file.name});
        final made = await doc.officeToPdfDocument(bytes: file.bytes);
        if (!context.mounted) return;
        await openBytes(context, made.bytes, '${_stem(file.name)}.pdf',
            target: target, made: true);
        return;
      }
      busy.value = null;
      if (!context.mounted) return;
      toast(
        context,
        files.length == 1
            ? t('{name} cannot be opened here.', {'name': files.first.name})
            : t('Those files cannot be opened here.'),
      );
    } catch (error) {
      busy.value = null;
      if (context.mounted) {
        toast(context, t('Not opened: {reason}', {'reason': _reason(error)}));
      }
    }
  }

  /// A file from the library.
  static Future<void> openEntry(BuildContext context, LibraryEntry entry) async {
    busy.value = t('Opening {name}…', {'name': entry.name});
    final bytes = await Library.instance.bytesOf(entry.id);
    if (!context.mounted) return;
    if (bytes == null) {
      busy.value = null;
      toast(context, t('That file couldn’t be opened.'));
      return;
    }
    await openBytes(context, bytes, entry.name, libraryId: entry.id);
  }

  /// A new, empty PDF.
  static Future<void> openBlank(BuildContext context) async {
    try {
      final id = doc.newDocument(format: doc.TitanFormat.pdf);
      final encoded = await doc.encodeDocument(id: id);
      await doc.closeDocument(id: id);
      if (!context.mounted) return;
      await openBytes(context, encoded.bytes, '${t('Untitled')}.pdf', made: true);
    } catch (error) {
      if (context.mounted) toast(context, _reason(error));
    }
  }

  /// Opens bytes, asking for a password when the file needs one, keeps the
  /// file in the library, and shows it.
  static Future<void> openBytes(
    BuildContext context,
    Uint8List bytes,
    String name, {
    Target? target,
    String? libraryId,
    String? recoveredFrom,
    bool made = false,
    List<PickedFile> mergeFiles = const [],
  }) async {
    if (bytes.length > maxBytes) {
      busy.value = null;
      toast(context, t('{name} is too large to open here.', {'name': name}));
      return;
    }
    busy.value ??= t('Opening {name}…', {'name': name});
    PdfSession? session;
    String? password;
    Object? failure;
    try {
      session = await PdfSession.open(bytes, name);
    } catch (error) {
      failure = error;
    }
    while (session == null && context.mounted) {
      busy.value = null;
      // Most failures to open are a password; anything else says why.
      if (failure != null && !_needsPassword(failure)) {
        if (!context.mounted) return;
        toast(context, t('Not opened: {reason}', {'reason': _reason(failure)}));
        return;
      }
      if (!context.mounted) return;
      password = await promptText(
        context,
        title: t('Password'),
        hint: name,
        obscure: true,
      );
      if (password == null || password.isEmpty || !context.mounted) return;
      busy.value = t('Opening {name}…', {'name': name});
      try {
        session = await PdfSession.open(bytes, name, password: password);
      } catch (error) {
        failure = error;
        if (context.mounted) toast(context, t('Wrong password.'));
      }
    }
    busy.value = null;
    if (session == null || !context.mounted) return;

    final opened = session;
    final id = await _keep(opened, bytes, name, libraryId);
    if (!context.mounted) return;

    final navigator = Navigator.of(context);
    // Anything already open is closed first: a file arriving from another app
    // replaces what is there rather than stacking a second editor on it.
    navigator.popUntil((route) => route.isFirst);
    await navigator.push(
      MaterialPageRoute(
        builder: (_) => EditorScreen(
          session: opened,
          recoveredFrom: recoveredFrom,
          target: target,
          libraryId: id,
          made: made,
          mergeFiles: mergeFiles,
        ),
      ),
    );
  }

  /// Puts the file in the library, with its first page as a picture.
  static Future<String?> _keep(
    PdfSession session,
    Uint8List bytes,
    String name,
    String? reuse,
  ) async {
    var scanned = false;
    var signed = false;
    try {
      scanned = pdf.pdfOcrPlan(id: session.id).pages.isNotEmpty;
    } catch (_) {}
    try {
      signed = (await doc.pdfSignatureInfo(bytes: bytes, password: session.password))
              .count >
          0;
    } catch (_) {}
    final id = await Library.instance.remember(
      name,
      bytes,
      pages: session.pageCount,
      scanned: scanned,
      signed: signed,
      reuse: reuse,
    );
    if (id != null && session.pageCount > 0) {
      unawaited(() async {
        try {
          final png = await session.render(0, 0.35);
          await Library.instance.setThumbnail(id, png);
        } catch (_) {}
      }());
    }
    return id;
  }

  static bool _needsPassword(Object error) {
    final text = '$error'.toLowerCase();
    return text.contains('password') || text.contains('encrypt');
  }

  static String _reason(Object error) {
    final text = '$error';
    final message = RegExp(r'message: ([^,)]+)').firstMatch(text)?.group(1);
    return (message ?? text).trim();
  }
}
