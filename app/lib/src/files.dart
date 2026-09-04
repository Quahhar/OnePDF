import 'dart:typed_data';

import 'package:file_picker/file_picker.dart';

/// Platform file access. The host owns it entirely: Rust is handed bytes and
/// hands bytes back, and never sees a path or a SAF `Uri`.
class PickedFile {
  const PickedFile(this.name, this.bytes);
  final String name;
  final Uint8List bytes;
}

class Files {
  static Future<PickedFile?> pickPdf() => _pickOne(const ['pdf']);

  static Future<PickedFile?> pickImage() =>
      _pickOne(const ['png', 'jpg', 'jpeg']);

  static Future<PickedFile?> pickFont() => _pickOne(const ['ttf', 'otf']);

  static Future<List<PickedFile>> pickImages() =>
      _pick(const ['png', 'jpg', 'jpeg']);

  static Future<PickedFile?> _pickOne(List<String> extensions) async {
    final files = await _pick(extensions);
    return files.isEmpty ? null : files.first;
  }

  static Future<List<PickedFile>> _pick(List<String> extensions) async {
    final files = await FilePicker.pickFiles(
      type: FileType.custom,
      allowedExtensions: extensions,
    );
    return [
      for (final file in files) PickedFile(file.name, await file.readAsBytes()),
    ];
  }

  /// Write bytes wherever the user chooses. Returns the location when the write
  /// happened and null when they cancelled — the caller must not clear the
  /// dirty flag on null.
  static Future<String?> save(String fileName, Uint8List bytes) async {
    final uri = await FilePicker.saveFile(
      fileName: fileName,
      bytes: bytes,
      mimeType: 'application/pdf',
      type: FileType.custom,
      allowedExtensions: const ['pdf'],
    );
    return uri?.toString();
  }
}
