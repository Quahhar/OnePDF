import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:one_pdf_editor/src/app/writer/docx.dart';

/// The same document the web's writer test builds (DOCX_OUT to keep it).
void main() {
  test('builds a Word file', () {
    final bytes = buildDocx(
      const WriterDocument(
        title: 'Quarterly report',
        page: PageSetup(),
        blocks: [
          Paragraph(style: ParagraphStyle.h1, runs: [Run('Quarterly report')]),
          Paragraph(runs: [Run('Sales rose in '), Run('every', bold: true), Run(' region.')]),
          Paragraph(list: ListType.bullet, listId: 1, runs: [Run('North')]),
          Paragraph(list: ListType.bullet, listId: 1, runs: [Run('South')]),
          PageBreak(),
          Paragraph(align: ParaAlign.center, runs: [Run('End', italic: true, underline: true)]),
        ],
      ),
    );
    expect(bytes.sublist(0, 2), [0x50, 0x4b]);
    final out = Platform.environment['DOCX_OUT'];
    if (out != null) File(out).writeAsBytesSync(bytes);
  });
}
