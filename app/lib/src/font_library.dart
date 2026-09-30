import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:path_provider/path_provider.dart';

import 'rust/api/pdf_canvas.dart' as pdf;

/// Fetches one file of the font library, or says it cannot.
typedef FontFetcher = Future<Uint8List?> Function(Uri url);

/// The faces of the engine's open font library this device has fetched.
///
/// The engine knows every face of the library (its family, where its file is
/// and the file's SHA-256) and holds none of the files. Before an edit is
/// committed the app asks which faces it would draw with
/// (`pdfFontsWanted`), fetches those it has not already, keeps each on the
/// device, and hands it to the engine (`installLibraryFont`), which checks it
/// against its SHA-256. A face is fetched once per device and handed over
/// once per run of the app.
///
/// Without a connection nothing is fetched and the edit goes ahead in the
/// faces already here, as it did before the library existed.
class FontLibrary {
  FontLibrary({FontFetcher? fetch, Future<Directory> Function()? store})
    : _fetch = fetch ?? _download,
      _store = store ?? _defaultStore;

  static final FontLibrary instance = FontLibrary();

  final FontFetcher _fetch;
  final Future<Directory> Function() _store;
  final Set<String> _given = {};

  /// Faces that could not be fetched this run: an edit is not held up for
  /// them again, and goes ahead in the faces at hand.
  final Set<String> _unreachable = {};

  /// Where fetched faces are kept, once it has been looked up.
  Directory? _kept;

  /// Hand the engine every face of `faces` this device already keeps, now.
  /// Returns those still to fetch: not kept here, and not already found
  /// unreachable this run.
  List<pdf.TitanPdfLibraryFace> handOverKept(List<pdf.TitanPdfLibraryFace> faces) {
    final toFetch = <pdf.TitanPdfLibraryFace>[];
    for (final face in faces) {
      if (_given.contains(face.id) || _unreachable.contains(face.id)) continue;
      final kept = _kept;
      final file = kept == null
          ? null
          : File('${kept.path}${Platform.pathSeparator}${face.sha256}.ttf');
      if (file != null && file.existsSync()) {
        try {
          pdf.installLibraryFont(faceId: face.id, bytes: file.readAsBytesSync());
          _given.add(face.id);
          continue;
        } catch (_) {
          try {
            file.deleteSync();
          } catch (_) {}
        }
      }
      toFetch.add(face);
    }
    return toFetch;
  }

  /// Make sure the engine has every face in `faces`. Returns the ids of those
  /// it now has.
  Future<Set<String>> provide(List<pdf.TitanPdfLibraryFace> faces) async {
    final given = <String>{};
    for (final face in faces) {
      if (_given.contains(face.id)) {
        given.add(face.id);
        continue;
      }
      final bytes = await _bytesOf(face);
      if (bytes == null) {
        _unreachable.add(face.id);
        continue;
      }
      try {
        pdf.installLibraryFont(faceId: face.id, bytes: bytes);
        _given.add(face.id);
        given.add(face.id);
      } catch (_) {
        // Not the file the library names: never keep it.
        _unreachable.add(face.id);
        await _forget(face);
      }
    }
    return given;
  }

  /// The faces an edit would draw with, fetched first: what to call before
  /// committing a paragraph.
  Future<void> prepare({
    required int documentId,
    required List<int> elementIds,
    required String text,
    required List<pdf.TitanPdfTextFormat> formats,
  }) async {
    final List<pdf.TitanPdfLibraryFace> wanted;
    try {
      wanted = pdf.pdfFontsWanted(
        id: documentId,
        elementIds: elementIds,
        text: text,
        formats: formats,
      );
    } catch (_) {
      return;
    }
    if (wanted.isEmpty) return;
    await provide(wanted);
  }

  /// The file's bytes: kept on the device from an earlier fetch, or fetched.
  Future<Uint8List?> bytesOf(pdf.TitanPdfLibraryFace face) => _bytesOf(face);

  Future<Uint8List?> _bytesOf(pdf.TitanPdfLibraryFace face) async {
    final file = await _fileFor(face);
    if (file != null && await file.exists()) {
      return file.readAsBytes();
    }
    final fetched = await _fetch(Uri.parse(face.url));
    if (fetched == null || fetched.isEmpty) return null;
    if (file != null) {
      try {
        await file.parent.create(recursive: true);
        await file.writeAsBytes(fetched, flush: true);
      } catch (_) {
        // Kept for this run only; fetched again next time.
      }
    }
    return fetched;
  }

  Future<void> _forget(pdf.TitanPdfLibraryFace face) async {
    final file = await _fileFor(face);
    try {
      if (file != null && await file.exists()) await file.delete();
    } catch (_) {}
  }

  Future<File?> _fileFor(pdf.TitanPdfLibraryFace face) async {
    try {
      final directory = _kept ??= await _store();
      // Named by content, so a face the catalogue later replaces is a new
      // file rather than a stale one under the old name.
      return File('${directory.path}${Platform.pathSeparator}${face.sha256}.ttf');
    } catch (_) {
      return null;
    }
  }

  static Future<Directory> _defaultStore() async {
    final support = await getApplicationSupportDirectory();
    return Directory('${support.path}${Platform.pathSeparator}fonts');
  }

  static Future<Uint8List?> _download(Uri url) async {
    final client = HttpClient()..connectionTimeout = const Duration(seconds: 15);
    try {
      final request = await client.getUrl(url);
      final response = await request.close();
      if (response.statusCode != HttpStatus.ok) return null;
      return await consolidateHttpClientResponseBytes(response);
    } catch (_) {
      return null;
    } finally {
      client.close();
    }
  }
}
