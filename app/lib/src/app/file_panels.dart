import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../files.dart';
import '../rust/api/document.dart' as doc;
import '../rust/api/pdf_canvas.dart' as pdf;
import '../session.dart';
import '../ui/common.dart' show fromColor;
import 'catalog.dart';
import 'i18n.dart';
import 'library.dart' show sizeOf;
import 'outputs.dart';
import 'widgets.dart';

/// Swaps the open file for one a panel rewrote.
typedef ReplaceBytes = Future<void> Function(Uint8List bytes, String reason);

String _stem(String name) => name.replaceAll(RegExp(r'\.[^.]+$'), '');

String _reason(Object error) {
  final text = '$error';
  return (RegExp(r'message: ([^,)]+)').firstMatch(text)?.group(1) ?? text).trim();
}

List<int> _every(int count) => [for (var i = 0; i < count; i++) i];

// ---------------------------------------------------------------- compress --

enum _Level {
  light('Light', null, 90),
  balanced('Balanced', 2400, 80),
  smallest('Smallest', 1400, 60);

  const _Level(this.english, this.maxImage, this.quality);
  final String english;
  final int? maxImage;
  final int quality;
}

class CompressPanel extends StatefulWidget {
  const CompressPanel({super.key, required this.session, required this.onReplaceBytes});

  final PdfSession session;
  final ReplaceBytes onReplaceBytes;

  @override
  State<CompressPanel> createState() => _CompressPanelState();
}

class _CompressPanelState extends State<CompressPanel> {
  var _level = _Level.balanced;
  int? _size;
  var _signed = false;
  var _working = false;
  String? _done;
  String? _nothing;

  @override
  void initState() {
    super.initState();
    _measure();
  }

  Future<void> _measure() async {
    final bytes = await widget.session.bytes();
    var signed = false;
    try {
      signed = (await doc.pdfSignatureInfo(bytes: bytes, password: widget.session.password)).count > 0;
    } catch (_) {}
    if (!mounted) return;
    setState(() {
      _size = bytes.length;
      _signed = signed;
    });
  }

  Future<void> _compress() async {
    setState(() {
      _working = true;
      _nothing = null;
    });
    try {
      final bytes = await widget.session.bytes();
      final result = await doc.optimizePdfDocument(
        bytes: bytes,
        password: widget.session.password,
        options: doc.TitanPdfOptimizeOptions(
          maxImageDimension: _level.maxImage,
          jpegQuality: _level.quality,
          subsetFonts: true,
          deduplicateObjects: true,
          dropOrphans: true,
          allowSignatureInvalidation: _signed,
        ),
      );
      final report = result.report;
      if (!report.rewritten || report.optimizedBytes >= report.originalBytes) {
        if (mounted) setState(() => _nothing = t('Already smallest'));
        return;
      }
      final summary = t('Compressed: {before} → {after}', {
        'before': sizeOf(report.originalBytes.toInt()),
        'after': sizeOf(report.optimizedBytes.toInt()),
      });
      await widget.onReplaceBytes(result.bytes, summary);
      if (mounted) setState(() => _done = summary);
    } catch (error) {
      if (mounted) toast(context, _reason(error));
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return PanelPage(
      title: t('Compress'),
      action: _done != null
          ? null
          : ActionButton(
              label: _working ? t('Compressing…') : t('Compress'),
              icon: Icons.compress_rounded,
              working: _working,
              onPressed: _compress,
            ),
      children: [
        if (_done != null)
          DoneCard(
            title: _done!,
            actions: [
              FilledButton(
                onPressed: () => Navigator.pop(context),
                child: Text(t('Done')),
              ),
            ],
          )
        else ...[
          const SizedBox(height: 8),
          Stat(
            value: _size == null ? '…' : sizeOf(_size!),
            label: t('Current size'),
          ),
          SectionLabel(t('How small')),
          Choices<_Level>(
            values: _Level.values,
            chosen: _level,
            label: (level) => t(level.english),
            onChanged: (level) => setState(() => _level = level),
          ),
          if (_nothing != null) ...[
            const SizedBox(height: 16),
            Text(_nothing!, textAlign: TextAlign.center),
          ],
        ],
      ],
    );
  }
}

// ------------------------------------------------------------------- merge --

class _Other {
  _Other(this.name, this.bytes, this.pages);
  final String name;
  final Uint8List bytes;
  final int? pages;
}

class MergePanel extends StatefulWidget {
  const MergePanel({
    super.key,
    required this.session,
    required this.onReplaceBytes,
    this.preset = const [],
  });

  final PdfSession session;
  final ReplaceBytes onReplaceBytes;
  final List<PickedFile> preset;

  @override
  State<MergePanel> createState() => _MergePanelState();
}

class _MergePanelState extends State<MergePanel> {
  final _others = <_Other>[];
  var _working = false;
  String? _done;

  @override
  void initState() {
    super.initState();
    _add(widget.preset);
  }

  Future<void> _add(List<PickedFile> files) async {
    for (final file in files) {
      int? pages;
      try {
        final id = await doc.openDocument(bytes: file.bytes, format: doc.TitanFormat.pdf);
        pages = pdf.pdfCanvasPageCount(id: id);
        await doc.closeDocument(id: id);
      } catch (error) {
        if (mounted) {
          toast(context, t('{name} cannot be merged: {reason}', {'name': file.name, 'reason': _reason(error)}));
        }
        continue;
      }
      if (mounted) setState(() => _others.add(_Other(file.name, file.bytes, pages)));
    }
  }

  Future<void> _pick() async {
    final files = await Files.pick(const ['pdf'], multiple: true);
    await _add(files);
  }

  Future<void> _merge() async {
    setState(() => _working = true);
    try {
      final source = await widget.session.bytes();
      final merged = await doc.mergePdfDocuments(
        documents: [
          doc.TitanPdfInput(bytes: source, password: widget.session.password),
          for (final other in _others) doc.TitanPdfInput(bytes: other.bytes),
        ],
      );
      final summary = tn('Merged {n} file', 'Merged {n} files', _others.length + 1);
      await widget.onReplaceBytes(merged, summary);
      if (mounted) setState(() => _done = summary);
    } catch (error) {
      if (mounted) toast(context, _reason(error));
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return PanelPage(
      title: t('Merge'),
      action: _done != null
          ? null
          : ActionButton(
              label: _working ? t('Merging…') : t('Merge'),
              icon: Icons.merge_rounded,
              working: _working,
              onPressed: _others.isEmpty ? null : _merge,
            ),
      children: [
        if (_done != null)
          DoneCard(
            title: _done!,
            actions: [
              FilledButton(onPressed: () => Navigator.pop(context), child: Text(t('Done'))),
            ],
          )
        else ...[
          SectionLabel(t('Files, in order')),
          Card(
            child: Column(
              children: [
                ListTile(
                  leading: const Icon(Icons.picture_as_pdf_outlined),
                  title: Text(widget.session.fileName, maxLines: 1, overflow: TextOverflow.ellipsis),
                  subtitle: Text(tn('{n} page', '{n} pages', widget.session.pageCount)),
                ),
                for (var i = 0; i < _others.length; i++) ...[
                  const Divider(indent: 16, endIndent: 16),
                  ListTile(
                    leading: const Icon(Icons.picture_as_pdf_outlined),
                    title: Text(_others[i].name, maxLines: 1, overflow: TextOverflow.ellipsis),
                    subtitle: Text(_others[i].pages == null
                        ? t('? pages')
                        : tn('{n} page', '{n} pages', _others[i].pages!)),
                    trailing: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        IconButton(
                          tooltip: t('Move {name} up', {'name': _others[i].name}),
                          icon: const Icon(Icons.arrow_upward_rounded),
                          onPressed: i == 0
                              ? null
                              : () => setState(() => _others.insert(i - 1, _others.removeAt(i))),
                        ),
                        IconButton(
                          tooltip: t('Take {name} out', {'name': _others[i].name}),
                          icon: const Icon(Icons.close_rounded),
                          onPressed: () => setState(() => _others.removeAt(i)),
                        ),
                      ],
                    ),
                  ),
                ],
              ],
            ),
          ),
          const SizedBox(height: 12),
          OutlinedButton.icon(
            onPressed: _pick,
            icon: const Icon(Icons.add_rounded),
            label: Text(t('Add PDFs…')),
          ),
        ],
      ],
    );
  }
}

// ------------------------------------------------------------------- split --

/// Pages written the way people write them, "1-3, 5, 8-", as zero-based
/// indices in the order written, each once; or a sentence saying what is
/// wrong. The web's rule (pageRanges.ts).
({List<int>? pages, String? error}) parsePageRanges(String written, int count) {
  final pages = <int>[];
  final seen = <int>{};
  void add(int page) {
    if (seen.add(page)) pages.add(page);
  }

  final parts = written.split(RegExp('[,;]')).map((p) => p.trim()).where((p) => p.isNotEmpty);
  if (parts.isEmpty) return (pages: null, error: t('Pages?'));
  for (final part in parts) {
    final range = RegExp(r'^(\d*)\s*[-–—]\s*(\d*)$').firstMatch(part);
    if (RegExp(r'^\d+$').hasMatch(part)) {
      final page = int.parse(part);
      if (page < 1 || page > count) {
        return (pages: null, error: t('No page {page}', {'page': page}));
      }
      add(page - 1);
    } else if (range != null && (range[1]!.isNotEmpty || range[2]!.isNotEmpty)) {
      var from = range[1]!.isEmpty ? 1 : int.parse(range[1]!);
      var to = range[2]!.isEmpty ? count : int.parse(range[2]!);
      if (from > to) (from, to) = (to, from);
      if (from < 1 || to > count) {
        return (
          pages: null,
          error: t('No page {page}', {'page': part}),
        );
      }
      for (var page = from; page <= to; page++) {
        add(page - 1);
      }
    } else {
      return (pages: null, error: t('Pages?'));
    }
  }
  return (pages: pages, error: null);
}

enum _SplitMode { pick, every }

class SplitPanel extends StatefulWidget {
  const SplitPanel({super.key, required this.session});

  final PdfSession session;

  @override
  State<SplitPanel> createState() => _SplitPanelState();
}

class _SplitPanelState extends State<SplitPanel> {
  var _mode = _SplitMode.pick;
  final _pages = TextEditingController();
  String? _error;
  var _working = false;
  List<OutFile>? _made;

  @override
  void dispose() {
    _pages.dispose();
    super.dispose();
  }

  String get _name => _stem(widget.session.fileName);

  Future<void> _split() async {
    final count = widget.session.pageCount;
    List<int>? picked;
    if (_mode == _SplitMode.pick) {
      final parsed = parsePageRanges(_pages.text, count);
      if (parsed.error != null) {
        setState(() => _error = parsed.error);
        return;
      }
      picked = parsed.pages;
    }
    setState(() {
      _error = null;
      _working = true;
    });
    try {
      final source = await widget.session.bytes();
      final out = <OutFile>[];
      if (picked != null) {
        final bytes = await doc.extractPdfPages(bytes: source, pages: picked);
        out.add(OutFile('$_name (${_pages.text.trim()}).pdf', bytes, 'application/pdf'));
      } else {
        final width = '$count'.length;
        for (var i = 0; i < count; i++) {
          final bytes = await doc.extractPdfPages(bytes: source, pages: [i]);
          final n = '${i + 1}'.padLeft(width, '0');
          out.add(OutFile('${t('{name} - page {n}', {'name': _name, 'n': n})}.pdf', bytes, 'application/pdf'));
        }
      }
      if (mounted) setState(() => _made = out);
    } catch (error) {
      if (mounted) toast(context, _reason(error));
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final count = widget.session.pageCount;
    final made = _made;
    return PanelPage(
      title: t('Split'),
      action: made != null
          ? null
          : ActionButton(
              label: _working
                  ? t('Splitting…')
                  : _mode == _SplitMode.every
                  ? t('Split into {n} files', {'n': count})
                  : t('Save as a file'),
              icon: Icons.call_split_rounded,
              working: _working,
              onPressed: _split,
            ),
      children: [
        if (made != null)
          DoneCard(
            title: tn('{n} file ready', '{n} files ready', made.length),
            actions: [
              FilledButton.icon(
                icon: const Icon(Icons.download_rounded, size: 18),
                onPressed: () => saveOut(context, made, zipName: '$_name.zip'),
                label: Text(t('Save')),
              ),
              OutlinedButton.icon(
                icon: const Icon(Icons.share_outlined, size: 18),
                onPressed: () => shareOut(context, made, zipName: '$_name.zip'),
                label: Text(t('Share')),
              ),
              TextButton(
                onPressed: () => setState(() => _made = null),
                child: Text(t('Split again')),
              ),
            ],
          )
        else ...[
          SectionLabel(t('How to split')),
          Choices<_SplitMode>(
            values: _SplitMode.values,
            chosen: _mode,
            label: (mode) => mode == _SplitMode.pick ? t('Pick pages') : t('Every page'),
            icon: (mode) => mode == _SplitMode.pick ? Icons.checklist_rounded : Icons.view_agenda_outlined,
            onChanged: (mode) => setState(() => _mode = mode),
          ),
          if (_mode == _SplitMode.pick)
            LabeledField(
              label: t('Pages'),
              child: TextField(
                controller: _pages,
                keyboardType: TextInputType.visiblePassword,
                decoration: InputDecoration(hintText: '1-3, 5', errorText: _error),
                onChanged: (_) {
                  if (_error != null) setState(() => _error = null);
                },
              ),
            ),
        ],
      ],
    );
  }
}

// ----------------------------------------------------------------- convert --

class ConvertPanel extends StatefulWidget {
  const ConvertPanel({
    super.key,
    required this.session,
    required this.pageIndex,
    this.format,
  });

  final PdfSession session;
  final int pageIndex;
  final ConvertFormat? format;

  @override
  State<ConvertPanel> createState() => _ConvertPanelState();
}

class _ConvertPanelState extends State<ConvertPanel> {
  late var _format = widget.format ?? ConvertFormat.word;
  var _allPages = true;
  var _working = false;
  List<OutFile>? _made;

  String get _name => _stem(widget.session.fileName);

  static String _label(ConvertFormat format) => switch (format) {
    ConvertFormat.word => t('Word'),
    ConvertFormat.excel => t('Excel'),
    ConvertFormat.powerpoint => t('PowerPoint'),
    ConvertFormat.jpg => 'JPG',
    ConvertFormat.png => 'PNG',
    ConvertFormat.text => t('Text'),
    ConvertFormat.markdown => 'Markdown',
  };

  static IconData _icon(ConvertFormat format) => switch (format) {
    ConvertFormat.word => Icons.description_outlined,
    ConvertFormat.excel => Icons.table_chart_outlined,
    ConvertFormat.powerpoint => Icons.slideshow_outlined,
    ConvertFormat.jpg || ConvertFormat.png => Icons.image_outlined,
    ConvertFormat.text => Icons.title_rounded,
    ConvertFormat.markdown => Icons.tag_rounded,
  };

  bool get _picture => _format == ConvertFormat.jpg || _format == ConvertFormat.png;

  Future<void> _convert() async {
    setState(() => _working = true);
    try {
      final out = <OutFile>[];
      if (_picture) {
        final source = await widget.session.bytes();
        final jpg = _format == ConvertFormat.jpg;
        final pages = _allPages ? _every(widget.session.pageCount) : [widget.pageIndex];
        final width = '${widget.session.pageCount}'.length;
        for (final index in pages) {
          final bytes = jpg
              ? await pdf.renderPdfPageJpeg(bytes: source, pageIndex: index, scale: 2, quality: 85)
              : await pdf.renderPdfPagePng(bytes: source, pageIndex: index, scale: 2);
          final n = '${index + 1}'.padLeft(_allPages ? width : 1, '0');
          out.add(OutFile(
            '${t('{name} - page {n}', {'name': _name, 'n': n})}.${jpg ? 'jpg' : 'png'}',
            bytes,
            jpg ? 'image/jpeg' : 'image/png',
          ));
        }
      } else {
        final (format, extension, mime) = switch (_format) {
          ConvertFormat.word => (doc.TitanPdfExportFormat.word, 'docx',
              'application/vnd.openxmlformats-officedocument.wordprocessingml.document'),
          ConvertFormat.excel => (doc.TitanPdfExportFormat.excel, 'xlsx',
              'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'),
          ConvertFormat.powerpoint => (doc.TitanPdfExportFormat.powerPoint, 'pptx',
              'application/vnd.openxmlformats-officedocument.presentationml.presentation'),
          ConvertFormat.markdown => (doc.TitanPdfExportFormat.markdown, 'md', 'text/markdown'),
          _ => (doc.TitanPdfExportFormat.plainText, 'txt', 'text/plain'),
        };
        final converted = await doc.exportPdfDocument(id: widget.session.id, format: format);
        out.add(OutFile('$_name.$extension', converted.bytes, mime));
      }
      if (mounted) setState(() => _made = out);
    } catch (error) {
      if (mounted) toast(context, _reason(error));
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final made = _made;
    final count = widget.session.pageCount;
    return PanelPage(
      title: t('Convert'),
      action: made != null
          ? null
          : ActionButton(
              label: _working
                  ? (_picture ? t('Drawing the pages…') : t('Making the {format} file…', {'format': _label(_format)}))
                  : _picture
                  ? (_allPages && count > 1 ? t('Save {n} pictures', {'n': count}) : t('Save the picture'))
                  : t('Convert to {format}', {'format': _label(_format)}),
              icon: Icons.swap_horiz_rounded,
              working: _working,
              onPressed: _convert,
            ),
      children: [
        if (made != null) ...[
          DoneCard(
            title: _picture
                ? t('Pictures saved')
                : t('{format} file saved', {'format': _label(_format)}),
            actions: [
              FilledButton.icon(
                icon: const Icon(Icons.download_rounded, size: 18),
                onPressed: () => saveOut(context, made, zipName: '$_name.zip'),
                label: Text(t('Save')),
              ),
              OutlinedButton.icon(
                icon: const Icon(Icons.share_outlined, size: 18),
                onPressed: () => shareOut(context, made, zipName: '$_name.zip'),
                label: Text(t('Share')),
              ),
              TextButton(
                onPressed: () => setState(() => _made = null),
                child: Text(t('Convert again')),
              ),
            ],
          ),
        ] else ...[
          SectionLabel(t('Convert to')),
          Choices<ConvertFormat>(
            values: ConvertFormat.values,
            chosen: _format,
            label: _label,
            icon: _icon,
            onChanged: (format) => setState(() => _format = format),
          ),
          if (_picture && count > 1) ...[
            SectionLabel(t('Which pages')),
            Choices<bool>(
              values: const [true, false],
              chosen: _allPages,
              label: (all) => all ? t('Every page') : t('Page {n}', {'n': widget.pageIndex + 1}),
              onChanged: (all) => setState(() => _allPages = all),
            ),
          ],
        ],
      ],
    );
  }
}

// --------------------------------------------------------------- watermark --

enum _Strength {
  faint('Faint', 0.12),
  light('Light', 0.25),
  strong('Strong', 0.5);

  const _Strength(this.english, this.opacity);
  final String english;
  final double opacity;
}

class WatermarkPanel extends StatefulWidget {
  const WatermarkPanel({super.key, required this.session});

  final PdfSession session;

  @override
  State<WatermarkPanel> createState() => _WatermarkPanelState();
}

class _WatermarkPanelState extends State<WatermarkPanel> {
  var _words = true;
  final _text = TextEditingController();
  PickedFile? _picture;
  var _strength = _Strength.light;
  var _diagonal = true;
  String? _done;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _apply() async {
    final pages = Uint32List.fromList(_every(widget.session.pageCount));
    final degrees = _diagonal ? 45.0 : 0.0;
    try {
      final outcome = _words
          ? pdf.addPdfTextWatermark(
              id: widget.session.id,
              options: pdf.TitanPdfTextWatermarkOptions(
                pageIndices: pages,
                text: _text.text.trim(),
                fontSize: 72,
                color: fromColor(const Color(0xFF8A8A8A)),
                opacity: _strength.opacity,
                rotationDegrees: degrees,
              ),
            )
          : await pdf.addPdfImageWatermark(
              id: widget.session.id,
              options: pdf.TitanPdfImageWatermarkOptions(
                pageIndices: pages,
                bytes: _picture!.bytes,
                widthFraction: 0.5,
                opacity: _strength.opacity,
                rotationDegrees: degrees,
              ),
            );
      widget.session.applyDocumentEdit(outcome);
      if (mounted) setState(() => _done = t('Watermark added'));
    } catch (error) {
      if (mounted) toast(context, _reason(error));
    }
  }

  @override
  Widget build(BuildContext context) {
    final count = widget.session.pageCount;
    final ready = _words ? _text.text.trim().isNotEmpty : _picture != null;
    return PanelPage(
      title: t('Watermark'),
      action: _done != null
          ? null
          : ActionButton(
              label: count == 1 ? t('Put it on the page') : t('Put it on all {n} pages', {'n': count}),
              icon: Icons.water_drop_outlined,
              onPressed: ready ? _apply : null,
            ),
      children: [
        if (_done != null)
          DoneCard(
            title: _done!,
            actions: [
              FilledButton(onPressed: () => Navigator.pop(context), child: Text(t('Done'))),
              TextButton(onPressed: () => setState(() => _done = null), child: Text(t('Add another'))),
            ],
          )
        else ...[
          SectionLabel(t('Watermark of')),
          Row(
            children: [
              Expanded(
                child: ChoiceCard(
                  label: t('Words'),
                  icon: Icons.title_rounded,
                  chosen: _words,
                  onTap: () => setState(() => _words = true),
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: ChoiceCard(
                  label: t('Picture'),
                  icon: Icons.image_outlined,
                  chosen: !_words,
                  onTap: () => setState(() => _words = false),
                ),
              ),
            ],
          ),
          if (_words)
            LabeledField(
              label: t('Words'),
              child: TextField(
                controller: _text,
                textCapitalization: TextCapitalization.characters,
                decoration: InputDecoration(hintText: t('CONFIDENTIAL')),
                onChanged: (_) => setState(() {}),
              ),
            )
          else ...[
            const SizedBox(height: 12),
            OutlinedButton.icon(
              icon: const Icon(Icons.image_outlined),
              onPressed: () async {
                final picked = await Files.pickImage();
                if (picked != null) setState(() => _picture = picked);
              },
              label: Text(_picture == null
                  ? t('Choose a picture…')
                  : t('Picture: {name}', {'name': _picture!.name})),
            ),
          ],
          SectionLabel(t('Strength')),
          Choices<_Strength>(
            values: _Strength.values,
            chosen: _strength,
            label: (s) => t(s.english),
            onChanged: (s) => setState(() => _strength = s),
          ),
          SectionLabel(t('Direction')),
          Row(
            children: [
              Expanded(
                child: ChoiceCard(
                  label: t('Across'),
                  icon: Icons.north_east_rounded,
                  chosen: _diagonal,
                  onTap: () => setState(() => _diagonal = true),
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: ChoiceCard(
                  label: t('Level'),
                  icon: Icons.east_rounded,
                  chosen: !_diagonal,
                  onTap: () => setState(() => _diagonal = false),
                ),
              ),
            ],
          ),
        ],
      ],
    );
  }
}

// ------------------------------------------------------------ page numbers --

enum _NumberStyle { plain, page, dashes }

class PageNumbersPanel extends StatefulWidget {
  const PageNumbersPanel({super.key, required this.session});

  final PdfSession session;

  @override
  State<PageNumbersPanel> createState() => _PageNumbersPanelState();
}

class _PageNumbersPanelState extends State<PageNumbersPanel> {
  var _position = pdf.TitanPdfPageTextPosition.bottomCenter;
  var _style = _NumberStyle.plain;
  final _start = TextEditingController(text: '1');
  final _header = TextEditingController();
  final _footer = TextEditingController();
  String? _done;

  @override
  void dispose() {
    _start.dispose();
    _header.dispose();
    _footer.dispose();
    super.dispose();
  }

  static const _positions = [
    (pdf.TitanPdfPageTextPosition.topLeft, Icons.north_west_rounded),
    (pdf.TitanPdfPageTextPosition.topCenter, Icons.north_rounded),
    (pdf.TitanPdfPageTextPosition.topRight, Icons.north_east_rounded),
    (pdf.TitanPdfPageTextPosition.bottomLeft, Icons.south_west_rounded),
    (pdf.TitanPdfPageTextPosition.bottomCenter, Icons.south_rounded),
    (pdf.TitanPdfPageTextPosition.bottomRight, Icons.south_east_rounded),
  ];

  (String, String) _affixes(_NumberStyle style) {
    final parts = t('Page {n}').split('{n}');
    return switch (style) {
      _NumberStyle.plain => ('', ''),
      _NumberStyle.page => (parts.first, parts.length > 1 ? parts[1] : ''),
      _NumberStyle.dashes => ('– ', ' –'),
    };
  }

  int? get _first {
    final value = int.tryParse(_start.text.trim());
    return value != null && value >= 0 ? value : null;
  }

  void _number() {
    final first = _first;
    if (first == null) return;
    final (prefix, suffix) = _affixes(_style);
    try {
      final outcome = pdf.addPdfPageNumbers(
        id: widget.session.id,
        options: pdf.TitanPdfPageNumberOptions(
          pageIndices: Uint32List.fromList(_every(widget.session.pageCount)),
          startNumber: BigInt.from(first),
          prefix: prefix,
          suffix: suffix,
          zeroPad: 0,
          position: _position,
          fontSize: 10,
          color: fromColor(const Color(0xFF333333)),
          opacity: 1,
          margin: 24,
        ),
      );
      widget.session.applyDocumentEdit(outcome);
      setState(() => _done = t('Added'));
    } catch (error) {
      toast(context, _reason(error));
    }
  }

  void _headerFooter() {
    String? row(TextEditingController c) => c.text.trim().isEmpty ? null : c.text.trim();
    try {
      final outcome = pdf.addPdfHeadersAndFooters(
        id: widget.session.id,
        options: pdf.TitanPdfHeaderFooterOptions(
          pageIndices: Uint32List.fromList(_every(widget.session.pageCount)),
          header: pdf.TitanPdfHeaderFooterRow(center: row(_header)),
          footer: pdf.TitanPdfHeaderFooterRow(center: row(_footer)),
          fontSize: 10,
          color: fromColor(const Color(0xFF333333)),
          opacity: 1,
          margin: 24,
        ),
      );
      widget.session.applyDocumentEdit(outcome);
      setState(() => _done = t('Added'));
    } catch (error) {
      toast(context, _reason(error));
    }
  }

  @override
  Widget build(BuildContext context) {
    final count = widget.session.pageCount;
    return PanelPage(
      title: t('Page numbers'),
      action: _done != null
          ? null
          : ActionButton(
              label: count == 1 ? t('Number the page') : t('Number all {n} pages', {'n': count}),
              icon: Icons.tag_rounded,
              onPressed: _first == null ? null : _number,
            ),
      children: [
        if (_done != null)
          DoneCard(
            title: _done!,
            actions: [
              FilledButton(onPressed: () => Navigator.pop(context), child: Text(t('Done'))),
              TextButton(onPressed: () => setState(() => _done = null), child: Text(t('Add more'))),
            ],
          )
        else ...[
          SectionLabel(t('Position')),
          TileGrid(
            columns: 3,
            spacing: 8,
            children: [
              for (final (position, icon) in _positions)
                SquareTile(
                  icon: icon,
                  label: '',
                  selected: _position == position,
                  onTap: () => setState(() => _position = position),
                ),
            ],
          ),
          SectionLabel(t('Style')),
          TileGrid(
            columns: 3,
            spacing: 8,
            children: [
              for (final style in _NumberStyle.values)
                ChoiceCard(
                  label: () {
                    final (prefix, suffix) = _affixes(style);
                    return '${prefix}1$suffix';
                  }(),
                  chosen: _style == style,
                  onTap: () => setState(() => _style = style),
                ),
            ],
          ),
          LabeledField(
            label: t('Start at'),
            child: TextField(
              controller: _start,
              keyboardType: TextInputType.number,
              decoration: InputDecoration(
                errorText: _first == null ? '1, 2, 3…' : null,
              ),
              onChanged: (_) => setState(() {}),
            ),
          ),
          SectionLabel(t('Header and footer')),
          LabeledField(
            label: t('Header'),
            child: TextField(controller: _header, decoration: InputDecoration(hintText: t('Company name'))),
          ),
          LabeledField(
            label: t('Footer'),
            child: TextField(controller: _footer, decoration: InputDecoration(hintText: t('Page {page} of {pages}'))),
          ),
          const SizedBox(height: 12),
          OutlinedButton(
            onPressed: _headerFooter,
            child: Text(t('Add the header and footer')),
          ),
        ],
      ],
    );
  }
}
