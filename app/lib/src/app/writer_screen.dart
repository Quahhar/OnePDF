import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../files.dart';
import '../rust/api/document.dart' as doc;
import '../ui/common.dart' show confirm;
import '../ui/tools.dart' show Tool;
import 'catalog.dart' show Target;
import 'i18n.dart';
import 'opener.dart';
import 'outputs.dart';
import 'theme.dart';
import 'widgets.dart';
import 'writer/docx.dart';
import 'writer/rich_controller.dart';

/// Create PDF: a page to write on, with a phone's worth of formatting, made
/// into a PDF by the engine's Word converter, as the web does.
class WriterScreen extends StatefulWidget {
  const WriterScreen({super.key});

  @override
  State<WriterScreen> createState() => _WriterScreenState();
}

enum _Kind { text, picture, pageBreak }

class _Block {
  _Block.text({this.style = ParagraphStyle.normal, this.list, this.align = ParaAlign.left, String words = '', List<int>? marks})
    : kind = _Kind.text,
      image = null,
      controller = RichController(words, marks),
      focus = FocusNode();

  _Block.picture(WriterImage this.image)
    : kind = _Kind.picture,
      style = ParagraphStyle.normal,
      align = ParaAlign.left,
      controller = null,
      focus = null;

  _Block.pageBreak()
    : kind = _Kind.pageBreak,
      style = ParagraphStyle.normal,
      align = ParaAlign.left,
      image = null,
      controller = null,
      focus = null;

  final _Kind kind;
  ParagraphStyle style;
  ListType? list;
  ParaAlign align;
  final WriterImage? image;
  final RichController? controller;
  final FocusNode? focus;

  void dispose() {
    controller?.dispose();
    focus?.dispose();
  }
}

class _WriterScreenState extends State<WriterScreen> {
  final _name = TextEditingController();
  final _blocks = <_Block>[];
  var _page = const PageSetup();
  _Block? _current;
  var _working = false;

  @override
  void initState() {
    super.initState();
    _insert(0, _Block.text());
    WidgetsBinding.instance.addPostFrameCallback((_) => _blocks.first.focus?.requestFocus());
  }

  @override
  void dispose() {
    _name.dispose();
    for (final block in _blocks) {
      block.dispose();
    }
    super.dispose();
  }

  bool get _empty => _blocks.every(
    (b) => b.kind == _Kind.text && b.controller!.words.trim().isEmpty,
  );

  // ------------------------------------------------------------- blocks --

  void _insert(int index, _Block block) {
    _blocks.insert(index, block);
    final controller = block.controller;
    if (controller == null) return;
    controller.addListener(() => _changed(block));
    controller.onJoin = () => _join(block);
    block.focus!.addListener(() {
      if (block.focus!.hasFocus) setState(() => _current = block);
    });
  }

  /// Enter splits a paragraph: what follows the caret becomes the next one.
  void _changed(_Block block) {
    final controller = block.controller!;
    final words = controller.words;
    final cut = words.indexOf('\n');
    if (cut < 0) {
      setState(() {});
      return;
    }
    final marks = controller.wordMarks;
    final before = words.substring(0, cut);
    final after = words.substring(cut + 1);
    // Enter on an empty list item ends the list.
    if (block.list != null && before.isEmpty && after.isEmpty) {
      controller.setWords('', const []);
      setState(() => block.list = null);
      return;
    }
    controller.setWords(before, marks.sublist(0, cut));
    final next = _Block.text(
      style: switch (block.style) {
        ParagraphStyle.normal || ParagraphStyle.quote when block.list == null => block.style,
        _ => ParagraphStyle.normal,
      },
      list: block.list,
      align: block.align,
      words: after,
      marks: marks.sublist(cut + 1),
    );
    next.controller!.value = next.controller!.value.copyWith(
      selection: const TextSelection.collapsed(offset: 1),
    );
    setState(() => _insert(_blocks.indexOf(block) + 1, next));
    WidgetsBinding.instance.addPostFrameCallback((_) => next.focus!.requestFocus());
  }

  /// Backspace at the start of a paragraph joins it to the one before.
  void _join(_Block block) {
    final index = _blocks.indexOf(block);
    if (index < 0) return;
    final controller = block.controller!;
    final words = controller.words;
    final marks = controller.wordMarks;
    final previous = index > 0 ? _blocks[index - 1] : null;
    if (previous == null) {
      controller.setWords(words, marks, caret: 0);
      return;
    }
    if (previous.kind != _Kind.text) {
      // Backspace after a picture or a break takes that away.
      controller.setWords(words, marks, caret: 0);
      setState(() => _blocks.removeAt(index - 1).dispose());
      return;
    }
    final into = previous.controller!;
    final caret = into.words.length;
    into.setWords(into.words + words, [...into.wordMarks, ...marks], caret: caret);
    setState(() => _blocks.removeAt(index));
    previous.focus!.requestFocus();
    WidgetsBinding.instance.addPostFrameCallback((_) => block.dispose());
  }

  _Block get _target {
    final current = _current;
    if (current != null && _blocks.contains(current)) return current;
    return _blocks.lastWhere((b) => b.kind == _Kind.text, orElse: () => _blocks.last);
  }

  void _setStyle(ParagraphStyle style, {ListType? list}) {
    final block = _target;
    if (block.kind != _Kind.text) return;
    setState(() {
      block.style = list == null ? style : ParagraphStyle.normal;
      block.list = list;
    });
  }

  void _toggleList(ListType type) {
    final block = _target;
    _setStyle(ParagraphStyle.normal, list: block.list == type ? null : type);
  }

  void _cycleAlign() {
    final block = _target;
    if (block.kind != _Kind.text) return;
    setState(() => block.align = ParaAlign.values[(block.align.index + 1) % 3]);
  }

  /// A picture or a page break goes after the paragraph being written in,
  /// with a fresh paragraph after it to carry on in.
  void _insertAfterCurrent(_Block block) {
    final at = _blocks.indexOf(_target) + 1;
    final next = _Block.text();
    setState(() {
      _insert(at, block);
      _insert(at + 1, next);
    });
    WidgetsBinding.instance.addPostFrameCallback((_) => next.focus!.requestFocus());
  }

  Future<void> _addPicture() async {
    final picked = await Files.pickImage();
    if (picked == null || !mounted) return;
    try {
      final codec = await ui.instantiateImageCodec(picked.bytes);
      final frame = await codec.getNextFrame();
      final png = picked.bytes.length > 4 && picked.bytes[0] == 0x89 && picked.bytes[1] == 0x50;
      _insertAfterCurrent(_Block.picture(WriterImage(
        picked.bytes,
        png: png,
        width: frame.image.width,
        height: frame.image.height,
      )));
      frame.image.dispose();
    } catch (_) {
      if (mounted) toast(context, t('That file couldn’t be opened.'));
    }
  }

  // ------------------------------------------------------------- making --

  WriterDocument _document() {
    final blocks = <Block>[];
    var listId = 0;
    ListType? previousList;
    for (final block in _blocks) {
      switch (block.kind) {
        case _Kind.picture:
          blocks.add(Picture(block.image!));
        case _Kind.pageBreak:
          blocks.add(const PageBreak());
        case _Kind.text:
          final controller = block.controller!;
          final words = controller.words;
          final marks = controller.wordMarks;
          final runs = <Run>[];
          var start = 0;
          for (var i = 1; i <= words.length; i++) {
            if (i == words.length || marks[i] != marks[start]) {
              final m = marks.isEmpty ? 0 : marks[start];
              runs.add(Run(
                words.substring(start, i),
                bold: m & Marks.bold != 0,
                italic: m & Marks.italic != 0,
                underline: m & Marks.underline != 0,
              ));
              start = i;
            }
          }
          if (block.list != null && block.list != previousList) listId++;
          blocks.add(Paragraph(
            style: block.style,
            align: block.align,
            list: block.list,
            listId: listId,
            runs: runs,
          ));
      }
      previousList = block.kind == _Kind.text ? block.list : null;
    }
    return WriterDocument(title: _title, page: _page, blocks: blocks);
  }

  String get _title {
    final typed = _name.text.trim();
    return typed.isEmpty ? t('Untitled document') : typed;
  }

  Future<void> _make(WriterDocument document, {Target? target}) async {
    setState(() => _working = true);
    try {
      final made = await doc.officeToPdfDocument(bytes: buildDocx(document));
      if (!mounted) return;
      await Opener.openBytes(context, made.bytes, '${document.title}.pdf', made: true, target: target);
    } catch (error) {
      if (mounted) toast(context, '$error');
    } finally {
      if (mounted) setState(() => _working = false);
    }
  }

  Future<void> _create() async {
    if (_empty) {
      toast(context, t('Write something first, or start with blank pages.'));
      return;
    }
    await _make(_document());
  }

  Future<void> _saveWord() async {
    final bytes = buildDocx(_document());
    await saveOut(
      context,
      [OutFile('$_title.docx', bytes, 'application/vnd.openxmlformats-officedocument.wordprocessingml.document')],
      zipName: '$_title.zip',
    );
  }

  Future<void> _close() async {
    if (_empty || await confirm(context, title: t('Discard'), confirmLabel: t('Discard'), destructive: true)) {
      if (mounted) Navigator.of(context).pop();
    }
  }

  Future<void> _pageSheet() async {
    var pages = 1;
    await showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (context) => StatefulBuilder(
        builder: (context, setSheet) {
          void update(PageSetup page) {
            setSheet(() {});
            setState(() => _page = page);
          }

          return SafeArea(
            child: SingleChildScrollView(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  SectionLabel(t('Paper'), padding: const EdgeInsets.fromLTRB(4, 0, 4, 10)),
                  TileGrid(
                    columns: 4,
                    spacing: 8,
                    children: [
                      for (final size in PageSize.values)
                        SquareTile(
                          icon: Icons.description_outlined,
                          label: t(size.english),
                          selected: _page.size == size,
                          onTap: () => update(_page.copyWith(size: size)),
                        ),
                    ],
                  ),
                  SectionLabel(t('Orientation')),
                  TileGrid(
                    spacing: 8,
                    children: [
                      ChoiceCard(
                        label: t('Portrait'),
                        icon: Icons.crop_portrait_rounded,
                        chosen: !_page.landscape,
                        onTap: () => update(_page.copyWith(landscape: false)),
                      ),
                      ChoiceCard(
                        label: t('Landscape'),
                        icon: Icons.crop_landscape_rounded,
                        chosen: _page.landscape,
                        onTap: () => update(_page.copyWith(landscape: true)),
                      ),
                    ],
                  ),
                  SectionLabel(t('Margins')),
                  TileGrid(
                    columns: 3,
                    spacing: 8,
                    children: [
                      for (final (label, mm) in const [('Narrow', 12.7), ('Normal', 25.4), ('Wide', 38.1)])
                        ChoiceCard(
                          label: t(label),
                          chosen: _page.marginMm == mm,
                          onTap: () => update(_page.copyWith(marginMm: mm)),
                        ),
                    ],
                  ),
                  SectionLabel(t('Blank pages')),
                  Row(
                    children: [
                      IconButton.outlined(
                        tooltip: t('Less'),
                        onPressed: pages > 1 ? () => setSheet(() => pages--) : null,
                        icon: const Icon(Icons.remove_rounded),
                      ),
                      Expanded(
                        child: Text(
                          tn('{n} page', '{n} pages', pages),
                          textAlign: TextAlign.center,
                          style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w600),
                        ),
                      ),
                      IconButton.outlined(
                        tooltip: t('More'),
                        onPressed: pages < 200 ? () => setSheet(() => pages++) : null,
                        icon: const Icon(Icons.add_rounded),
                      ),
                    ],
                  ),
                  const SizedBox(height: 12),
                  OutlinedButton.icon(
                    icon: const Icon(Icons.note_add_outlined),
                    onPressed: () {
                      Navigator.pop(context);
                      _make(blankDocument(_page, pages), target: const Target.tool(Tool.text));
                    },
                    label: Text(t('Make blank PDF')),
                  ),
                ],
              ),
            ),
          );
        },
      ),
    );
  }

  // ---------------------------------------------------------------- page --

  TextStyle _styleOf(_Block block, Palette p) => switch (block.style) {
    ParagraphStyle.title => const TextStyle(fontSize: 30, fontWeight: FontWeight.w700, height: 1.2),
    ParagraphStyle.h1 => const TextStyle(fontSize: 24, fontWeight: FontWeight.w700, height: 1.25),
    ParagraphStyle.h2 => const TextStyle(fontSize: 20, fontWeight: FontWeight.w700, height: 1.3),
    ParagraphStyle.h3 => const TextStyle(fontSize: 17, fontWeight: FontWeight.w700, height: 1.3),
    ParagraphStyle.quote => const TextStyle(fontSize: 16, fontStyle: FontStyle.italic, color: Color(0xFF595959), height: 1.45),
    ParagraphStyle.normal => const TextStyle(fontSize: 16, height: 1.45),
  }.copyWith(fontFamily: kBodyFont, color: block.style == ParagraphStyle.quote ? null : const Color(0xFF1A1A1A));

  Widget _blockView(int index, Palette p) {
    final block = _blocks[index];
    switch (block.kind) {
      case _Kind.pageBreak:
        return _Removable(
          onRemove: () => setState(() => _blocks.removeAt(index).dispose()),
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: 12),
            child: Row(
              children: [
                Expanded(child: Divider(color: p.n400, thickness: 1.5)),
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 8),
                  child: Icon(Icons.insert_page_break_outlined, size: 18, color: p.n600),
                ),
                Expanded(child: Divider(color: p.n400, thickness: 1.5)),
              ],
            ),
          ),
        );
      case _Kind.picture:
        return _Removable(
          onRemove: () => setState(() => _blocks.removeAt(index).dispose()),
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: 6),
            child: Image.memory(block.image!.bytes, fit: BoxFit.contain),
          ),
        );
      case _Kind.text:
        var number = 1;
        for (var i = index - 1; i >= 0 && _blocks[i].kind == _Kind.text && _blocks[i].list == ListType.number; i--) {
          number++;
        }
        final style = _styleOf(block, p);
        final field = TextField(
          controller: block.controller,
          focusNode: block.focus,
          maxLines: null,
          keyboardType: TextInputType.multiline,
          textCapitalization: TextCapitalization.sentences,
          textAlign: switch (block.align) {
            ParaAlign.center => TextAlign.center,
            ParaAlign.right => TextAlign.right,
            _ => TextAlign.left,
          },
          style: style,
          cursorColor: p.accent,
          decoration: const InputDecoration(
            isDense: true,
            filled: false,
            border: InputBorder.none,
            enabledBorder: InputBorder.none,
            focusedBorder: InputBorder.none,
            contentPadding: EdgeInsets.symmetric(vertical: 4),
          ),
        );
        return Padding(
          padding: EdgeInsets.only(
            top: switch (block.style) {
              ParagraphStyle.h1 || ParagraphStyle.title => 14,
              ParagraphStyle.h2 || ParagraphStyle.h3 => 10,
              _ => 0,
            },
          ),
          child: block.list != null
              ? Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    SizedBox(
                      width: 28,
                      child: Padding(
                        padding: const EdgeInsets.only(top: 4),
                        child: Text(block.list == ListType.bullet ? '•' : '$number.', style: style),
                      ),
                    ),
                    Expanded(child: field),
                  ],
                )
              : block.style == ParagraphStyle.quote
              ? Container(
                  padding: const EdgeInsets.only(left: 12),
                  decoration: BoxDecoration(border: Border(left: BorderSide(color: p.n400, width: 3))),
                  child: field,
                )
              : field,
        );
    }
  }

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    return PopScope(
      canPop: _empty,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _close();
      },
      child: Scaffold(
        backgroundColor: p.n200,
        appBar: AppBar(
          leading: IconButton(
            tooltip: t('Close'),
            icon: const Icon(Icons.close_rounded),
            onPressed: _close,
          ),
          titleSpacing: 0,
          title: TextField(
            controller: _name,
            style: const TextStyle(fontSize: 17, fontWeight: FontWeight.w600),
            decoration: InputDecoration(
              hintText: t('Untitled document'),
              filled: false,
              border: InputBorder.none,
              enabledBorder: InputBorder.none,
              focusedBorder: InputBorder.none,
              isDense: true,
            ),
          ),
          actions: [
            PopupMenuButton<String>(
              tooltip: t('More'),
              icon: const Icon(Icons.more_vert_rounded),
              onSelected: (value) => switch (value) {
                'word' => _saveWord(),
                'page' => _pageSheet(),
                _ => null,
              },
              itemBuilder: (context) => [
                PopupMenuItem(
                  value: 'page',
                  child: ListTile(
                    contentPadding: EdgeInsets.zero,
                    leading: const Icon(Icons.description_outlined),
                    title: Text(t('Page')),
                  ),
                ),
                PopupMenuItem(
                  value: 'word',
                  child: ListTile(
                    contentPadding: EdgeInsets.zero,
                    leading: const Icon(Icons.download_rounded),
                    title: Text(t('Word')),
                  ),
                ),
              ],
            ),
            Padding(
              padding: const EdgeInsets.only(right: 8),
              child: FilledButton(
                style: FilledButton.styleFrom(
                  padding: const EdgeInsets.symmetric(horizontal: 16),
                  minimumSize: const Size(0, 42),
                ),
                onPressed: _working ? null : _create,
                child: _working
                    ? const SizedBox.square(
                        dimension: 18,
                        child: CircularProgressIndicator(strokeWidth: 2.2, color: Colors.white),
                      )
                    : Text(t('Create PDF')),
              ),
            ),
          ],
        ),
        body: GestureDetector(
          behavior: HitTestBehavior.translucent,
          onTap: () {
            final last = _blocks.lastWhere((b) => b.kind == _Kind.text, orElse: () => _blocks.last);
            last.focus?.requestFocus();
          },
          child: ListView(
            padding: const EdgeInsets.fromLTRB(12, 12, 12, 32),
            children: [
              Container(
                constraints: const BoxConstraints(minHeight: 480),
                padding: const EdgeInsets.fromLTRB(22, 22, 22, 40),
                decoration: BoxDecoration(
                  color: Colors.white,
                  borderRadius: BorderRadius.circular(6),
                  boxShadow: [
                    BoxShadow(color: Colors.black.withValues(alpha: 0.10), blurRadius: 10, offset: const Offset(0, 2)),
                  ],
                ),
                child: Theme(
                  data: Theme.of(context).copyWith(
                    textSelectionTheme: TextSelectionThemeData(
                      selectionColor: p.accent300.withValues(alpha: 0.5),
                      selectionHandleColor: p.accent,
                    ),
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [for (var i = 0; i < _blocks.length; i++) _blockView(i, p)],
                  ),
                ),
              ),
            ],
          ),
        ),
        bottomNavigationBar: _Toolbar(
          block: _target,
          onStyle: _setStyle,
          onList: _toggleList,
          onAlign: _cycleAlign,
          onPicture: _addPicture,
          onBreak: () => _insertAfterCurrent(_Block.pageBreak()),
          onPage: _pageSheet,
          onMark: (mark) => setState(() => _target.controller?.toggle(mark)),
        ),
      ),
    );
  }
}

class _Removable extends StatelessWidget {
  const _Removable({required this.child, required this.onRemove});

  final Widget child;
  final VoidCallback onRemove;

  @override
  Widget build(BuildContext context) => Stack(
    children: [
      child,
      Positioned(
        right: 0,
        top: 0,
        child: IconButton.filledTonal(
          visualDensity: VisualDensity.compact,
          tooltip: t('Remove'),
          icon: const Icon(Icons.close_rounded, size: 18),
          onPressed: onRemove,
        ),
      ),
    ],
  );
}

/// What can be done to the paragraph being written in, above the keyboard.
class _Toolbar extends StatelessWidget {
  const _Toolbar({
    required this.block,
    required this.onStyle,
    required this.onList,
    required this.onAlign,
    required this.onPicture,
    required this.onBreak,
    required this.onPage,
    required this.onMark,
  });

  final _Block block;
  final void Function(ParagraphStyle style, {ListType? list}) onStyle;
  final ValueChanged<ListType> onList;
  final VoidCallback onAlign;
  final VoidCallback onPicture;
  final VoidCallback onBreak;
  final VoidCallback onPage;
  final ValueChanged<int> onMark;

  static const _styles = [
    (ParagraphStyle.normal, 'Paragraph'),
    (ParagraphStyle.title, 'Title'),
    (ParagraphStyle.h1, 'Heading 1'),
    (ParagraphStyle.h2, 'Heading 2'),
    (ParagraphStyle.h3, 'Heading 3'),
    (ParagraphStyle.quote, 'Quote'),
  ];

  @override
  Widget build(BuildContext context) {
    final p = Palette.of(context);
    final controller = block.controller;
    final text = block.kind == _Kind.text;
    Widget toggle(IconData icon, String tip, bool on, VoidCallback? onTap) => Padding(
      padding: const EdgeInsets.symmetric(horizontal: 2),
      child: IconButton(
        tooltip: tip,
        isSelected: on,
        style: IconButton.styleFrom(
          backgroundColor: on ? p.accent200 : null,
          foregroundColor: on ? p.accent800 : p.n800,
        ),
        icon: Icon(icon),
        onPressed: onTap,
      ),
    );
    final styleLabel = t(_styles.firstWhere((s) => s.$1 == block.style).$2);
    return Material(
      color: p.surface,
      child: SafeArea(
        top: false,
        child: Container(
          height: 56,
          decoration: BoxDecoration(border: Border(top: BorderSide(color: p.n300))),
          child: ListenableBuilder(
            listenable: controller ?? ValueNotifier(0),
            builder: (context, _) => ListView(
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
              children: [
                PopupMenuButton<ParagraphStyle>(
                  enabled: text,
                  tooltip: t('Style'),
                  onSelected: (style) => onStyle(style),
                  itemBuilder: (context) => [
                    for (final (style, label) in _styles)
                      CheckedPopupMenuItem(
                        value: style,
                        checked: block.style == style && block.list == null,
                        child: Text(t(label)),
                      ),
                  ],
                  child: Container(
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    margin: const EdgeInsets.only(right: 4),
                    decoration: BoxDecoration(
                      color: p.n100,
                      borderRadius: BorderRadius.circular(22),
                      border: Border.all(color: p.n300),
                    ),
                    child: Row(
                      children: [
                        Text(styleLabel, style: const TextStyle(fontWeight: FontWeight.w600)),
                        const Icon(Icons.arrow_drop_down_rounded),
                      ],
                    ),
                  ),
                ),
                toggle(Icons.format_bold_rounded, t('Bold'), controller?.has(Marks.bold) ?? false,
                    text ? () => onMark(Marks.bold) : null),
                toggle(Icons.format_italic_rounded, t('Italic'), controller?.has(Marks.italic) ?? false,
                    text ? () => onMark(Marks.italic) : null),
                toggle(Icons.format_underlined_rounded, t('Underline'), controller?.has(Marks.underline) ?? false,
                    text ? () => onMark(Marks.underline) : null),
                toggle(Icons.format_list_bulleted_rounded, t('Bulleted list'), block.list == ListType.bullet,
                    text ? () => onList(ListType.bullet) : null),
                toggle(Icons.format_list_numbered_rounded, t('Numbered list'), block.list == ListType.number,
                    text ? () => onList(ListType.number) : null),
                toggle(
                  switch (block.align) {
                    ParaAlign.center => Icons.format_align_center_rounded,
                    ParaAlign.right => Icons.format_align_right_rounded,
                    _ => Icons.format_align_left_rounded,
                  },
                  t('Align'),
                  false,
                  text ? onAlign : null,
                ),
                toggle(Icons.image_outlined, t('Picture'), false, onPicture),
                toggle(Icons.insert_page_break_outlined, t('Page break'), false, onBreak),
                toggle(Icons.description_outlined, t('Page'), false, onPage),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
