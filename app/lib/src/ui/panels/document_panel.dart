import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../files.dart';
import '../../rust/api/document.dart' as doc;
import '../../rust/api/pdf_canvas.dart' as pdf;
import '../../session.dart';
import '../common.dart';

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
  double _opacity = 0.3;
  double _fontSize = 48;
  double _rotation = 45;

  List<int> get _allPages =>
      [for (var index = 0; index < widget.session.pageCount; index++) index];

  void _apply(pdf.TitanPdfDocumentEditOutcome Function() call, String success) {
    final outcome = guardSync(context, call, success: success);
    if (outcome != null) widget.session.applyDocumentEdit(outcome);
    setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('Document')),
      body: ListView(
        children: [
          const SectionHeader('Watermark'),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: ColorRow(selected: _color, onChanged: (color) => setState(() => _color = color)),
          ),
          _slider('Opacity', _opacity, 0, 1, (value) => setState(() => _opacity = value)),
          _slider('Size', _fontSize, 8, 144, (value) => setState(() => _fontSize = value)),
          _slider('Angle', _rotation, -90, 90, (value) => setState(() => _rotation = value)),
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
            leading: const Icon(Icons.compress),
            title: const Text('Optimise'),
            subtitle: const Text('Rebuild the file smaller, or keep the original'),
            onTap: _optimize,
          ),
          ListTile(
            leading: const Icon(Icons.layers_outlined),
            title: const Text('Flatten annotations and forms'),
            subtitle: const Text('Makes interactive objects part of the page'),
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

  Future<void> _headerFooter() async {
    final left = await promptText(context, title: 'Header left', hint: 'blank for none');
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
    final prefix = await promptText(
      context,
      title: 'Prefix',
      initial: 'Page ',
    );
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
          content: Text('Already as small as it goes — the original is kept.'),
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
      () => doc.flattenPdfDocument(bytes: bytes, password: widget.session.password),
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
