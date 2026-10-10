import 'dart:convert';
import 'dart:typed_data';

import '../outputs.dart';

/// A Word file from what was written in Create PDF, for the engine's own
/// Word-to-PDF converter: the web's builder (OnePDFWeb/web/src/app/writer/
/// docx.ts), so both make the same file from the same writing.

enum PageSize {
  a4('A4', 11906, 16838),
  letter('Letter', 12240, 15840),
  legal('Legal', 12240, 20160),
  a5('A5', 8391, 11906);

  const PageSize(this.english, this.width, this.height);
  final String english;

  /// In twentieths of a point.
  final int width;
  final int height;
}

class PageSetup {
  const PageSetup({
    this.size = PageSize.a4,
    this.landscape = false,
    this.marginMm = 25.4,
  });

  final PageSize size;
  final bool landscape;
  final double marginMm;

  PageSetup copyWith({PageSize? size, bool? landscape, double? marginMm}) =>
      PageSetup(
        size: size ?? this.size,
        landscape: landscape ?? this.landscape,
        marginMm: marginMm ?? this.marginMm,
      );

  ({int width, int height, int margin}) get twips {
    final (w, h) = landscape ? (size.height, size.width) : (size.width, size.height);
    final margin = (marginMm.clamp(0, 60) * 1440 / 25.4).round();
    return (width: w, height: h, margin: margin);
  }
}

class Run {
  const Run(this.text, {this.bold = false, this.italic = false, this.underline = false});

  final String text;
  final bool bold;
  final bool italic;
  final bool underline;
}

enum ParagraphStyle { normal, title, h1, h2, h3, quote }

enum ParaAlign { left, center, right, justify }

enum ListType { bullet, number }

sealed class Block {
  const Block();
}

class Paragraph extends Block {
  const Paragraph({
    this.style = ParagraphStyle.normal,
    this.align = ParaAlign.left,
    this.list,
    this.listId = 0,
    this.runs = const [],
  });

  final ParagraphStyle style;
  final ParaAlign align;
  final ListType? list;

  /// Which list it belongs to, so two lists number from 1 each.
  final int listId;
  final List<Run> runs;
}

class Picture extends Block {
  const Picture(this.image);

  final WriterImage image;
}

class PageBreak extends Block {
  const PageBreak();
}

class WriterImage {
  const WriterImage(this.bytes, {required this.png, required this.width, required this.height});

  final Uint8List bytes;
  final bool png;
  final int width;
  final int height;
}

class WriterDocument {
  const WriterDocument({
    required this.title,
    required this.page,
    required this.blocks,
    this.font = 'Arial',
    this.sizePt = 11,
  });

  final String title;
  final String font;
  final double sizePt;
  final PageSetup page;
  final List<Block> blocks;
}

const _w = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';
const _r = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const _rel = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const _emuPerTwip = 635;

String xmlText(String text) => text
    .replaceAll(RegExp('[\u0000-\u0008\u000B\u000C\u000E-\u001F￾￿]'), '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');

class _Writing {
  _Writing(this.document);

  final WriterDocument document;
  final relationships = <({String id, String type, String target})>[
    (id: 'rIdStyles', type: '$_rel/styles', target: 'styles.xml'),
    (id: 'rIdNumbering', type: '$_rel/numbering', target: 'numbering.xml'),
    (id: 'rIdSettings', type: '$_rel/settings', target: 'settings.xml'),
  ];
  final media = <({String name, Uint8List bytes})>[];
  final lists = <int, ({ListType type, int num})>{};
  var pictures = 0;

  int numbering(ListType type, int list) {
    final known = lists[list];
    if (known != null) return known.num;
    final num = lists.length + 1;
    lists[list] = (type: type, num: num);
    return num;
  }

  String picture(WriterImage image, int contentTwips) {
    if (image.width <= 0 || image.height <= 0) return '';
    final n = media.length + 1;
    final name = 'image$n.${image.png ? 'png' : 'jpeg'}';
    final id = 'rIdImage$n';
    media.add((name: name, bytes: image.bytes));
    relationships.add((id: id, type: '$_rel/image', target: 'media/$name'));
    pictures++;
    // As wide as it is in pixels at 96 dpi, and never wider than the column.
    final cx = (image.width * 9525).clamp(1, contentTwips * _emuPerTwip);
    final cy = (cx * image.height / image.width).round().clamp(1, 1 << 31);
    final p = pictures;
    return '<w:p><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0">'
        '<wp:extent cx="$cx" cy="$cy"/><wp:docPr id="$p" name="Picture $p"/>'
        '<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">'
        '<a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">'
        '<pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">'
        '<pic:nvPicPr><pic:cNvPr id="$p" name="Picture $p"/><pic:cNvPicPr/></pic:nvPicPr>'
        '<pic:blipFill><a:blip r:embed="$id"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>'
        '<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="$cx" cy="$cy"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>'
        '</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>';
  }
}

String _run(Run run) {
  final props = [
    if (run.bold) '<w:b/>',
    if (run.italic) '<w:i/>',
    if (run.underline) '<w:u w:val="single"/>',
  ].join();
  final body = run.text
      .split('\t')
      .indexed
      .map((e) => '${e.$1 > 0 ? '<w:tab/>' : ''}${e.$2.isEmpty ? '' : '<w:t xml:space="preserve">${xmlText(e.$2)}</w:t>'}')
      .join();
  return '<w:r>${props.isEmpty ? '' : '<w:rPr>$props</w:rPr>'}$body</w:r>';
}

const _styleIds = {
  ParagraphStyle.normal: null,
  ParagraphStyle.title: 'Title',
  ParagraphStyle.h1: 'Heading1',
  ParagraphStyle.h2: 'Heading2',
  ParagraphStyle.h3: 'Heading3',
  ParagraphStyle.quote: 'Quote',
};

String _paragraph(_Writing writing, Paragraph p) {
  final props = <String>[];
  final style = _styleIds[p.style];
  if (p.list != null) {
    props
      ..add('<w:pStyle w:val="ListParagraph"/>')
      ..add('<w:numPr><w:ilvl w:val="0"/><w:numId w:val="${writing.numbering(p.list!, p.listId)}"/></w:numPr>');
  } else if (style != null) {
    props.add('<w:pStyle w:val="$style"/>');
  }
  if (p.align != ParaAlign.left) {
    props.add('<w:jc w:val="${p.align == ParaAlign.justify ? 'both' : p.align.name}"/>');
  }
  return '<w:p>${props.isEmpty ? '' : '<w:pPr>${props.join()}</w:pPr>'}${p.runs.map(_run).join()}</w:p>';
}

String _document(_Writing writing) {
  final page = writing.document.page.twips;
  final content = page.width - 2 * page.margin;
  final body = writing.document.blocks.map((block) => switch (block) {
    Paragraph() => _paragraph(writing, block),
    Picture() => writing.picture(block.image, content),
    PageBreak() => '<w:p><w:r><w:br w:type="page"/></w:r></w:p>',
  }).join();
  final landscape = writing.document.page.landscape ? ' w:orient="landscape"' : '';
  final m = page.margin;
  return '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
      '<w:document xmlns:w="$_w" xmlns:r="$_r" '
      'xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" '
      'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">'
      '<w:body>${body.isEmpty ? '<w:p/>' : body}'
      '<w:sectPr><w:pgSz w:w="${page.width}" w:h="${page.height}"$landscape/>'
      '<w:pgMar w:top="$m" w:right="$m" w:bottom="$m" w:left="$m" w:header="708" w:footer="708" w:gutter="0"/>'
      '</w:sectPr></w:body></w:document>';
}

String _styles(WriterDocument document) {
  final font = xmlText(document.font);
  final size = (document.sizePt.clamp(6, 72) * 2).round();
  String heading(String id, String name, int sizePt) =>
      '<w:style w:type="paragraph" w:styleId="$id"><w:name w:val="$name"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>'
      '<w:pPr><w:keepNext/><w:spacing w:before="${sizePt * 12}" w:after="${sizePt * 6}"/></w:pPr>'
      '<w:rPr><w:b/><w:sz w:val="${sizePt * 2}"/></w:rPr></w:style>';
  return '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
      '<w:styles xmlns:w="$_w">'
      '<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="$font" w:hAnsi="$font" w:cs="$font" w:eastAsia="$font"/>'
      '<w:sz w:val="$size"/><w:szCs w:val="$size"/><w:lang w:val="en-GB"/></w:rPr></w:rPrDefault>'
      '<w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>'
      '<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>'
      '<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>'
      '<w:pPr><w:spacing w:after="240"/></w:pPr><w:rPr><w:b/><w:sz w:val="56"/></w:rPr></w:style>'
      '${heading('Heading1', 'heading 1', 20)}${heading('Heading2', 'heading 2', 16)}${heading('Heading3', 'heading 3', 13)}'
      '<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>'
      '<w:pPr><w:ind w:left="567" w:right="567"/></w:pPr><w:rPr><w:i/><w:color w:val="595959"/></w:rPr></w:style>'
      '<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/>'
      '<w:pPr><w:spacing w:after="60"/><w:contextualSpacing/></w:pPr></w:style>'
      '</w:styles>';
}

String _numbering(_Writing writing) {
  String levels(ListType type) => [
    for (var level = 0; level < 9; level++)
      '<w:lvl w:ilvl="$level"><w:start w:val="1"/>'
          '<w:numFmt w:val="${type == ListType.bullet ? 'bullet' : const ['decimal', 'lowerLetter', 'lowerRoman'][level % 3]}"/>'
          '<w:lvlText w:val="${type == ListType.bullet ? const ['•', '◦', '▪'][level % 3] : '%${level + 1}.'}"/><w:lvlJc w:val="left"/>'
          '<w:pPr><w:ind w:left="${720 * (level + 1)}" w:hanging="360"/></w:pPr></w:lvl>',
  ].join();
  final nums = writing.lists.values
      .map((l) => '<w:num w:numId="${l.num}"><w:abstractNumId w:val="${l.type == ListType.bullet ? 0 : 1}"/>'
          '${l.type == ListType.number ? '<w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride>' : ''}</w:num>')
      .join();
  return '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
      '<w:numbering xmlns:w="$_w">'
      '<w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/>${levels(ListType.bullet)}</w:abstractNum>'
      '<w:abstractNum w:abstractNumId="1"><w:multiLevelType w:val="hybridMultilevel"/>${levels(ListType.number)}</w:abstractNum>'
      '$nums</w:numbering>';
}

String _relationships(Iterable<({String id, String type, String target})> list) =>
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
    '${list.map((r) => '<Relationship Id="${r.id}" Type="${r.type}" Target="${xmlText(r.target)}"/>').join()}'
    '</Relationships>';

Uint8List buildDocx(WriterDocument document) {
  final writing = _Writing(document);
  final body = _document(writing);
  final now = '${DateTime.now().toUtc().toIso8601String().split('.').first}Z';
  OutFile file(String name, String text) =>
      OutFile(name, Uint8List.fromList(utf8.encode(text)), 'application/xml');
  return storedZip([
    file(
      '[Content_Types].xml',
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
          '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
          '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
          '<Default Extension="xml" ContentType="application/xml"/>'
          '<Default Extension="png" ContentType="image/png"/>'
          '<Default Extension="jpeg" ContentType="image/jpeg"/>'
          '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
          '<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>'
          '<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>'
          '<Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>'
          '<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>'
          '</Types>',
    ),
    file('_rels/.rels', _relationships([
      (id: 'rId1', type: '$_rel/officeDocument', target: 'word/document.xml'),
      (id: 'rId2', type: 'http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties', target: 'docProps/core.xml'),
    ])),
    file(
      'docProps/core.xml',
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
          '<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" '
          'xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" '
          'xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">'
          '<dc:title>${xmlText(document.title)}</dc:title><dc:creator>OnePDF</dc:creator>'
          '<dcterms:created xsi:type="dcterms:W3CDTF">$now</dcterms:created>'
          '<dcterms:modified xsi:type="dcterms:W3CDTF">$now</dcterms:modified>'
          '</cp:coreProperties>',
    ),
    file('word/document.xml', body),
    file('word/styles.xml', _styles(document)),
    file('word/numbering.xml', _numbering(writing)),
    file('word/settings.xml',
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:settings xmlns:w="$_w"><w:defaultTabStop w:val="720"/></w:settings>'),
    file('word/_rels/document.xml.rels', _relationships(writing.relationships)),
    for (final m in writing.media) OutFile('word/media/${m.name}', m.bytes, 'image/*'),
  ]);
}

/// As many empty pages as asked for, in the paper chosen.
WriterDocument blankDocument(PageSetup page, int count) => WriterDocument(
  title: 'Blank',
  page: page,
  blocks: [
    for (var i = 0; i < count.clamp(1, 200); i++) ...[
      if (i > 0) const PageBreak(),
      const Paragraph(),
    ],
  ],
);
