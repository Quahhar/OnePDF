import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

import 'rust/api/pdf_canvas.dart' as pdf;

/// Hand the engine the fonts text falls back on, where it reads none of the
/// device's own: everywhere but Android, which lists its fonts for the engine
/// to read (`SystemFonts::discover`).
///
/// They are the web's set (`OnePDFWeb/web/public/fonts`, the same manifest),
/// so a converted Word file or a typed ₦ draws as it does on the site. Without
/// them an iPhone has nothing to draw new text in. The files are copied out of
/// the app once, since the engine reads a face from disk when a character
/// first needs it. Must run before any document is opened.
Future<void> installFallbackFonts() async {
  if (Platform.isAndroid) return;
  try {
    final manifest =
        jsonDecode(await rootBundle.loadString('assets/fallback/manifest.json'))
            as Map<String, dynamic>;
    final support = await getApplicationSupportDirectory();
    final directory = Directory('${support.path}${Platform.pathSeparator}fallback-fonts');
    await directory.create(recursive: true);
    final faces = <pdf.TitanFallbackFace>[];
    for (final face in manifest['faces'] as List<dynamic>) {
      final entry = face as Map<String, dynamic>;
      final name = entry['file'] as String;
      final file = File('${directory.path}${Platform.pathSeparator}$name');
      if (!await file.exists()) {
        final bytes = await rootBundle.load('assets/fallback/$name');
        // Written beside and renamed, so a copy cut short is never read.
        final partial = File('${file.path}.part');
        await partial.writeAsBytes(bytes.buffer.asUint8List(), flush: true);
        await partial.rename(file.path);
      }
      faces.add(
        pdf.TitanFallbackFace(
          path: file.path,
          index: (entry['index'] as num?)?.toInt() ?? 0,
          languages: [for (final l in entry['languages'] as List<dynamic>? ?? []) l as String],
        ),
      );
    }
    pdf.installFallbackFonts(faces: faces);
  } catch (error) {
    // Documents still open and their own fonts still draw; only new text in
    // letters they lack is refused, as before.
    debugPrint('Fallback fonts not installed: $error');
  }
}
