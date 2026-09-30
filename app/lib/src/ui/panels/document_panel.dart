import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../files.dart';
import '../../rust/api/document.dart' as doc;
import '../../rust/api/pdf_canvas.dart' as pdf;
import '../../pro.dart';
import '../../session.dart';
import '../common.dart';
import '../paywall.dart';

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
  double _fontSize = 48;
  double _rotation = 45;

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
      hint: 'blank to remove',
    );
    if (typed == null || !mounted) return;
    // An edit of the open document, like any other: it can be undone, the
    // document shows as unsaved, and the next save writes it. Rewriting the
    // file's bytes and reopening them lost all of that.
    final done = guardSync(context, () {
      doc.setPdfCanvasMetadata(id: widget.session.id, edit: build(typed.trim()));
      return true;
    }, success: '$label changed');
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
      value?.isNotEmpty == true ? value! : 'Not set',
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
      appBar: AppBar(title: const Text('Document')),
      body: ListView(
        children: [
          const SectionHeader('Properties'),
          if (metadata == null)
            const ListTile(dense: true, title: Text('Reading…'))
          else ...[
            _metadataTile(
              'Title',
              metadata.title,
              (value) => doc.TitanPdfMetadataEdit(
                title: value,
                custom: const [],
                touchModified: true,
              ),
            ),
            _metadataTile(
              'Author',
              metadata.author,
              (value) => doc.TitanPdfMetadataEdit(
                author: value,
                custom: const [],
                touchModified: true,
              ),
            ),
            _metadataTile(
              'Subject',
              metadata.subject,
              (value) => doc.TitanPdfMetadataEdit(
                subject: value,
                custom: const [],
                touchModified: true,
              ),
            ),
            _metadataTile(
              'Keywords',
              metadata.keywords,
              (value) => doc.TitanPdfMetadataEdit(
                keywords: value,
                custom: const [],
                touchModified: true,
              ),
            ),
            ListTile(
              dense: true,
              title: const Text('Created'),
              subtitle: Text(metadata.created ?? 'Not recorded'),
            ),
            ListTile(
              dense: true,
              title: const Text('Modified'),
              subtitle: Text(metadata.modified ?? 'Not recorded'),
            ),
            ListTile(
              dense: true,
              title: const Text('Produced by'),
              subtitle: Text(metadata.producer ?? 'Not recorded'),
            ),
            for (final entry in metadata.custom)
              ListTile(
                dense: true,
                leading: const Icon(Icons.label_outline, size: 18),
                title: Text(entry.key),
                subtitle: Text(entry.value),
              ),
            if (metadata.hasXmp)
              const ListTile(
                dense: true,
                leading: Icon(Icons.info_outline, size: 18),
                title: Text('This document also carries XMP metadata'),
                subtitle: Text(
                  'Readers prefer it, so it is what is shown here, and '
                  'an edit changes both.',
                ),
              ),
          ],

          const SectionHeader('Watermark'),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: ColorRow(
              selected: _color,
              onChanged: (color) => setState(() => _color = color),
            ),
          ),
          _slider(
            'Opacity',
            _opacity,
            0,
            1,
            (value) => setState(() => _opacity = value),
          ),
          _slider(
            'Size',
            _fontSize,
            8,
            144,
            (value) => setState(() => _fontSize = value),
          ),
          _slider(
            'Angle',
            _rotation,
            -90,
            90,
            (value) => setState(() => _rotation = value),
          ),
          ListTile(
            leading: const Icon(Icons.branding_watermark_outlined),
            title: const Text('Add text watermark'),
            onTap: () async {
              final text = await promptText(context, title: 'Watermark text');
              if (text == null || text.isEmpty || !mounted) return;
              _apply(
                () => pdf.addPdfTextWatermark(
                  id: widget.session.id,
                  options: pdf.TitanPdfTextWatermarkOptions(
                    pageIndices: Uint32List.fromList(_allPages),
                    text: text,
                    fontSize: _fontSize,
                    color: fromColor(_color),
                    opacity: _opacity,
                    rotationDegrees: _rotation,
                  ),
                ),
                'Watermark added',
              );
            },
          ),
          ListTile(
            leading: const Icon(Icons.image_outlined),
            title: const Text('Add image watermark'),
            onTap: () async {
              final picked = await Files.pickImage();
              if (picked == null || !context.mounted) return;
              final outcome = await guard(
                context,
                () => pdf.addPdfImageWatermark(
                  id: widget.session.id,
                  options: pdf.TitanPdfImageWatermarkOptions(
                    pageIndices: Uint32List.fromList(_allPages),
                    bytes: picked.bytes,
                    opacity: _opacity,
                    rotationDegrees: _rotation,
                    widthFraction: 0.5,
                  ),
                ),
                success: 'Watermark added',
              );
              if (outcome != null) widget.session.applyDocumentEdit(outcome);
            },
          ),

          const SectionHeader('Headers, footers and numbering'),
          ListTile(
            leading: const Icon(Icons.vertical_align_top),
            title: const Text('Header and footer…'),
            onTap: _headerFooter,
          ),
          ListTile(
            leading: const Icon(Icons.numbers),
            title: const Text('Page numbers…'),
            onTap: _pageNumbers,
          ),

          const SectionHeader('Background'),
          ListTile(
            leading: const Icon(Icons.format_color_fill),
            title: const Text('Set background colour'),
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
            title: const Text('Set background image'),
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
            title: const Text('Clear background'),
            onTap: () => _apply(
              () => pdf.clearPdfPageBackground(
                id: widget.session.id,
                pageIndices: _allPages,
              ),
              'Background cleared',
            ),
          ),

          const SectionHeader('Remove decorations'),
          for (final kind in pdf.TitanPdfDocumentDecorationKind.values)
            ListTile(
              dense: true,
              leading: const Icon(Icons.remove_circle_outline),
              title: Text('Remove ${kind.name}'),
              onTap: () => _apply(
                () => pdf.removePdfDocumentDecorations(
                  id: widget.session.id,
                  pageIndices: _allPages,
                  kind: kind,
                ),
                'Removed ${kind.name}',
              ),
            ),

          const SectionHeader('Finishing'),
          ListTile(
            leading: Badge(
              isLabelVisible: Pro.locked(ProFeature.optimise),
              label: const Text('PRO'),
              child: const Icon(Icons.compress),
            ),
            title: const Text('Optimise'),
            subtitle: const Text(
              'Rebuild the file smaller, or keep the original',
            ),
            onTap: _optimize,
          ),
          ListTile(
            leading: const Icon(Icons.layers_outlined),
            title: const Text('Flatten annotations and forms'),
            subtitle: const Text('Makes interactive objects part of the page'),
            onTap: _flatten,
          ),
          ListTile(
            leading: const Icon(Icons.text_snippet_outlined),
            title: const Text('Export the text'),
            subtitle: const Text(
              'What the pages say, as Markdown or plain text',
            ),
            onTap: _exportText,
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

  Future<void> _headerFooter() async {
    final left = await promptText(
      context,
      title: 'Header left',
      hint: 'blank for none',
    );
    if (!mounted) return;
    final center = await promptText(context, title: 'Header centre');
    if (!mounted) return;
    final footer = await promptText(context, title: 'Footer centre');
    if (!mounted) return;
    _apply(
      () => pdf.addPdfHeadersAndFooters(
        id: widget.session.id,
        options: pdf.TitanPdfHeaderFooterOptions(
          pageIndices: Uint32List.fromList(_allPages),
          header: pdf.TitanPdfHeaderFooterRow(
            left: _blankToNull(left),
            center: _blankToNull(center),
          ),
          footer: pdf.TitanPdfHeaderFooterRow(center: _blankToNull(footer)),
          fontSize: 10,
          color: fromColor(Colors.black),
          opacity: 1,
          margin: 24,
        ),
      ),
      'Header and footer added',
    );
  }

  Future<void> _pageNumbers() async {
    final prefix = await promptText(context, title: 'Prefix', initial: 'Page ');
    if (prefix == null || !mounted) return;
    _apply(
      () => pdf.addPdfPageNumbers(
        id: widget.session.id,
        options: pdf.TitanPdfPageNumberOptions(
          pageIndices: Uint32List.fromList(_allPages),
          startNumber: BigInt.one,
          prefix: prefix,
          suffix: '',
          zeroPad: 0,
          position: pdf.TitanPdfPageTextPosition.bottomCenter,
          fontSize: 10,
          color: fromColor(Colors.black),
          opacity: 1,
          margin: 24,
        ),
      ),
      'Page numbers added',
    );
  }

  Future<void> _optimize() async {
    if (!await requirePro(context, ProFeature.optimise) || !mounted) return;
    final bytes = await widget.session.bytes();
    if (!mounted) return;
    final result = await guard(
      context,
      () => doc.optimizePdfDocument(
        bytes: bytes,
        password: widget.session.password,
        options: const doc.TitanPdfOptimizeOptions(
          maxImageDimension: 2000,
          jpegQuality: 82,
          subsetFonts: true,
          deduplicateObjects: true,
          dropOrphans: true,
          allowSignatureInvalidation: false,
        ),
      ),
    );
    if (result == null || !mounted) return;
    final report = result.report;
    if (!report.rewritten) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: Text('Already as small as it goes, so the original is kept.'),
        ),
      );
      return;
    }
    await widget.onReplaceBytes(
      result.bytes,
      'Optimised: ${formatBytes(report.originalBytes)} → '
      '${formatBytes(report.optimizedBytes)}',
    );
  }

  /// Pull the document's text out as Markdown or plain text.
  ///
  /// A page is a picture of a document; this is the document. The engine
  /// carries both directions of the conversion, and a PDF whose text you cannot
  /// get back out of it is a PDF you have to retype.
  Future<void> _exportText() async {
    final format = await showDialog<doc.TitanFormat>(
      context: context,
      builder: (context) => SimpleDialog(
        title: const Text('Export the text as'),
        children: [
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, doc.TitanFormat.markdown),
            child: const ListTile(
              leading: Icon(Icons.notes),
              title: Text('Markdown'),
              subtitle: Text('Keeps headings and lists'),
            ),
          ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, doc.TitanFormat.plainText),
            child: const ListTile(
              leading: Icon(Icons.text_fields),
              title: Text('Plain text'),
              subtitle: Text('The words and nothing else'),
            ),
          ),
        ],
      ),
    );
    if (format == null || !mounted) return;

    final bytes = await widget.session.bytes();
    if (!mounted) return;
    final converted = await guard(
      context,
      () => doc.convertDocument(
        bytes: bytes,
        from: doc.TitanFormat.pdf,
        to: format,
      ),
    );
    if (converted == null || !mounted) return;

    // A conversion is allowed to lose things, and has to say what it lost.
    if (converted.notes.isNotEmpty) {
      await showDialog<void>(
        context: context,
        builder: (context) => AlertDialog(
          title: const Text('What the text could not carry'),
          content: SingleChildScrollView(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final note in converted.notes)
                  ListTile(
                    dense: true,
                    contentPadding: EdgeInsets.zero,
                    leading: const Icon(Icons.info_outline, size: 18),
                    title: Text(note),
                  ),
              ],
            ),
          ),
          actions: [
            FilledButton(
              onPressed: () => Navigator.pop(context),
              child: const Text('Continue'),
            ),
          ],
        ),
      );
      if (!mounted) return;
    }

    final markdown = format == doc.TitanFormat.markdown;
    final stem = widget.session.fileName.replaceAll(
      RegExp(r'\.pdf$', caseSensitive: false),
      '',
    );
    await Files.save(
      '$stem.${markdown ? "md" : "txt"}',
      converted.bytes,
      mimeType: markdown ? 'text/markdown' : 'text/plain',
      extension: markdown ? 'md' : 'txt',
    );
  }

  Future<void> _flatten() async {
    if (!await confirm(
      context,
      title: 'Flatten the document?',
      message:
          'Annotations and form fields become part of the page drawing and '
          'stop being interactive.',
      confirmLabel: 'Flatten',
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
      'Flattened ${result.report.pagesChanged} pages',
    );
  }

  static String? _blankToNull(String? value) =>
      value == null || value.isEmpty ? null : value;
}
