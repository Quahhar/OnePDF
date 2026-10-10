import 'package:flutter/material.dart';

import '../ui/tools.dart';
import 'i18n.dart';

/// Everything a person can do to an open file, as the editor's tools sheet
/// offers it: the web's catalog (OnePDFWeb/web/src/app/catalog.ts).
///
/// A *tool* is armed and used on the page; a *panel* acts on the whole file.
/// Both are listed once, here, so the sheet, its search and the Tools tab are
/// all built from the same entries.
enum PanelName {
  comments,
  forms,
  sign,
  pages,
  compress,
  merge,
  split,
  convert,
  watermark,
  pageNumbers,
  protect,
  ocr,
  find,
  outline,
  properties,
  accessibility,
}

/// What Convert can make of the open PDF.
enum ConvertFormat { word, excel, powerpoint, jpg, png, text, markdown }

/// Where an entry leads: a tool to arm, or a panel to open, perhaps already
/// set up (Convert with Word chosen).
@immutable
class Target {
  const Target.tool(Tool this.tool) : panel = null, format = null;
  const Target.panel(PanelName this.panel, {this.format}) : tool = null;

  final Tool? tool;
  final PanelName? panel;
  final ConvertFormat? format;
}

/// The headings of the tools sheet, by what a person is trying to do.
enum Section {
  edit('Edit'),
  comment('Comment'),
  draw('Draw'),
  insert('Insert'),
  fillSign('Fill & sign'),
  organize('Organize'),
  protect('Protect'),
  textInfo('Text & info');

  const Section(this.english);
  final String english;
  String get label => t(english);
}

@immutable
class CatalogEntry {
  const CatalogEntry({
    required this.english,
    required this.section,
    required this.icon,
    required this.target,
    this.keywords = const [],
  });

  final String english;
  final Section section;
  final IconData icon;
  final Target target;
  final List<String> keywords;

  String get label => t(english);
}

Section _sectionOf(ToolGroup group) => switch (group) {
  ToolGroup.edit => Section.edit,
  ToolGroup.comment => Section.comment,
  ToolGroup.draw => Section.draw,
  ToolGroup.insert => Section.insert,
  ToolGroup.protect => Section.protect,
};

/// The tool's name in the sheet: Select reads as "Edit text" there, as on
/// the web.
String toolEnglish(Tool tool) => tool == Tool.select ? 'Edit text' : tool.label;

IconData toolIcon(Tool tool) => switch (tool) {
  Tool.select => Icons.text_fields_rounded,
  Tool.text => Icons.title_rounded,
  Tool.textBox => Icons.crop_square_rounded,
  Tool.highlight => Icons.border_color_outlined,
  Tool.underline => Icons.format_underlined_rounded,
  Tool.strikeOut => Icons.format_strikethrough_rounded,
  Tool.squiggly => Icons.gesture_rounded,
  Tool.note => Icons.sticky_note_2_outlined,
  Tool.ink => Icons.draw_outlined,
  Tool.rectangle => Icons.crop_din_rounded,
  Tool.ellipse => Icons.circle_outlined,
  Tool.line => Icons.horizontal_rule_rounded,
  Tool.arrow => Icons.north_east_rounded,
  Tool.polygon => Icons.pentagon_outlined,
  Tool.image => Icons.image_outlined,
  Tool.link => Icons.link_rounded,
  Tool.stamp => Icons.approval_outlined,
  Tool.redact => Icons.format_color_fill_rounded,
};

const _toolKeywords = <Tool, List<String>>{
  Tool.select: ['edit', 'type', 'retype', 'change text', 'move', 'paragraph'],
  Tool.text: ['type', 'write', 'insert text', 'new text', 'label'],
  Tool.highlight: ['marker', 'highlighter', 'mark'],
  Tool.underline: ['mark', 'line under'],
  Tool.strikeOut: ['strikethrough', 'cross out'],
  Tool.squiggly: ['wavy', 'squiggle'],
  Tool.note: ['comment', 'sticky note', 'annotation'],
  Tool.textBox: ['callout', 'free text', 'comment'],
  Tool.ink: ['pen', 'draw', 'signature', 'scribble', 'handwriting'],
  Tool.rectangle: ['square', 'box', 'shape'],
  Tool.ellipse: ['circle', 'oval', 'shape'],
  Tool.line: ['rule', 'shape'],
  Tool.arrow: ['pointer', 'shape'],
  Tool.polygon: ['shape', 'outline'],
  Tool.image: ['picture', 'photo', 'png', 'jpg', 'logo'],
  Tool.link: ['url', 'hyperlink', 'web address'],
  Tool.stamp: ['approved', 'paid', 'draft', 'confidential'],
  Tool.redact: ['black out', 'censor', 'hide', 'remove', 'private'],
};

const panelEntries = <PanelName, CatalogEntry>{
  PanelName.comments: CatalogEntry(
    english: 'All comments',
    section: Section.comment,
    icon: Icons.forum_outlined,
    target: Target.panel(PanelName.comments),
    keywords: ['annotations', 'notes', 'review', 'list'],
  ),
  PanelName.forms: CatalogEntry(
    english: 'Fill form',
    section: Section.fillSign,
    icon: Icons.check_box_outlined,
    target: Target.panel(PanelName.forms),
    keywords: ['form fields', 'checkbox', 'fill in', 'field'],
  ),
  PanelName.sign: CatalogEntry(
    english: 'Sign',
    section: Section.fillSign,
    icon: Icons.draw_rounded,
    target: Target.panel(PanelName.sign),
    keywords: ['signature', 'certificate', 'digital', 'certify', 'verify'],
  ),
  PanelName.pages: CatalogEntry(
    english: 'Pages',
    section: Section.organize,
    icon: Icons.auto_awesome_mosaic_outlined,
    target: Target.panel(PanelName.pages),
    keywords: ['rotate', 'reorder', 'insert page', 'delete page', 'duplicate'],
  ),
  PanelName.compress: CatalogEntry(
    english: 'Compress',
    section: Section.organize,
    icon: Icons.compress_rounded,
    target: Target.panel(PanelName.compress),
    keywords: ['shrink', 'optimise', 'optimize', 'reduce size', 'smaller'],
  ),
  PanelName.merge: CatalogEntry(
    english: 'Merge',
    section: Section.organize,
    icon: Icons.merge_rounded,
    target: Target.panel(PanelName.merge),
    keywords: ['combine', 'join', 'append', 'add files'],
  ),
  PanelName.split: CatalogEntry(
    english: 'Split',
    section: Section.organize,
    icon: Icons.call_split_rounded,
    target: Target.panel(PanelName.split),
    keywords: ['extract', 'separate', 'pages', 'cut'],
  ),
  PanelName.convert: CatalogEntry(
    english: 'Convert',
    section: Section.organize,
    icon: Icons.swap_horiz_rounded,
    target: Target.panel(PanelName.convert),
    keywords: [
      'export', 'save as', 'word', 'docx', 'excel', 'xlsx', 'powerpoint',
      'pptx', 'jpg', 'png', 'image', 'text', 'txt', 'markdown',
    ],
  ),
  PanelName.watermark: CatalogEntry(
    english: 'Watermark',
    section: Section.insert,
    icon: Icons.water_drop_outlined,
    target: Target.panel(PanelName.watermark),
    keywords: ['confidential', 'draft', 'logo', 'background text'],
  ),
  PanelName.pageNumbers: CatalogEntry(
    english: 'Page numbers',
    section: Section.insert,
    icon: Icons.tag_rounded,
    target: Target.panel(PanelName.pageNumbers),
    keywords: ['numbering', 'footer', 'header', 'bates'],
  ),
  PanelName.protect: CatalogEntry(
    english: 'Password',
    section: Section.protect,
    icon: Icons.lock_outline_rounded,
    target: Target.panel(PanelName.protect),
    keywords: ['encrypt', 'lock', 'security', 'protect', 'unlock'],
  ),
  PanelName.ocr: CatalogEntry(
    english: 'OCR',
    section: Section.textInfo,
    icon: Icons.document_scanner_outlined,
    target: Target.panel(PanelName.ocr),
    keywords: ['recognise', 'recognize', 'scan', 'scanned', 'read text'],
  ),
  PanelName.find: CatalogEntry(
    english: 'Find',
    section: Section.textInfo,
    icon: Icons.search_rounded,
    target: Target.panel(PanelName.find),
    keywords: ['search', 'look for', 'locate', 'replace'],
  ),
  PanelName.outline: CatalogEntry(
    english: 'Bookmarks',
    section: Section.textInfo,
    icon: Icons.bookmark_outline_rounded,
    target: Target.panel(PanelName.outline),
    keywords: ['outline', 'navigation', 'contents', 'toc', 'chapters'],
  ),
  PanelName.properties: CatalogEntry(
    english: 'Document info',
    section: Section.textInfo,
    icon: Icons.info_outline_rounded,
    target: Target.panel(PanelName.properties),
    keywords: ['metadata', 'properties', 'title', 'author', 'subject'],
  ),
  PanelName.accessibility: CatalogEntry(
    english: 'Accessibility',
    section: Section.textInfo,
    icon: Icons.accessibility_new_rounded,
    target: Target.panel(PanelName.accessibility),
    keywords: ['tags', 'alt text', 'screen reader', 'language'],
  ),
};

/// Every entry, in the order the sheet shows them.
final List<CatalogEntry> catalog = () {
  final entries = <CatalogEntry>[
    for (final group in ToolGroup.values)
      for (final tool in group.tools)
        CatalogEntry(
          english: toolEnglish(tool),
          section: _sectionOf(group),
          icon: toolIcon(tool),
          target: Target.tool(tool),
          keywords: _toolKeywords[tool] ?? const [],
        ),
    ...panelEntries.values,
  ];
  final ordered = [...entries]
    ..sort((a, b) {
      final bySection = a.section.index.compareTo(b.section.index);
      return bySection != 0 ? bySection : entries.indexOf(a) - entries.indexOf(b);
    });
  return ordered;
}();

/// How well a query matches, higher is better, 0 for no match: the web's rule.
int score(String query, String label, List<String> keywords) {
  final wanted = query.trim().toLowerCase();
  if (wanted.isEmpty) return 1;
  final title = label.toLowerCase();
  if (title == wanted) return 100;
  if (title.startsWith(wanted)) return 80;
  final words = [title, ...keywords.map((k) => k.toLowerCase())];
  if (words.any((w) => w == wanted)) return 70;
  if (words.any(
    (w) => w.startsWith(wanted) || w.split(RegExp(r'\s+')).any((p) => p.startsWith(wanted)),
  )) {
    return 50;
  }
  if (title.contains(wanted)) return 40;
  if (words.any((w) => w.contains(wanted))) return 30;
  final parts = wanted.split(RegExp(r'\s+')).where((p) => p.isNotEmpty).toList();
  final haystack = words.join(' ');
  if (parts.length > 1 && parts.every(haystack.contains)) return 20;
  return 0;
}

List<CatalogEntry> searchCatalog(String query) {
  final ranked = <(CatalogEntry, int, int)>[];
  for (var i = 0; i < catalog.length; i++) {
    final entry = catalog[i];
    final rank = score(query, entry.label, [...entry.keywords, entry.english]);
    if (rank > 0) ranked.add((entry, rank, i));
  }
  ranked.sort((a, b) => b.$2 != a.$2 ? b.$2 - a.$2 : a.$3 - b.$3);
  return [for (final r in ranked) r.$1];
}

// ------------------------------------------------------------- Tools tab --

/// What a Tools-tab entry asks the person to pick.
enum Input { pdf, pdfs, images, word, excel, powerpoint, text, none }

/// The headings of the Tools tab: the web's site categories.
enum ToolCategory {
  convertFrom('Convert from PDF'),
  convertTo('Convert to PDF'),
  editSign('Edit & sign'),
  organize('Organize'),
  security('Security & scans');

  const ToolCategory(this.english);
  final String english;
  String get label => t(english);
}

/// One job on the Tools tab: the web's tool pages
/// (OnePDFWeb/web/src/site/pages.ts), each opening a file onto its target.
@immutable
class ToolJob {
  const ToolJob(this.english, this.category, this.icon, this.input, [this.target]);

  final String english;
  final ToolCategory? category;
  final IconData icon;
  final Input input;

  /// Null: the file is turned into a PDF and opened, or (for Create PDF) a
  /// new one is written.
  final Target? target;

  String get label => t(english);
}

const _word = Icons.description_outlined;
const _sheet = Icons.table_chart_outlined;
const _slides = Icons.slideshow_outlined;
const _picture = Icons.image_outlined;
const _textIcon = Icons.title_rounded;

/// The two at the top, then the rest by category, in the web's order.
const featuredJobs = <ToolJob>[
  ToolJob('Edit PDF', null, Icons.edit_outlined, Input.pdf, Target.tool(Tool.select)),
  ToolJob('Create PDF', null, Icons.note_add_outlined, Input.none),
];

const toolJobs = <ToolJob>[
  ToolJob('PDF to Word', ToolCategory.convertFrom, _word, Input.pdf,
      Target.panel(PanelName.convert, format: ConvertFormat.word)),
  ToolJob('PDF to Excel', ToolCategory.convertFrom, _sheet, Input.pdf,
      Target.panel(PanelName.convert, format: ConvertFormat.excel)),
  ToolJob('PDF to PowerPoint', ToolCategory.convertFrom, _slides, Input.pdf,
      Target.panel(PanelName.convert, format: ConvertFormat.powerpoint)),
  ToolJob('PDF to JPG', ToolCategory.convertFrom, _picture, Input.pdf,
      Target.panel(PanelName.convert, format: ConvertFormat.jpg)),
  ToolJob('PDF to PNG', ToolCategory.convertFrom, _picture, Input.pdf,
      Target.panel(PanelName.convert, format: ConvertFormat.png)),
  ToolJob('PDF to Text', ToolCategory.convertFrom, _textIcon, Input.pdf,
      Target.panel(PanelName.convert, format: ConvertFormat.text)),
  ToolJob('Word to PDF', ToolCategory.convertTo, _word, Input.word),
  ToolJob('Excel to PDF', ToolCategory.convertTo, _sheet, Input.excel),
  ToolJob('PowerPoint to PDF', ToolCategory.convertTo, _slides, Input.powerpoint),
  ToolJob('JPG to PDF', ToolCategory.convertTo, _picture, Input.images),
  ToolJob('PNG to PDF', ToolCategory.convertTo, _picture, Input.images),
  ToolJob('Text to PDF', ToolCategory.convertTo, _textIcon, Input.text),
  ToolJob('Add text to PDF', ToolCategory.editSign, _textIcon, Input.pdf,
      Target.tool(Tool.text)),
  ToolJob('Annotate PDF', ToolCategory.editSign, Icons.border_color_outlined,
      Input.pdf, Target.tool(Tool.highlight)),
  ToolJob('Add image to PDF', ToolCategory.editSign, _picture, Input.pdf,
      Target.tool(Tool.image)),
  ToolJob('Fill PDF form', ToolCategory.editSign, Icons.check_box_outlined,
      Input.pdf, Target.panel(PanelName.forms)),
  ToolJob('Sign PDF', ToolCategory.editSign, Icons.draw_rounded, Input.pdf,
      Target.panel(PanelName.sign)),
  ToolJob('Redact PDF', ToolCategory.editSign, Icons.format_color_fill_rounded,
      Input.pdf, Target.tool(Tool.redact)),
  ToolJob('Watermark PDF', ToolCategory.editSign, Icons.water_drop_outlined,
      Input.pdf, Target.panel(PanelName.watermark)),
  ToolJob('Add page numbers', ToolCategory.editSign, Icons.tag_rounded,
      Input.pdf, Target.panel(PanelName.pageNumbers)),
  ToolJob('Merge PDF', ToolCategory.organize, Icons.merge_rounded, Input.pdfs,
      Target.panel(PanelName.merge)),
  ToolJob('Split PDF', ToolCategory.organize, Icons.call_split_rounded,
      Input.pdf, Target.panel(PanelName.split)),
  ToolJob('Compress PDF', ToolCategory.organize, Icons.compress_rounded,
      Input.pdf, Target.panel(PanelName.compress)),
  ToolJob('Rotate PDF', ToolCategory.organize, Icons.rotate_right_rounded,
      Input.pdf, Target.panel(PanelName.pages)),
  ToolJob('Delete PDF pages', ToolCategory.organize, Icons.delete_outline_rounded,
      Input.pdf, Target.panel(PanelName.pages)),
  ToolJob('Organize PDF', ToolCategory.organize,
      Icons.auto_awesome_mosaic_outlined, Input.pdf, Target.panel(PanelName.pages)),
  ToolJob('Extract PDF pages', ToolCategory.organize, Icons.call_split_rounded,
      Input.pdf, Target.panel(PanelName.split)),
  ToolJob('Protect PDF', ToolCategory.security, Icons.lock_outline_rounded,
      Input.pdf, Target.panel(PanelName.protect)),
  ToolJob('Unlock PDF', ToolCategory.security, Icons.lock_open_rounded,
      Input.pdf, Target.panel(PanelName.protect)),
  ToolJob('OCR PDF', ToolCategory.security, Icons.document_scanner_outlined,
      Input.pdf, Target.panel(PanelName.ocr)),
];
