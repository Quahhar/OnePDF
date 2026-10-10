import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../files.dart';
import '../../rust/api/document.dart' as doc;
import '../../rust/api/pdf_canvas.dart' as pdf;
import '../../session.dart';
import '../common.dart';
import '../../app/i18n.dart';

/// Document-wide decoration and clean-up: watermarks, headers and footers,
/// page numbers, backgrounds, flattening and optimisation.
class DocumentPanel extends StatefulWidget {
  const DocumentPanel({
    super.key,
    required this.session,
    required this.onReplaceBytes,
  });

  final PdfSession session;
  final Future<void> Function(Uint8List bytes, String reason) onReplaceBytes;

  @override
  State<DocumentPanel> createState() => _DocumentPanelState();
}

class _DocumentPanelState extends State<DocumentPanel> {
  Color _color = const Color(0xFF9E9E9E);
  doc.TitanPdfMetadata? _metadata;
  double _opacity = 0.3;

  List<int> get _allPages => [
    for (var index = 0; index < widget.session.pageCount; index++) index,
  ];

  void _apply(pdf.TitanPdfDocumentEditOutcome Function() call, String success) {
    final outcome = guardSync(context, call, success: success);
    if (outcome != null) widget.session.applyDocumentEdit(outcome);
    setState(() {});
  }

  @override
  void initState() {
    super.initState();
    _loadMetadata();
  }

  Future<void> _loadMetadata() async {
    final bytes = await widget.session.bytes();
    if (!mounted) return;
    final metadata = await guard(
      context,
      () => doc.pdfDocumentMetadata(
        bytes: bytes,
        password: widget.session.password,
      ),
    );
    if (mounted) setState(() => _metadata = metadata);
  }

  /// Edit one metadata field.
  ///
  /// Only the field touched is sent. Everything else is left absent in the
  /// edit, which is what tells the engine to leave it alone: sending the
  /// whole record back would rewrite fields the user never opened, and would
  /// clear any the engine models and the document uses differently.
  Future<void> _editField(
    String label,
    String? current,
    doc.TitanPdfMetadataEdit Function(String value) build,
  ) async {
    final typed = await promptText(
      context,
      title: label,
      initial: current ?? '',
      hint: t('blank to remove'),
    );
    if (typed == null || !mounted) return;
    // An edit of the open document, like any other: it can be undone, the
    // document shows as unsaved, and the next save writes it. Rewriting the
    // file's bytes and reopening them lost all of that.
    final done = guardSync(context, () {
      doc.setPdfCanvasMetadata(id: widget.session.id, edit: build(typed.trim()));
      return true;
    }, success: t('{label} changed', {'label': label}));
    if (done == null || !mounted) return;
    widget.session.refreshAfterEdit();
    await _loadMetadata();
  }

  Widget _metadataTile(
    String label,
    String? value,
    doc.TitanPdfMetadataEdit Function(String value) build,
  ) => ListTile(
    dense: true,
    title: Text(label),
    subtitle: Text(
      value?.isNotEmpty == true ? value! : t('Not set'),
      style: value?.isNotEmpty == true
          ? null
          : TextStyle(color: Theme.of(context).disabledColor),
    ),
    trailing: const Icon(Icons.edit_outlined, size: 18),
    onTap: () => _editField(label, value, build),
  );

  @override
  Widget build(BuildContext context) {
    final metadata = _metadata;
    return Scaffold(
      appBar: AppBar(title: Text(t('Document info'))),
      body: ListView(
        children: [
          SectionHeader(t('Properties')),
          if (metadata == null)
            ListTile(dense: true, title: Text(t('Reading…')))
          else ...[
            _metadataTile(
              t('Title'),
              metadata.title,
              (value) => doc.TitanPdfMetadataEdit(
                title: value,
                custom: const [],
                touchModified: true,
              ),
            ),
            _metadataTile(
              t('Author'),
              metadata.author,
              (value) => doc.TitanPdfMetadataEdit(
                author: value,
                custom: const [],
                touchModified: true,
              ),
            ),
            _metadataTile(
              t('Subject'),
              metadata.subject,
              (value) => doc.TitanPdfMetadataEdit(
                subject: value,
                custom: const [],
                touchModified: true,
              ),
            ),
            _metadataTile(
              t('Keywords'),
              metadata.keywords,
              (value) => doc.TitanPdfMetadataEdit(
                keywords: value,
                custom: const [],
                touchModified: true,
              ),
            ),
            ListTile(
              dense: true,
              title: Text(t('Created')),
              subtitle: Text(metadata.created ?? t('Not recorded')),
            ),
            ListTile(
              dense: true,
              title: Text(t('Modified')),
              subtitle: Text(metadata.modified ?? t('Not recorded')),
            ),
            ListTile(
              dense: true,
              title: Text(t('Produced by')),
              subtitle: Text(metadata.producer ?? t('Not recorded')),
            ),
            for (final entry in metadata.custom)
              ListTile(
                dense: true,
                leading: const Icon(Icons.label_outline, size: 18),
                title: Text(entry.key),
                subtitle: Text(entry.value),
              ),
            if (metadata.hasXmp)
              ListTile(
                dense: true,
                leading: Icon(Icons.info_outline, size: 18),
                title: Text(t('Also in XMP')),
              ),
          ],

          SectionHeader(t('Background')),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: ColorRow(
              selected: _color,
              onChanged: (color) => setState(() => _color = color),
            ),
          ),
          _slider(
            t('Opacity'),
            _opacity,
            0,
            1,
            (value) => setState(() => _opacity = value),
          ),
          ListTile(
            leading: const Icon(Icons.format_color_fill),
            title: Text(t('Set background colour')),
            onTap: () => _apply(
              () => pdf.setPdfPageBackgroundColor(
                id: widget.session.id,
                pageIndices: _allPages,
                color: fromColor(_color),
              ),
              'Background set',
            ),
          ),
          ListTile(
            leading: const Icon(Icons.wallpaper_outlined),
            title: Text(t('Set background image')),
            onTap: () async {
              final picked = await Files.pickImage();
              if (picked == null || !context.mounted) return;
              final outcome = await guard(
                context,
                () => pdf.setPdfPageBackgroundImage(
                  id: widget.session.id,
                  pageIndices: _allPages,
                  bytes: picked.bytes,
                  opacity: _opacity,
                ),
                success: 'Background set',
              );
              if (outcome != null) widget.session.applyDocumentEdit(outcome);
            },
          ),
          ListTile(
            leading: const Icon(Icons.layers_clear_outlined),
            title: Text(t('Clear background')),
            onTap: () => _apply(
              () => pdf.clearPdfPageBackground(
                id: widget.session.id,
                pageIndices: _allPages,
              ),
              t('Background cleared'),
            ),
          ),

          SectionHeader(t('Remove decorations')),
          for (final kind in pdf.TitanPdfDocumentDecorationKind.values)
            ListTile(
              dense: true,
              leading: const Icon(Icons.remove_circle_outline),
              title: Text(t('Remove {what}', {'what': _decoration(kind)})),
              onTap: () => _apply(
                () => pdf.removePdfDocumentDecorations(
                  id: widget.session.id,
                  pageIndices: _allPages,
                  kind: kind,
                ),
                t('Removed {what}', {'what': _decoration(kind)}),
              ),
            ),

          SectionHeader(t('Finishing')),
          ListTile(
            leading: const Icon(Icons.layers_outlined),
            title: Text(t('Flatten annotations and forms')),
            onTap: _flatten,
          ),
        ],
      ),
    );
  }

  Widget _slider(
    String label,
    double value,
    double min,
    double max,
    ValueChanged<double> onChanged,
  ) => ListTile(
    title: Text('$label · ${value.toStringAsFixed(value < 2 ? 2 : 0)}'),
    subtitle: Slider(value: value, min: min, max: max, onChanged: onChanged),
  );

  Future<void> _flatten() async {
    if (!await confirm(
      context,
      title: t('Flatten the document?'),
      confirmLabel: t('Flatten'),
      destructive: true,
    )) {
      return;
    }
    if (!mounted) return;
    final bytes = await widget.session.bytes();
    if (!mounted) return;
    final result = await guard(
      context,
      () => doc.flattenPdfDocument(
        bytes: bytes,
        password: widget.session.password,
      ),
    );
    if (result == null) return;
    await widget.onReplaceBytes(
      result.bytes,
      tn('Flattened {n} page', 'Flattened {n} pages', result.report.pagesChanged),
    );
  }


  static String _decoration(pdf.TitanPdfDocumentDecorationKind kind) => switch (kind) {
    pdf.TitanPdfDocumentDecorationKind.watermark => t('Watermark'),
    pdf.TitanPdfDocumentDecorationKind.header => t('Header'),
    pdf.TitanPdfDocumentDecorationKind.footer => t('Footer'),
    pdf.TitanPdfDocumentDecorationKind.pageNumber => t('Page numbers'),
    pdf.TitanPdfDocumentDecorationKind.batesNumber => t('Bates numbers'),
    pdf.TitanPdfDocumentDecorationKind.background => t('Background'),
    pdf.TitanPdfDocumentDecorationKind.ocrLayer => t('Recognised text'),
  };
}
