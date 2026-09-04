import 'package:flutter/material.dart';

import '../../pdf_ocr.dart';
import '../../rust/api/pdf_canvas.dart' as pdf;
import '../../session.dart';
import '../common.dart';

/// Scan recognition.
///
/// The engine decides which pages have no text layer and therefore need OCR,
/// validates every recognised box, and writes the text back onto the page. The
/// recognition itself comes from the operating system — ML Kit on Android —
/// because that is where a good engine actually lives.
class OcrPanel extends StatefulWidget {
  const OcrPanel({super.key, required this.session});

  final PdfSession session;

  @override
  State<OcrPanel> createState() => _OcrPanelState();
}

class _OcrPanelState extends State<OcrPanel> {
  final _coordinator = PdfOcrCoordinator();
  var _scripts = {PdfOcrScript.latin};
  int _dpi = 216;
  bool _running = false;
  PdfOcrRunResult? _result;

  @override
  Widget build(BuildContext context) {
    final plan = pdf.pdfOcrPlan(id: widget.session.id);

    return Scaffold(
      appBar: AppBar(title: const Text('Scan & OCR')),
      body: ListView(
        children: [
          ListTile(
            leading: const Icon(Icons.document_scanner_outlined),
            title: Text('${plan.pages.length} pages need recognition'),
            subtitle: const Text(
              'A page qualifies when it carries no text layer of its own.',
            ),
          ),
          const SectionHeader('Scripts'),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: Wrap(
              spacing: 8,
              children: [
                for (final script in PdfOcrScript.values)
                  FilterChip(
                    label: Text(script.name),
                    selected: _scripts.contains(script),
                    onSelected: (selected) => setState(() {
                      _scripts = {
                        ...(_scripts..remove(script)),
                        if (selected) script,
                      };
                      if (_scripts.isEmpty) _scripts = {PdfOcrScript.latin};
                    }),
                  ),
              ],
            ),
          ),
          ListTile(
            title: Text('Resolution · $_dpi dpi'),
            subtitle: Slider(
              value: _dpi.toDouble(),
              min: 96,
              max: 360,
              divisions: 11,
              onChanged: (value) => setState(() => _dpi = value.round()),
            ),
          ),
          Padding(
            padding: const EdgeInsets.all(16),
            child: FilledButton.icon(
              onPressed: _running || plan.pages.isEmpty ? null : _run,
              icon: _running
                  ? const SizedBox(
                      width: 18,
                      height: 18,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    )
                  : const Icon(Icons.play_arrow),
              label: Text(_running ? 'Recognising…' : 'Recognise pages'),
            ),
          ),
          if (_result != null) ...[
            const SectionHeader('Result'),
            ListTile(
              title: Text('${_result!.pagesApplied} pages applied'),
              subtitle: Text(
                '${_result!.wordsAdded} words added · '
                '${_result!.remainingPages} pages still without text',
              ),
            ),
          ],
          const SectionHeader('Recognised layers'),
          ListTile(
            leading: const Icon(Icons.save_outlined),
            title: const Text('Persist the OCR layer'),
            subtitle: const Text(
              'Write the recognised text into the file as an invisible text '
              'layer, so it stays searchable elsewhere.',
            ),
            onTap: () {
              final outcome = guardSync(
                context,
                () => pdf.persistPdfOcrLayer(
                  id: widget.session.id,
                  pageIndices: [
                    for (var index = 0;
                        index < widget.session.pageCount;
                        index++)
                      index,
                  ],
                ),
                success: 'OCR layer written',
              );
              if (outcome != null) widget.session.applyDocumentEdit(outcome);
            },
          ),
          ListTile(
            leading: const Icon(Icons.delete_sweep_outlined),
            title: const Text('Clear recognised text'),
            onTap: () {
              guardSync(
                context,
                () => pdf.clearPdfOcr(
                  id: widget.session.id,
                  pageIndices: [
                    for (var index = 0;
                        index < widget.session.pageCount;
                        index++)
                      index,
                  ],
                ),
                success: 'Recognised text cleared',
              );
              widget.session.invalidate();
              setState(() {});
            },
          ),
        ],
      ),
    );
  }

  Future<void> _run() async {
    setState(() => _running = true);
    final bytes = await widget.session.bytes();
    if (!mounted) return;
    final result = await guard(
      context,
      () => _coordinator.recognizeScannedPages(
        documentId: widget.session.id,
        pdfBytes: bytes,
        dpi: _dpi,
        scripts: _scripts,
      ),
    );
    if (!mounted) return;
    widget.session.invalidate();
    setState(() {
      _running = false;
      _result = result;
    });
  }
}
