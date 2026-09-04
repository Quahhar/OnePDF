import 'package:flutter/material.dart';

import '../files.dart';
import '../rust/api/document.dart' as doc;
import '../session.dart';
import 'common.dart';
import 'editor_screen.dart';
import 'settings_screen.dart';

/// The opening screen: open a file, start a blank one, or build one from
/// images.
class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  bool _busy = false;

  /// The editor owns the session from here — it may swap it for another when a
  /// bytes-to-bytes operation rewrites the document, so this screen must not
  /// hold on to the one it opened.
  Future<void> _openEditor(PdfSession session) => Navigator.of(context).push(
    MaterialPageRoute(builder: (context) => EditorScreen(session: session)),
  );

  Future<void> _open() async {
    final picked = await Files.pickPdf();
    if (picked == null || !mounted) return;
    setState(() => _busy = true);

    var session = await guard(
      context,
      () => PdfSession.open(picked.bytes, picked.name),
    );

    // A protected file needs the password before it will decode.
    if (session == null && mounted) {
      final password = await promptText(
        context,
        title: 'Password',
        hint: 'This document is protected',
      );
      if (password != null && password.isNotEmpty && mounted) {
        session = await guard(
          context,
          () => PdfSession.open(picked.bytes, picked.name, password: password),
        );
      }
    }

    if (!mounted) return;
    setState(() => _busy = false);
    if (session != null) await _openEditor(session);
  }

  Future<void> _blank() async {
    setState(() => _busy = true);
    final id = doc.newDocument(format: doc.TitanFormat.pdf);
    final encoded = await guard(context, () => doc.encodeDocument(id: id));
    await doc.closeDocument(id: id);
    if (encoded == null || !mounted) {
      setState(() => _busy = false);
      return;
    }
    final session = await guard(
      context,
      () => PdfSession.open(encoded.bytes, 'Untitled.pdf'),
    );
    if (!mounted) return;
    setState(() => _busy = false);
    if (session != null) await _openEditor(session);
  }

  Future<void> _fromImages() async {
    final images = await Files.pickImages();
    if (images.isEmpty || !mounted) return;
    setState(() => _busy = true);
    final built = await guard(
      context,
      () => doc.imagesToPdfDocument(
        images: [for (final image in images) image.bytes],
        options: const doc.TitanPdfImageDocumentOptions(dpi: 150, margin: 0),
      ),
    );
    if (built == null || !mounted) {
      setState(() => _busy = false);
      return;
    }
    final session = await guard(
      context,
      () => PdfSession.open(built.bytes, 'Scanned.pdf'),
    );
    if (!mounted) return;
    setState(() => _busy = false);
    if (session != null) await _openEditor(session);
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Scaffold(
      appBar: AppBar(
        title: const Text('OnePDF'),
        actions: [
          IconButton(
            icon: const Icon(Icons.settings_outlined),
            onPressed: () => Navigator.of(context).push(
              MaterialPageRoute(builder: (context) => const SettingsScreen()),
            ),
          ),
        ],
      ),
      body: _busy
          ? const Center(child: CircularProgressIndicator())
          : Center(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 440),
                child: ListView(
                  shrinkWrap: true,
                  padding: const EdgeInsets.all(24),
                  children: [
                    Icon(
                      Icons.picture_as_pdf_outlined,
                      size: 72,
                      color: scheme.primary,
                    ),
                    const SizedBox(height: 12),
                    Text(
                      'Edit PDFs on your device',
                      textAlign: TextAlign.center,
                      style: Theme.of(context).textTheme.headlineSmall,
                    ),
                    const SizedBox(height: 6),
                    Text(
                      'Text, images, comments, forms, pages and protection — '
                      'nothing is uploaded to edit it.',
                      textAlign: TextAlign.center,
                      style: Theme.of(context).textTheme.bodyMedium,
                    ),
                    const SizedBox(height: 32),
                    FilledButton.icon(
                      onPressed: _open,
                      icon: const Icon(Icons.folder_open),
                      label: const Text('Open a PDF'),
                      style: FilledButton.styleFrom(
                        minimumSize: const Size.fromHeight(52),
                      ),
                    ),
                    const SizedBox(height: 12),
                    OutlinedButton.icon(
                      onPressed: _blank,
                      icon: const Icon(Icons.note_add_outlined),
                      label: const Text('Start a blank document'),
                      style: OutlinedButton.styleFrom(
                        minimumSize: const Size.fromHeight(52),
                      ),
                    ),
                    const SizedBox(height: 12),
                    OutlinedButton.icon(
                      onPressed: _fromImages,
                      icon: const Icon(Icons.photo_library_outlined),
                      label: const Text('Build one from images'),
                      style: OutlinedButton.styleFrom(
                        minimumSize: const Size.fromHeight(52),
                      ),
                    ),
                  ],
                ),
              ),
            ),
    );
  }
}
