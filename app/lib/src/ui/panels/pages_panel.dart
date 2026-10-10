import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../files.dart';
import '../../rust/api/document.dart' as doc;
import '../../rust/api/pdf_canvas.dart' as pdf;
import '../../pro.dart';
import '../../session.dart';
import '../common.dart';
import '../paywall.dart';
import '../../app/i18n.dart';

/// A menu row for one of the operations a subscription pays for, badged when
/// it is not this user's yet. Still tappable: it opens the paywall, which
/// explains itself better than a greyed-out row does.
PopupMenuItem<String> _proItem(String value, String label) =>
    PopupMenuItem<String>(
      value: value,
      child: Row(
        children: [
          Expanded(child: Text(label)),
          if (Pro.locked(ProFeature.mergeSplit))
            Padding(
              padding: EdgeInsets.only(left: 8),
              child: Badge(label: Text(t('PRO'))),
            ),
        ],
      ),
    );

/// The page manager: rotate, resize, reorder, insert, delete, duplicate, crop,
/// extract, split, import and merge.
///
/// Two kinds of call live here and the difference matters. Page insert/delete/
/// reorder/rotate/resize are *session* edits and land on the canvas undo
/// stack. Crop, duplicate, import, merge, extract and split are bytes-to-bytes
/// document operations: they take the encoded file and hand back a new one, so
/// the session is reopened around them.
class PagesPanel extends StatelessWidget {
  const PagesPanel({
    super.key,
    required this.session,
    required this.onReplaceBytes,
  });

  final PdfSession session;
  final Future<void> Function(Uint8List bytes, String reason) onReplaceBytes;

  void _apply(BuildContext context, pdf.TitanPdfCanvasEditOutcome Function() call) {
    final outcome = guardSync(context, call);
    if (outcome != null) session.applyOutcome(outcome);
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: session,
      builder: (context, _) {
        final count = session.pageCount;
        return Scaffold(
          appBar: AppBar(
            title: Text(t('Pages')),
            actions: [
              PopupMenuButton<String>(
                onSelected: (value) => _documentAction(context, value),
                itemBuilder: (context) => [
                  PopupMenuItem(
                    value: 'insert',
                    child: Text(t('Insert blank page')),
                  ),
                  _proItem('import', t('Import pages from PDF…')),
                  _proItem('merge', t('Merge another PDF…')),
                  _proItem('split', t('Split into single pages')),
                  PopupMenuItem(
                    value: 'images',
                    child: Text(t('Build PDF from images…')),
                  ),
                  PopupMenuItem(
                    value: 'export',
                    child: Text(t('Export pages as PNG…')),
                  ),
                ],
              ),
            ],
          ),
          body: GridView.builder(
            padding: const EdgeInsets.all(12),
            gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
              maxCrossAxisExtent: 180,
              childAspectRatio: 0.7,
              crossAxisSpacing: 12,
              mainAxisSpacing: 12,
            ),
            itemCount: count,
            itemBuilder: (context, index) => _PageTile(
              session: session,
              index: index,
              count: count,
              onAction: (action) => _pageAction(context, action, index),
            ),
          ),
        );
      },
    );
  }

  Future<void> _pageAction(BuildContext context, String action, int index) async {
    switch (action) {
      case 'rotate':
        _apply(
          context,
          () => pdf.rotatePdfCanvasPage(
            id: session.id,
            pageIndex: index,
            degrees: 90,
          ),
        );
      case 'delete':
        if (!await confirm(
          context,
          title: t('Delete page {n}?', {'n': index + 1}),
          confirmLabel: t('Delete'),
          destructive: true,
        )) {
          return;
        }
        if (!context.mounted) return;
        _apply(
          context,
          () => pdf.deletePdfCanvasPage(id: session.id, pageIndex: index),
        );
      case 'up':
        if (index == 0) return;
        _apply(
          context,
          () => pdf.reorderPdfCanvasPage(
            id: session.id,
            pageIndex: index,
            to: index - 1,
          ),
        );
      case 'down':
        if (index >= session.pageCount - 1) return;
        _apply(
          context,
          () => pdf.reorderPdfCanvasPage(
            id: session.id,
            pageIndex: index,
            to: index + 1,
          ),
        );
      case 'resize':
        final page = session.page(index);
        final size = await _promptSize(context, page.width, page.height);
        if (size == null || !context.mounted) return;
        _apply(
          context,
          () => pdf.resizePdfCanvasPage(
            id: session.id,
            pageIndex: index,
            width: size.width,
            height: size.height,
          ),
        );
      case 'crop':
        final page = session.page(index);
        final rect = await _promptCrop(context, page.width, page.height);
        if (rect == null || !context.mounted) return;
        final bytes = await session.bytes();
        if (!context.mounted) return;
        final cropped = await guard(
          context,
          () => doc.cropPdfPage(
            bytes: bytes,
            pageIndex: index,
            bounds: pdf.TitanPdfCanvasBounds(
              left: rect.left,
              top: rect.top,
              width: rect.width,
              height: rect.height,
            ),
            password: session.password,
          ),
        );
        if (cropped != null) await onReplaceBytes(cropped, t('Cropped page {n}', {'n': index + 1}));
      case 'duplicate':
        final bytes = await session.bytes();
        if (!context.mounted) return;
        final result = await guard(
          context,
          () => doc.duplicatePdfPage(
            bytes: bytes,
            pageIndex: index,
            at: index + 1,
            password: session.password,
          ),
        );
        if (result != null) {
          await onReplaceBytes(result, t('Duplicated page {n}', {'n': index + 1}));
        }
      case 'extract':
        if (!await requirePro(context, ProFeature.mergeSplit)) return;
        if (!context.mounted) return;
        final bytes = await session.bytes();
        if (!context.mounted) return;
        final result = await guard(
          context,
          () => doc.extractPdfPages(bytes: bytes, pages: [index]),
        );
        if (result != null) {
          await Files.save('page-${index + 1}.pdf', result);
        }
    }
  }

  Future<void> _documentAction(BuildContext context, String action) async {
    // Combining documents and pulling pages out of them is what the
    // subscription calls "Merge, split & extract"; the rest of this panel ,
    // rotating, reordering, deleting, cropping: is free.
    const gated = {'import', 'merge', 'split'};
    if (gated.contains(action)) {
      if (!await requirePro(context, ProFeature.mergeSplit)) return;
      if (!context.mounted) return;
    }
    switch (action) {
      case 'insert':
        final size = await _promptSize(context, 595.28, 841.89);
        if (size == null || !context.mounted) return;
        _apply(
          context,
          () => pdf.addPdfCanvasPage(
            id: session.id,
            at: session.pageCount,
            width: size.width,
            height: size.height,
          ),
        );
      case 'import':
        final source = await Files.pickPdf();
        if (source == null || !context.mounted) return;
        final target = await session.bytes();
        if (!context.mounted) return;
        final pageNumbers = await promptText(
          context,
          title: t('Which pages?'),
          hint: t('1,3,5-7, or blank for all'),
        );
        if (!context.mounted) return;
        // Opening the source is how its page count is known; rendering it to
        // count would draw every page to throw the pixels away.
        final probe = await guard(
          context,
          () => PdfSession.open(source.bytes, source.name),
        );
        final total = probe?.pageCount ?? 0;
        probe?.dispose();
        final pages = _parsePages(pageNumbers, total);
        if (!context.mounted) return;
        final merged = await guard(
          context,
          () => doc.importPdfPages(
            targetBytes: target,
            sourceBytes: source.bytes,
            sourcePages: pages,
            at: session.pageCount,
            targetPassword: session.password,
          ),
        );
        if (merged != null) {
          await onReplaceBytes(merged, tn('Imported {n} page', 'Imported {n} pages', pages.length));
        }
      case 'merge':
        final other = await Files.pickPdf();
        if (other == null || !context.mounted) return;
        final mine = await session.bytes();
        if (!context.mounted) return;
        final merged = await guard(
          context,
          () => doc.mergePdfDocuments(
            documents: [
              doc.TitanPdfInput(bytes: mine, password: session.password),
              doc.TitanPdfInput(bytes: other.bytes),
            ],
          ),
        );
        if (merged != null) {
          await onReplaceBytes(merged, t('Merged {name}', {'name': other.name}));
        }
      case 'split':
        final bytes = await session.bytes();
        if (!context.mounted) return;
        final parts = await guard(
          context,
          () => doc.splitPdfPages(bytes: bytes),
        );
        if (parts == null) return;
        for (var index = 0; index < parts.length; index++) {
          final saved = await Files.save('page-${index + 1}.pdf', parts[index]);
          if (saved == null) break;
        }
      case 'export':
        // Pages as pictures, for a slide, a chat, anywhere a PDF is the wrong
        // thing to send. Rendered at 2×, which is a readable page on a phone
        // screen without being a file nobody can email.
        final source = await session.bytes();
        if (!context.mounted) return;
        final images = await guard(
          context,
          () => pdf.pdfPagesToImages(bytes: source, scale: 2),
        );
        if (images == null) return;
        final stem = session.fileName.replaceAll(
          RegExp(r'\.pdf$', caseSensitive: false),
          '',
        );
        for (var index = 0; index < images.length; index++) {
          final saved = await Files.save(
            '$stem-${index + 1}.png',
            images[index],
            mimeType: 'image/png',
            extension: 'png',
          );
          // Cancelling one is cancelling the export, not skipping a page.
          if (saved == null) break;
        }
      case 'images':
        final images = await Files.pickImages();
        if (images.isEmpty || !context.mounted) return;
        final built = await guard(
          context,
          () => doc.imagesToPdfDocument(
            images: [for (final image in images) image.bytes],
            options: const doc.TitanPdfImageDocumentOptions(
              dpi: 150,
              margin: 0,
            ),
          ),
        );
        if (built != null) {
          await onReplaceBytes(built.bytes, tn('Built from {n} image', 'Built from {n} images', images.length));
        }
    }
  }

  static List<int> _parsePages(String? spec, int total) {
    if (spec == null || spec.trim().isEmpty) {
      return [for (var index = 0; index < total; index++) index];
    }
    final pages = <int>[];
    for (final part in spec.split(',')) {
      final range = part.split('-');
      if (range.length == 2) {
        final from = int.tryParse(range[0].trim());
        final to = int.tryParse(range[1].trim());
        if (from != null && to != null) {
          for (var page = from; page <= to; page++) {
            pages.add(page - 1);
          }
        }
      } else {
        final page = int.tryParse(part.trim());
        if (page != null) pages.add(page - 1);
      }
    }
    return pages.where((page) => page >= 0).toList();
  }

  static Future<Size?> _promptSize(
    BuildContext context,
    double width,
    double height,
  ) async {
    final text = await promptText(
      context,
      title: t('Page size in points'),
      initial: '${width.toStringAsFixed(0)}x${height.toStringAsFixed(0)}',
      hint: t('A4 is 595x842'),
    );
    if (text == null) return null;
    final parts = text.toLowerCase().split('x');
    if (parts.length != 2) return null;
    final parsedWidth = double.tryParse(parts[0].trim());
    final parsedHeight = double.tryParse(parts[1].trim());
    if (parsedWidth == null || parsedHeight == null) return null;
    return Size(parsedWidth, parsedHeight);
  }

  static Future<Rect?> _promptCrop(
    BuildContext context,
    double width,
    double height,
  ) async {
    final text = await promptText(
      context,
      title: t('Crop box'),
      initial: '0,0,${width.toStringAsFixed(0)},${height.toStringAsFixed(0)}',
      hint: t('left,top,width,height in points'),
    );
    if (text == null) return null;
    final parts = text.split(',').map((part) => double.tryParse(part.trim())).toList();
    if (parts.length != 4 || parts.any((value) => value == null)) return null;
    return Rect.fromLTWH(parts[0]!, parts[1]!, parts[2]!, parts[3]!);
  }
}

class _PageTile extends StatelessWidget {
  const _PageTile({
    required this.session,
    required this.index,
    required this.count,
    required this.onAction,
  });

  final PdfSession session;
  final int index;
  final int count;
  final ValueChanged<String> onAction;

  @override
  Widget build(BuildContext context) {
    final page = session.page(index);
    return Card(
      clipBehavior: Clip.antiAlias,
      child: Column(
        children: [
          Expanded(
            child: FutureBuilder<Uint8List>(
              future: session.render(index, 0.35),
              builder: (context, snapshot) => snapshot.hasData
                  ? Image.memory(snapshot.data!, fit: BoxFit.contain)
                  : const Center(
                      child: SizedBox(
                        width: 20,
                        height: 20,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      ),
                    ),
            ),
          ),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Padding(
                padding: const EdgeInsets.only(left: 8),
                child: Text(
                  '${index + 1}'
                  '${page.needsOcr ? ' · ${t('Scan')}' : ''}',
                  style: Theme.of(context).textTheme.labelMedium,
                ),
              ),
              PopupMenuButton<String>(
                onSelected: onAction,
                itemBuilder: (context) => [
                  PopupMenuItem(value: 'rotate', child: Text(t('Rotate 90°'))),
                  PopupMenuItem(value: 'resize', child: Text(t('Resize…'))),
                  PopupMenuItem(value: 'crop', child: Text(t('Crop…'))),
                  PopupMenuItem(value: 'duplicate', child: Text(t('Duplicate'))),
                  _proItem('extract', t('Extract to file')),
                  if (index > 0)
                    PopupMenuItem(value: 'up', child: Text(t('Move up'))),
                  if (index < count - 1)
                    PopupMenuItem(value: 'down', child: Text(t('Move down'))),
                  PopupMenuItem(value: 'delete', child: Text(t('Delete'))),
                ],
              ),
            ],
          ),
        ],
      ),
    );
  }
}
