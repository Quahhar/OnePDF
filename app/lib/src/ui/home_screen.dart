import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../files.dart';
import '../recents.dart';
import '../recovery.dart';
import '../rust/api/document.dart' as doc;
import '../session.dart';
import 'common.dart';
import 'editor_screen.dart';
import 'settings_screen.dart';

/// The opening screen: what you had open last, and the three ways to start
/// something new.
class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  bool _busy = false;
  StreamSubscription<PickedFile>? _incoming;

  /// Above this, a document is refused rather than opened.
  ///
  /// An open document is held three times over — the source bytes, the
  /// re-encode a render needs, and the page image cache — so the ceiling is
  /// well under the heap even with `largeHeap`. Refusing with a sentence beats
  /// being killed by the OS halfway through, which is what used to happen.
  static const _maxDocumentBytes = 128 * 1024 * 1024;

  @override
  void initState() {
    super.initState();
    Recents.instance.addListener(_onRecents);
    Recents.instance.load();
    Recovery.instance.addListener(_onRecents);
    Recovery.instance.load();
    // A document the launch was started with — someone tapped a PDF in Files
    // or Gmail and picked this app — and then any sent while we run.
    unawaited(_takeIncoming());
    _incoming = Files.incomingStream.listen(
      (file) => _openBytes(file.bytes, file.name),
      onError: (Object error) => debugPrint('Incoming stream failed: $error'),
    );
  }

  @override
  void dispose() {
    _incoming?.cancel();
    Recents.instance.removeListener(_onRecents);
    Recovery.instance.removeListener(_onRecents);
    super.dispose();
  }

  void _onRecents() {
    if (mounted) setState(() {});
  }

  Future<void> _takeIncoming() async {
    final file = await Files.incoming();
    if (file == null || !mounted) return;
    await _openBytes(file.bytes, file.name);
  }

  /// The editor owns the session from here — it may swap it for another when a
  /// bytes-to-bytes operation rewrites the document, so this screen must not
  /// hold on to the one it opened.
  ///
  /// Anything already open is closed first: a document arriving from another
  /// app while the editor is up should replace what is there, not stack a
  /// second editor on top of it.
  Future<void> _openEditor(PdfSession session, {String? recoveredFrom}) async {
    final navigator = Navigator.of(context);
    navigator.popUntil((route) => route.isFirst);
    await navigator.push(
      MaterialPageRoute(
        builder: (context) =>
            EditorScreen(session: session, recoveredFrom: recoveredFrom),
      ),
    );
  }

  /// Open bytes, asking for a password if the file turns out to need one.
  ///
  /// Every route into the editor comes through here — the picker, an intent
  /// from another app, and a row in the recents list — so a protected document
  /// behaves the same way whichever way it arrived.
  Future<void> _openBytes(
    Uint8List bytes,
    String name, {
    String? recoveredFrom,
  }) async {
    if (bytes.length > _maxDocumentBytes) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(
            '$name is ${formatByteCount(bytes.length)}. OnePDF opens documents '
            'up to ${formatByteCount(_maxDocumentBytes)} — a larger one would '
            'run this device out of memory partway through.',
          ),
          duration: const Duration(seconds: 8),
        ),
      );
      return;
    }
    setState(() => _busy = true);

    var session = await guard(context, () => PdfSession.open(bytes, name));

    if (session == null && mounted) {
      final password = await promptText(
        context,
        title: 'Password',
        hint: 'This document is protected',
      );
      if (password != null && password.isNotEmpty && mounted) {
        session = await guard(
          context,
          () => PdfSession.open(bytes, name, password: password),
        );
      }
    }

    if (!mounted) return;
    setState(() => _busy = false);
    if (session == null) return;
    unawaited(
      Recents.instance.remember(name, bytes, pageCount: session.pageCount),
    );
    await _openEditor(session, recoveredFrom: recoveredFrom);
  }

  Future<void> _open() async {
    final picked = await Files.pickPdf();
    if (picked == null || !mounted) return;
    await _openBytes(picked.bytes, picked.name);
  }

  Future<void> _restore(RecoverySnapshot snapshot) async {
    setState(() => _busy = true);
    final bytes = await Recovery.instance.restore(snapshot);
    if (!mounted) return;
    setState(() => _busy = false);
    if (bytes == null) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: Text(
            'That snapshot did not survive intact, so it has been discarded '
            'rather than opened as your work.',
          ),
          duration: Duration(seconds: 6),
        ),
      );
      return;
    }
    // The snapshot is deliberately *not* discarded here. The editor adopts it
    // and keeps it until a real save supersedes it, so work that is restored
    // and then closed again is still there on the next launch.
    await _openBytes(bytes, snapshot.name, recoveredFrom: snapshot.id);
  }

  Future<void> _discardRecovery(RecoverySnapshot snapshot) async {
    if (!await confirm(
      context,
      title: 'Discard recovered work?',
      message:
          '${snapshot.name}, from ${formatWhen(snapshot.takenAt)}, is deleted '
          'from this device.',
      confirmLabel: 'Discard',
      destructive: true,
    )) {
      return;
    }
    await Recovery.instance.discard(snapshot);
  }

  Future<void> _openRecent(RecentDocument entry) async {
    setState(() => _busy = true);
    final bytes = await Recents.instance.read(entry);
    if (!mounted) return;
    setState(() => _busy = false);
    if (bytes == null) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: Text('That copy is no longer on this device.'),
        ),
      );
      return;
    }
    await _openBytes(bytes, entry.name);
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

  /// Turn a text or Markdown file into a PDF.
  ///
  /// The engine has authored PDFs from both since it arrived — `codec::markdown`
  /// and `codec::plain` exist precisely so a document can be written into one —
  /// and the app had no way to ask for it.
  Future<void> _fromText() async {
    final picked = await Files.pickText();
    if (picked == null || !mounted) return;
    setState(() => _busy = true);

    final markdown = RegExp(
      r'\.(md|markdown)$',
      caseSensitive: false,
    ).hasMatch(picked.name);
    final format = markdown ? doc.TitanFormat.markdown : doc.TitanFormat.plainText;

    var converted = await guard(
      context,
      () => doc.convertDocumentToPdf(bytes: picked.bytes, from: format),
    );
    if (converted == null || !mounted) {
      setState(() => _busy = false);
      return;
    }

    // A conversion is the one operation the engine is allowed to drop things
    // in, so it says what it dropped. Most of those notes are a character the
    // built-in encoding cannot draw, which an embedded font fixes — so offer
    // that rather than only reporting the loss.
    if (converted.notes.isNotEmpty) {
      setState(() => _busy = false);
      final retry = await _showConversionNotes(converted.notes);
      if (!mounted) return;
      if (retry) {
        final font = await Files.pickFont();
        if (font != null && mounted) {
          setState(() => _busy = true);
          converted =
              await guard(
                context,
                () => doc.convertDocumentToPdf(
                  bytes: picked.bytes,
                  from: format,
                  fontBytes: font.bytes,
                ),
              ) ??
              converted;
        }
      }
      if (!mounted) return;
      setState(() => _busy = true);
    }

    final name = picked.name.replaceAll(RegExp(r'\.[^.]+$'), '');
    setState(() => _busy = false);
    await _openBytes(converted.bytes, '$name.pdf');
  }

  /// Show what the conversion could not carry. Returns whether to try again
  /// with an embedded font.
  Future<bool> _showConversionNotes(List<String> notes) async {
    final retry = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Some of it did not survive the conversion'),
        content: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              for (final note in notes)
                ListTile(
                  dense: true,
                  contentPadding: EdgeInsets.zero,
                  leading: const Icon(Icons.info_outline, size: 18),
                  title: Text(note),
                ),
              const SizedBox(height: 8),
              const Text(
                'A font that can draw the missing characters usually fixes '
                'this. It is embedded in the PDF, so it travels with it.',
                style: TextStyle(fontSize: 12),
              ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Use it as it is'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Choose a font'),
          ),
        ],
      ),
    );
    return retry ?? false;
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
    final recents = Recents.instance.entries;
    final recovered = Recovery.instance.pending;
    return Scaffold(
      appBar: AppBar(
        title: const Text('OnePDF'),
        actions: [
          IconButton(
            icon: const Icon(Icons.settings_outlined),
            tooltip: 'Settings',
            onPressed: () => Navigator.of(context).push(
              MaterialPageRoute(builder: (context) => const SettingsScreen()),
            ),
          ),
        ],
      ),
      body: _busy
          ? const Center(child: CircularProgressIndicator())
          : Column(
              children: [
                if (recovered.isNotEmpty)
                  _RecoveryBanner(
                    snapshots: recovered,
                    onRestore: _restore,
                    onDiscard: _discardRecovery,
                  ),
                Expanded(
                  child: recents.isEmpty
                      ? _WelcomePane(
                          onOpen: _open,
                          onBlank: _blank,
                          onFromImages: _fromImages,
                          onFromText: _fromText,
                        )
                      : _RecentsPane(
                          entries: recents,
                          onOpen: _open,
                          onBlank: _blank,
                          onFromImages: _fromImages,
                          onFromText: _fromText,
                          onOpenRecent: _openRecent,
                          onForget: Recents.instance.forget,
                        ),
                ),
              ],
            ),
    );
  }
}

/// Work the app was holding when it stopped.
///
/// At the top of the home screen rather than in a dialog on launch: it is the
/// first thing anyone sees, it does not block someone who opened the app to
/// read something else, and it is still there on the next launch if they are
/// not ready to decide. A modal would fail all three, and would be flatly
/// wrong when the app was started by another app handing it a document.
class _RecoveryBanner extends StatelessWidget {
  const _RecoveryBanner({
    required this.snapshots,
    required this.onRestore,
    required this.onDiscard,
  });

  final List<RecoverySnapshot> snapshots;
  final ValueChanged<RecoverySnapshot> onRestore;
  final ValueChanged<RecoverySnapshot> onDiscard;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Material(
      color: scheme.tertiaryContainer,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
            child: Row(
              children: [
                Icon(Icons.restore_page_outlined, color: scheme.onTertiaryContainer),
                const SizedBox(width: 12),
                Expanded(
                  child: Text(
                    snapshots.length == 1
                        ? 'OnePDF closed with unsaved work'
                        : 'OnePDF closed with unsaved work in '
                              '${snapshots.length} documents',
                    style: Theme.of(context).textTheme.titleSmall?.copyWith(
                      color: scheme.onTertiaryContainer,
                    ),
                  ),
                ),
              ],
            ),
          ),
          for (final snapshot in snapshots)
            ListTile(
              dense: true,
              title: Text(
                snapshot.name,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(color: scheme.onTertiaryContainer),
              ),
              subtitle: Text(
                'from ${formatWhen(snapshot.takenAt)} · '
                '${formatByteCount(snapshot.sizeBytes)}',
                style: TextStyle(color: scheme.onTertiaryContainer),
              ),
              trailing: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  TextButton(
                    onPressed: () => onDiscard(snapshot),
                    child: const Text('Discard'),
                  ),
                  const SizedBox(width: 4),
                  FilledButton(
                    onPressed: () => onRestore(snapshot),
                    child: const Text('Restore'),
                  ),
                ],
              ),
            ),
          const SizedBox(height: 8),
        ],
      ),
    );
  }
}

/// The first run, and every run after the list has been cleared.
class _WelcomePane extends StatelessWidget {
  const _WelcomePane({
    required this.onOpen,
    required this.onBlank,
    required this.onFromImages,
    required this.onFromText,
  });

  final VoidCallback onOpen;
  final VoidCallback onBlank;
  final VoidCallback onFromImages;
  final VoidCallback onFromText;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Center(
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
              onPressed: onOpen,
              icon: const Icon(Icons.folder_open),
              label: const Text('Open a PDF'),
              style: FilledButton.styleFrom(
                minimumSize: const Size.fromHeight(52),
              ),
            ),
            const SizedBox(height: 12),
            OutlinedButton.icon(
              onPressed: onBlank,
              icon: const Icon(Icons.note_add_outlined),
              label: const Text('Start a blank document'),
              style: OutlinedButton.styleFrom(
                minimumSize: const Size.fromHeight(52),
              ),
            ),
            const SizedBox(height: 12),
            OutlinedButton.icon(
              onPressed: onFromImages,
              icon: const Icon(Icons.photo_library_outlined),
              label: const Text('Build one from images'),
              style: OutlinedButton.styleFrom(
                minimumSize: const Size.fromHeight(52),
              ),
            ),
            const SizedBox(height: 12),
            OutlinedButton.icon(
              onPressed: onFromText,
              icon: const Icon(Icons.article_outlined),
              label: const Text('Build one from text or Markdown'),
              style: OutlinedButton.styleFrom(
                minimumSize: const Size.fromHeight(52),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Home once there is something to come back to.
class _RecentsPane extends StatelessWidget {
  const _RecentsPane({
    required this.entries,
    required this.onOpen,
    required this.onBlank,
    required this.onFromImages,
    required this.onFromText,
    required this.onOpenRecent,
    required this.onForget,
  });

  final List<RecentDocument> entries;
  final VoidCallback onOpen;
  final VoidCallback onBlank;
  final VoidCallback onFromImages;
  final VoidCallback onFromText;
  final ValueChanged<RecentDocument> onOpenRecent;
  final ValueChanged<RecentDocument> onForget;

  @override
  Widget build(BuildContext context) {
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 560),
        child: ListView(
          padding: const EdgeInsets.only(bottom: 24),
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 16, 16, 0),
              child: Column(
                children: [
                  FilledButton.icon(
                    onPressed: onOpen,
                    icon: const Icon(Icons.folder_open),
                    label: const Text('Open a PDF'),
                    style: FilledButton.styleFrom(
                      minimumSize: const Size.fromHeight(48),
                    ),
                  ),
                  const SizedBox(height: 8),
                  Row(
                    children: [
                      Expanded(
                        child: OutlinedButton.icon(
                          onPressed: onBlank,
                          icon: const Icon(Icons.note_add_outlined, size: 18),
                          label: const Text('Blank'),
                          style: OutlinedButton.styleFrom(
                            minimumSize: const Size.fromHeight(44),
                          ),
                        ),
                      ),
                      const SizedBox(width: 8),
                      Expanded(
                        child: OutlinedButton.icon(
                          onPressed: onFromImages,
                          icon: const Icon(
                            Icons.photo_library_outlined,
                            size: 18,
                          ),
                          label: const Text('Images'),
                          style: OutlinedButton.styleFrom(
                            minimumSize: const Size.fromHeight(44),
                          ),
                        ),
                      ),
                      const SizedBox(width: 8),
                      Expanded(
                        child: OutlinedButton.icon(
                          onPressed: onFromText,
                          icon: const Icon(Icons.article_outlined, size: 18),
                          label: const Text('Text'),
                          style: OutlinedButton.styleFrom(
                            minimumSize: const Size.fromHeight(44),
                          ),
                        ),
                      ),
                    ],
                  ),
                ],
              ),
            ),
            const SectionHeader('Recent'),
            for (final entry in entries)
              ListTile(
                leading: const Icon(Icons.picture_as_pdf_outlined),
                title: Text(entry.name, overflow: TextOverflow.ellipsis),
                subtitle: Text(_subtitle(entry)),
                trailing: IconButton(
                  icon: const Icon(Icons.close, size: 18),
                  tooltip: 'Remove from recents',
                  onPressed: () => onForget(entry),
                ),
                onTap: () => onOpenRecent(entry),
              ),
          ],
        ),
      ),
    );
  }

  static String _subtitle(RecentDocument entry) {
    final pages = entry.pageCount > 0
        ? '${entry.pageCount} page${entry.pageCount == 1 ? "" : "s"} · '
        : '';
    return '$pages${formatByteCount(entry.sizeBytes)} · '
        '${formatWhen(entry.openedAt)}';
  }
}
