import 'package:file_picker/file_picker.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// Platform file access. The host owns it entirely: Rust is handed bytes and
/// hands bytes back, and never sees a path or a SAF `Uri`.
class PickedFile {
  const PickedFile(this.name, this.bytes);
  final String name;
  final Uint8List bytes;
}

class Files {
  static const _host = MethodChannel('one_pdf/host_files');
  static const _hostEvents = EventChannel('one_pdf/host_files_events');

  static Future<PickedFile?> pickPdf() => _pickOne(const ['pdf']);

  static Future<PickedFile?> pickImage() =>
      _pickOne(const ['png', 'jpg', 'jpeg']);

  static Future<PickedFile?> pickFont() => _pickOne(const ['ttf', 'otf']);

  /// A signing identity, as a certificate authority hands one over.
  ///
  /// Both spellings of PKCS#12 are offered because both are in use: Windows
  /// writes `.pfx`, everything else writes `.p12`, and they are the same
  /// format. A user whose file is named the way their bank named it should not
  /// have to rename it to open it.
  static Future<PickedFile?> pickCertificate() =>
      _pickOne(const ['p12', 'pfx']);

  /// The formats the engine can author a PDF from.
  static Future<PickedFile?> pickText() =>
      _pickOne(const ['txt', 'text', 'md', 'markdown']);

  static Future<List<PickedFile>> pickImages() =>
      _pick(const ['png', 'jpg', 'jpeg']);

  /// Files of the given kinds; several when [multiple].
  static Future<List<PickedFile>> pick(
    List<String> extensions, {
    bool multiple = false,
  }) async {
    if (!multiple) {
      final file = await FilePicker.pickFile(
        type: FileType.custom,
        allowedExtensions: extensions,
      );
      return [if (file != null) PickedFile(file.name, await file.readAsBytes())];
    }
    final files = await FilePicker.pickFiles(
      type: FileType.custom,
      allowedExtensions: extensions,
    );
    return [
      for (final file in files) PickedFile(file.name, await file.readAsBytes()),
    ];
  }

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
  /// happened and null when they cancelled: the caller must not clear the
  /// dirty flag on null.
  ///
  /// Defaults to a PDF because almost everything here is one; pages exported as
  /// images are the exception, and a picker offering to save a PNG as `.pdf`
  /// would be worse than one that asks.
  static Future<String?> save(
    String fileName,
    Uint8List bytes, {
    String mimeType = 'application/pdf',
    String extension = 'pdf',
  }) async {
    final uri = await FilePicker.saveFile(
      fileName: fileName,
      bytes: bytes,
      mimeType: mimeType,
      type: FileType.custom,
      allowedExtensions: [extension],
    );
    return uri?.toString();
  }

  // ------------------------------------------------------- other apps' files

  /// The document this launch was started with, if any.
  ///
  /// Someone tapping a PDF in Files or Gmail chose this app to open it; the
  /// intent that carried it is read by `HostFilesChannel` and held until this
  /// is called. Consumed once: a second call returns null.
  static Future<PickedFile?> incoming() async {
    try {
      final result = await _host.invokeMapMethod<String, Object?>(
        'takeIncoming',
      );
      return _asPickedFile(result);
    } on PlatformException catch (error) {
      debugPrint('Incoming document unavailable: ${error.message}');
      return null;
    } on MissingPluginException {
      // Host-side channel, so it does not exist under `flutter test`.
      return null;
    }
  }

  /// Documents sent to a session that is already running.
  static Stream<PickedFile> get incomingStream => _hostEvents
      .receiveBroadcastStream()
      .map((event) => _asPickedFile((event as Map?)?.cast<String, Object?>()))
      .where((file) => file != null)
      .cast<PickedFile>();

  /// Hand a copy to another app through the system share sheet.
  ///
  /// A copy, deliberately: the file goes to a cache directory the host sweeps
  /// daily, and what the user sends elsewhere is never the working document.
  static Future<bool> share(String fileName, Uint8List bytes) async {
    try {
      final shared = await _host.invokeMethod<bool>('share', {
        'fileName': fileName,
        'bytes': bytes,
      });
      return shared ?? false;
    } on PlatformException catch (error) {
      debugPrint('Share failed: ${error.message}');
      return false;
    } on MissingPluginException {
      return false;
    }
  }

  static PickedFile? _asPickedFile(Map<String, Object?>? map) {
    if (map == null) return null;
    final name = map['name'];
    final bytes = map['bytes'];
    if (name is! String || bytes is! Uint8List) return null;
    return PickedFile(name, bytes);
  }
}
