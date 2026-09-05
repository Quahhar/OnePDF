import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../ads.dart';
import '../files.dart';
import '../pro.dart';
import '../recents.dart';
import '../recovery.dart';
import '../rust/api/document.dart' as doc;
import '../rust/api/pdf_canvas.dart' as pdf;
import '../rust/api/text_ops.dart' as text;
import '../session.dart';
import 'common.dart';
import 'inspector.dart';
import 'page_canvas.dart';
import 'panels/accessibility_panel.dart';
import 'panels/document_panel.dart';
import 'panels/forms_panel.dart';
import 'panels/ocr_panel.dart';
import 'panels/outline_panel.dart';
import 'panels/pages_panel.dart';
import 'panels/search_panel.dart';
import 'reader.dart';
import 'panels/security_panel.dart';
import 'paywall.dart';
import 'settings_screen.dart';
import 'tools.dart';

/// The editor.
///
/// A page view, a tool rail, a properties sheet and a tool centre — and under
/// all of it exactly one open document in the engine. No PDF knowledge lives
/// on this side of the bridge: every action below is one call.
class EditorScreen extends StatefulWidget {
  const EditorScreen({super.key, required this.session, this.recoveredFrom});

  final PdfSession session;

  /// The recovery snapshot this document came back from, if it did.
  ///
  /// The editor adopts that snapshot rather than minting a new one, and keeps
  /// it until a real save supersedes it. Recovered work is *clean* the instant
  /// it opens — the session was opened from exactly those bytes — so without
  /// this the guards would all read "nothing outstanding" and closing the
  /// document would lose it a second time.
  final String? recoveredFrom;

  @override
  State<EditorScreen> createState() => _EditorScreenState();
}

class _EditorScreenState extends State<EditorScreen> {
  late PdfSession _session = widget.session;
  final _pageController = PageController();

  Tool _tool = Tool.select;
  Set<int> _selection = {};
  int _pageIndex = 0;
  bool _showThumbnails = false;
  bool _showOutlines = true;

  /// Read or edit.
  ///
  /// The app opens into reading, because most of what anyone does with a PDF
  /// is read it, and an editor that arms a tool before you have seen the page
  /// is a tool looking for work. Editing is one deliberate tap away.
  bool _reading = true;

  /// Form fields shaded on the page. On by default: a form you cannot see is
  /// a form nobody fills.
  bool _showFormFields = true;

  /// Chrome out of the way, for reading. A tap on the page toggles it, and
  /// leaving reading mode brings it back — an editor with no toolbars is a
  /// state you should not be able to get stuck in.
  bool _immersive = false;

  final _readerKey = GlobalKey<ReaderViewState>();

  /// Which family of tools the rail is showing. Eighteen tools in one strip is
  /// a strip nobody reads; the groups are the tasks people actually come to
  /// the editor to do.
  ToolGroup _group = ToolGroup.comment;

  /// This open document's snapshot, for the whole time it is open.
  ///
  /// One file per opened document rather than one per snapshot: each snapshot
  /// supersedes the last, and a folder of every intermediate state is a folder
  /// nobody can choose from. It survives [_replaceBytes] because merging or
  /// optimising produces the same logical document the user is still working
  /// on.
  late final String _recoveryId =
      widget.recoveredFrom ?? 'r${DateTime.now().microsecondsSinceEpoch}';
  Timer? _autosave;

  /// True until this document has been written to a file the user chose.
  late bool _neverSaved = widget.recoveredFrom != null;

  /// Work that exists only in memory or in a crash snapshot.
  ///
  /// `dirty` alone is not the question. A restored document has no unsaved
  /// *edits* and has still never been written anywhere its owner can find it,
  /// and those two want the same warning.
  bool get _unwritten => _session.dirty || _neverSaved;

  /// A search still being read on the page.
  ///
  /// The find panel jumps to a page and closes, which used to leave the reader
  /// showing the right page and no indication of where on it the match was.
  /// Holding the query here is what lets the reader draw the matches, and what
  /// lets the bar above the page step through them without reopening a panel
  /// that would cover the thing being searched.
  text.TitanSearchQuery? _search;
  int _searchCursor = 0;
  int _searchCount = 0;

  /// What the reader should mark, or null when it should mark nothing.
  ///
  /// A regular expression is deliberately excluded. The reader finds matches by
  /// looking for the pattern inside a text run, which for `\d+` would mark
  /// every run containing a literal backslash and nothing that the search
  /// actually matched. Stepping still works — the engine does that — but
  /// drawing a guess over the page would be worse than drawing nothing.
  String? get _highlight {
    final search = _search;
    if (search == null || search.pattern.isEmpty || search.regex) return null;
    return search.pattern;
  }

  /// `pdfFormFields` walks the whole AcroForm, and the page needs it on every
  /// frame it paints. Memoised against the document revision, so an edit
  /// refreshes it and scrolling does not.
  List<pdf.TitanPdfFormField>? _formFieldsCache;
  BigInt? _formFieldsRevision;

  Color _color = const Color(0xFFFFEB3B);
  double _strokeWidth = 3;
  double _fontSize = 12;

  final List<doc.TitanPdfRedactionRegion> _redactions = [];

  @override
  void initState() {
    super.initState();
    _session.addListener(_onSession);
    _startAutosave();
  }

  // ------------------------------------------------------------- autosave

  /// Ask the engine, on a timer, whether a crash snapshot is worth taking.
  ///
  /// The engine owns both halves of the decision: `documentAutosaveDue`
  /// compares a revision and a clock and is close to free, and
  /// `documentAutosaveSnapshot` encodes only when something actually changed.
  /// So this polls often and writes rarely.
  void _startAutosave() {
    doc.documentSetAutosaveIntervalSeconds(
      id: _session.id,
      seconds: BigInt.from(Recovery.interval.inSeconds),
    );
    _autosave?.cancel();
    _autosave = Timer.periodic(Recovery.pollInterval, (_) => _snapshot());
  }

  Future<void> _snapshot() async {
    final session = _session;
    final now = BigInt.from(DateTime.now().millisecondsSinceEpoch ~/ 1000);
    try {
      if (!doc.documentAutosaveDue(id: session.id, now: now)) return;
      final snapshot = await doc.documentAutosaveSnapshot(
        id: session.id,
        now: now,
      );
      if (snapshot == null) return;
      await Recovery.instance.write(_recoveryId, session.fileName, snapshot);
    } catch (error) {
      // A failed snapshot is not worth interrupting an edit over. The next
      // tick tries again, and a real save is always still available.
      debugPrint('Autosave skipped: $error');
    }
  }

  /// Drop the snapshot once a real save has superseded it — the engine is what
  /// decides that, not the fact that a file dialog closed.
  Future<void> _retireSnapshot() async {
    try {
      if (!doc.documentAutosaveSnapshotIsStale(id: _session.id)) return;
    } catch (error) {
      debugPrint('Autosave staleness unknown: $error');
      return;
    }
    await Recovery.instance.retire(_recoveryId);
  }

  void _onSession() {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    _autosave?.cancel();
    // Closing a document with nothing outstanding means its snapshot has
    // nothing left to recover. Read the flag before the session is closed;
    // deleting the file can finish afterwards.
    final outstanding = _unwritten;
    _session.removeListener(_onSession);
    _session.dispose();
    if (!outstanding) unawaited(Recovery.instance.retire(_recoveryId));
    _pageController.dispose();
    super.dispose();
  }

  pdf.TitanPdfAnnotationStyle get _annotationStyle => pdf.TitanPdfAnnotationStyle(
    color: fromColor(_color),
    opacity: 1,
    borderWidth: _strokeWidth,
    fontSize: _fontSize,
  );

  // ------------------------------------------------------------- document

  /// Swap in a document produced by a bytes-to-bytes operation — merge, crop,
  /// optimise, redact, security. The old session is closed and a new one opened
  /// so the engine, not this screen, stays the source of truth.
  Future<void> _replaceBytes(Uint8List bytes, String reason) async {
    final name = _session.fileName;
    final password = _session.password;
    final replacement = await guard(
      context,
      () => PdfSession.open(bytes, name, password: password),
    );
    if (replacement == null || !mounted) return;
    final old = _session;
    old.removeListener(_onSession);
    setState(() {
      _session = replacement..addListener(_onSession);
      _selection = {};
      _redactions.clear();
    });
    old.dispose();
    if (mounted) {
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(reason)));
    }
  }

  /// Put anything the engine refused in front of the user before the bytes go
  /// anywhere. Returns whether to carry on.
  ///
  /// Shared by saving and sharing: a refusal that matters when writing a file
  /// matters just as much when handing one to another app.
  Future<bool> _confirmRefusals() async {
    if (_session.refusals.isEmpty) return true;
    final proceed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const Text('The engine refused part of this save'),
          content: SingleChildScrollView(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final refusal in _session.refusals)
                  ListTile(
                    leading: Icon(
                      refusal.blocking ? Icons.block : Icons.info_outline,
                    ),
                    title: Text(refusal.message),
                    subtitle: Text(refusal.subject ?? refusal.slug),
                  ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            if (!_session.refusals.any((refusal) => refusal.blocking))
              FilledButton(
                onPressed: () => Navigator.pop(context, true),
                child: const Text('Save anyway'),
              ),
          ],
        ),
      );
    return proceed == true;
  }

  Future<void> _save() async {
    final encoded = await guard(context, _session.encode);
    if (encoded == null || !mounted) return;
    if (!await _confirmRefusals() || !mounted) return;

    final path = await Files.save(_session.fileName, encoded.bytes);
    if (path == null) return;
    await _session.confirmSaved(encoded.revision);
    _neverSaved = false;
    await _retireSnapshot();
    unawaited(
      Recents.instance.remember(
        _session.fileName,
        encoded.bytes,
        pageCount: _session.pageCount,
      ),
    );
    if (mounted) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Saved ${_session.fileName}')));
    }
    // Last, and only after the user has been told the save worked. An ad that
    // arrives before the confirmation makes the confirmation look like it came
    // from the ad.
    await Ads.onTaskFinished();
  }

  /// Hand a copy to another app — mail, chat, cloud — through the system share
  /// sheet. A copy: the working document stays where it is.
  Future<void> _share() async {
    final encoded = await guard(context, _session.encode);
    if (encoded == null || !mounted) return;
    if (!await _confirmRefusals() || !mounted) return;

    // Deliberately not a task boundary for [Ads]: this call ends with the
    // system chooser taking the screen and another app taking the foreground,
    // which is the one place a full-screen ad must never be fired into.
    final shared = await Files.share(_session.fileName, encoded.bytes);
    if (!mounted || shared) return;
    ScaffoldMessenger.of(context).showSnackBar(
      const SnackBar(content: Text('Nothing on this device can take it.')),
    );
  }

  // ---------------------------------------------------------------- editing

  void _apply(pdf.TitanPdfCanvasEditOutcome Function() call) {
    final outcome = guardSync(context, call);
    if (outcome != null) _session.applyOutcome(outcome);
  }

  Future<void> _onGesture(Tool tool, PageGesture gesture) async {
    final page = _pageIndex;
    final rect = gesture.rect;
    final bounds = rect == null
        ? null
        : pdf.TitanPdfCanvasBounds(
            left: rect.left,
            top: rect.top,
            width: rect.width,
            height: rect.height,
          );

    switch (tool) {
      case Tool.text:
        final text = await promptText(context, title: 'Text', multiline: true);
        if (text == null || text.isEmpty || !mounted || bounds == null) return;
        if (!pdf.pdfCanWriteText(id: _session.id, text: text)) {
          final font = await Files.pickFont();
          if (font == null || !mounted) return;
          await guard(
            context,
            () => pdf.registerPdfFont(id: _session.id, bytes: font.bytes),
          );
          if (!mounted) return;
        }
        _apply(
          () => pdf.addPdfCanvasText(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            text: text,
            fontSize: _fontSize,
            rotationDegrees: 0,
          ),
        );

      case Tool.textBox:
        final text = await promptText(context, title: 'Text box', multiline: true);
        if (text == null || !mounted || bounds == null) return;
        _apply(
          () => pdf.addPdfCanvasTextBox(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            text: text,
            callout: const [],
            style: _annotationStyle,
            author: 'Me',
          ),
        );

      case Tool.ink:
        _apply(
          () => pdf.addPdfCanvasInk(
            id: _session.id,
            pageIndex: page,
            strokes: [
              for (final stroke in gesture.strokes)
                [
                  for (final point in stroke)
                    pdf.TitanPdfCanvasPoint(x: point.dx, y: point.dy),
                ],
            ],
            width: _strokeWidth,
            color: fromColor(_color),
          ),
        );

      case Tool.highlight:
      case Tool.underline:
      case Tool.strikeOut:
      case Tool.squiggly:
        if (bounds == null) return;
        _apply(
          () => pdf.addPdfCanvasMarkup(
            id: _session.id,
            pageIndex: page,
            kind: switch (tool) {
              Tool.underline => pdf.TitanPdfMarkupKind.underline,
              Tool.strikeOut => pdf.TitanPdfMarkupKind.strikeOut,
              Tool.squiggly => pdf.TitanPdfMarkupKind.squiggly,
              _ => pdf.TitanPdfMarkupKind.highlight,
            },
            regions: [bounds],
            style: _annotationStyle,
            contents: '',
            author: 'Me',
          ),
        );

      case Tool.note:
        final point = gesture.point;
        if (point == null) return;
        final contents = await promptText(
          context,
          title: 'Note',
          multiline: true,
        );
        if (contents == null || !mounted) return;
        _apply(
          () => pdf.addPdfCanvasNote(
            id: _session.id,
            pageIndex: page,
            at: pdf.TitanPdfCanvasPoint(x: point.dx, y: point.dy),
            style: _annotationStyle,
            contents: contents,
            author: 'Me',
          ),
        );

      case Tool.rectangle:
      case Tool.ellipse:
      case Tool.line:
      case Tool.arrow:
        if (rect == null) return;
        _apply(
          () => pdf.addPdfCanvasShape(
            id: _session.id,
            pageIndex: page,
            kind: switch (tool) {
              Tool.ellipse => pdf.TitanPdfShapeKind.ellipse,
              Tool.line => pdf.TitanPdfShapeKind.line,
              Tool.arrow => pdf.TitanPdfShapeKind.arrow,
              _ => pdf.TitanPdfShapeKind.rectangle,
            },
            from: pdf.TitanPdfCanvasPoint(x: rect.left, y: rect.top),
            to: pdf.TitanPdfCanvasPoint(x: rect.right, y: rect.bottom),
            style: _annotationStyle,
            contents: '',
            author: 'Me',
          ),
        );

      case Tool.polygon:
        final points = gesture.strokes.isEmpty ? null : gesture.strokes.first;
        if (points == null || points.length < 2) return;
        _apply(
          () => pdf.addPdfCanvasPolygon(
            id: _session.id,
            pageIndex: page,
            closed: true,
            points: [
              for (final point in points)
                pdf.TitanPdfCanvasPoint(x: point.dx, y: point.dy),
            ],
            style: _annotationStyle,
            contents: '',
            author: 'Me',
          ),
        );

      case Tool.stamp:
        if (bounds == null) return;
        final label = await promptText(
          context,
          title: 'Stamp',
          initial: 'Approved',
        );
        if (label == null || label.isEmpty || !mounted) return;
        _apply(
          () => pdf.addPdfCanvasStamp(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            label: label,
            style: _annotationStyle,
            author: 'Me',
          ),
        );

      case Tool.image:
        if (bounds == null) return;
        final picked = await Files.pickImage();
        if (picked == null || !mounted) return;
        final outcome = await guard(
          context,
          () => pdf.addPdfCanvasImage(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            bytes: picked.bytes,
            rotationDegrees: 0,
          ),
        );
        if (outcome != null) _session.applyOutcome(outcome);

      case Tool.link:
        if (bounds == null) return;
        // A PDF's own cross-references are as common as web links, and a
        // document with a bookmark panel that could not link to a page of
        // itself was an odd thing to ship.
        final kind = await showDialog<String>(
          context: context,
          builder: (context) => SimpleDialog(
            title: const Text('Link to'),
            children: [
              SimpleDialogOption(
                onPressed: () => Navigator.pop(context, 'url'),
                child: const ListTile(
                  leading: Icon(Icons.link),
                  title: Text('A web address'),
                ),
              ),
              SimpleDialogOption(
                onPressed: () => Navigator.pop(context, 'page'),
                child: const ListTile(
                  leading: Icon(Icons.menu_book_outlined),
                  title: Text('A page in this document'),
                ),
              ),
            ],
          ),
        );
        if (kind == null || !mounted) return;

        if (kind == 'url') {
          final url = await promptText(
            context,
            title: 'Link URL',
            hint: 'https://…',
          );
          if (url == null || url.isEmpty || !mounted) return;
          _apply(
            () => pdf.addPdfCanvasUrlLink(
              id: _session.id,
              pageIndex: page,
              bounds: bounds,
              url: url,
            ),
          );
          return;
        }

        final answer = await promptText(
          context,
          title: 'Link to page',
          hint: '1 – ${_session.pageCount}',
          keyboardType: TextInputType.number,
        );
        final target = int.tryParse(answer?.trim() ?? '');
        if (target == null ||
            target < 1 ||
            target > _session.pageCount ||
            !mounted) {
          return;
        }
        _apply(
          () => pdf.addPdfCanvasPageLink(
            id: _session.id,
            pageIndex: page,
            bounds: bounds,
            targetPageIndex: target - 1,
          ),
        );

      case Tool.redact:
        if (rect == null) return;
        setState(() {
          _redactions.add(
            doc.TitanPdfRedactionRegion(
              pageIndex: page,
              left: rect.left,
              top: rect.top,
              width: rect.width,
              height: rect.height,
            ),
          );
        });
        if (!mounted) return;
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text('${_redactions.length} regions marked'),
            action: SnackBarAction(
              label: 'Apply',
              onPressed: () => _openPanel(_Panel.protect),
            ),
          ),
        );

      case Tool.select:
        break;
    }
  }

  List<pdf.TitanPdfFormField> get _formFields {
    final revision = _session.stats.revision;
    if (_formFieldsCache == null || _formFieldsRevision != revision) {
      _formFieldsCache = pdf.pdfFormFields(id: _session.id);
      _formFieldsRevision = revision;
    }
    return _formFieldsCache!;
  }

  /// The fields sitting on one page, as boxes the canvas can draw and hit.
  List<FormBox> _formBoxesFor(int pageIndex) {
    if (!_showFormFields) return const [];
    final boxes = <FormBox>[];
    for (final field in _formFields) {
      final text = field.value.text;
      final filled =
          (text != null && text.isNotEmpty && text != 'Off') ||
          field.value.choices.isNotEmpty;
      for (final widget in field.widgets) {
        if (widget.pageIndex != pageIndex) continue;
        final bounds = widget.bounds;
        boxes.add(
          FormBox(
            fieldId: field.id,
            rect: Rect.fromLTWH(
              bounds.left,
              bounds.top,
              bounds.width,
              bounds.height,
            ),
            kind: field.kind,
            readOnly: field.readOnly,
            required_: field.required_,
            filled: filled,
          ),
        );
      }
    }
    return boxes;
  }

  /// Fill the field the user tapped, in the shape that field actually takes:
  /// a checkbox flips, a choice list offers its options, a text field opens
  /// for typing. No trip through a side panel to reach the box you touched.
  Future<void> _fillFormField(int fieldId) async {
    final field = _formFields.where((field) => field.id == fieldId).firstOrNull;
    if (field == null || field.readOnly) return;
    final label = field.alternateName ?? field.name;

    void run(VoidCallback action) {
      action();
      _formFieldsCache = null;
      _session.invalidate();
    }

    switch (field.kind) {
      case pdf.TitanPdfFormFieldKind.checkbox:
        final checked = field.value.text != null && field.value.text != 'Off';
        run(
          () => guardSync(
            context,
            () => pdf.setPdfFormChecked(
              id: _session.id,
              fieldId: field.id,
              checked: !checked,
            ),
          ),
        );

      case pdf.TitanPdfFormFieldKind.radio:
      case pdf.TitanPdfFormFieldKind.dropdown:
      case pdf.TitanPdfFormFieldKind.list:
        final chosen = await showModalBottomSheet<String>(
          context: context,
          showDragHandle: true,
          builder: (context) => ListView(
            shrinkWrap: true,
            children: [
              ListTile(
                title: Text(label, style: const TextStyle(fontWeight: FontWeight.w600)),
              ),
              const Divider(height: 1),
              for (final option in field.options)
                ListTile(
                  title: Text(option.label),
                  onTap: () => Navigator.pop(context, option.exportValue),
                ),
            ],
          ),
        );
        if (chosen == null || !mounted) return;
        run(
          () => guardSync(
            context,
            () => field.kind == pdf.TitanPdfFormFieldKind.radio
                ? pdf.setPdfFormButtonValue(
                    id: _session.id,
                    fieldId: field.id,
                    value: chosen,
                  )
                : pdf.setPdfFormChoices(
                    id: _session.id,
                    fieldId: field.id,
                    values: [chosen],
                  ),
          ),
        );

      case pdf.TitanPdfFormFieldKind.signature:
      case pdf.TitanPdfFormFieldKind.pushButton:
        return;

      case pdf.TitanPdfFormFieldKind.text:
      case pdf.TitanPdfFormFieldKind.unknown:
        final value = await promptText(
          context,
          title: label,
          initial: field.value.text ?? '',
          multiline: field.multiline,
        );
        if (value == null || !mounted) return;
        run(
          () => guardSync(
            context,
            () => pdf.setPdfFormText(
              id: _session.id,
              fieldId: field.id,
              value: value,
            ),
          ),
        );
    }
  }

  /// A tap on one member of a persistent group selects the whole group.
  ///
  /// That is what a group is: objects the file says belong together. Selecting
  /// one and dragging it away from the rest is not an edit anyone asked for.
  /// Only a single tap expands — a selection that is already plural was made
  /// deliberately, and widening it would be taking it over.
  Set<int> _expandToGroup(Set<int> selection) {
    if (selection.length != 1) return selection;
    try {
      final members = pdf.pdfCanvasGroupMembers(
        id: _session.id,
        elementId: selection.first,
      );
      if (members.length <= 1) return selection;
      return {for (final member in members) member.id};
    } catch (error) {
      // A selection is not the place to interrupt someone with an error; the
      // tap they made still works, it just does not widen.
      debugPrint('Group lookup failed: $error');
      return selection;
    }
  }

  /// A finished corner drag. `transformPdfCanvasElements` takes the box the
  /// selection should end up in, so the preview the finger drew is exactly
  /// what the engine is handed.
  void _resize(pdf.TitanPdfCanvasBounds bounds) {
    if (_selection.isEmpty) return;
    final outcome = guardSync(
      context,
      () => pdf.transformPdfCanvasElements(
        id: _session.id,
        elementIds: _selection.toList(),
        bounds: bounds,
      ),
    );
    if (outcome != null) _session.applyBatch(outcome);
  }

  void _move(Offset delta) {
    if (_selection.isEmpty) return;
    final outcome = guardSync(
      context,
      () => pdf.snapPdfCanvasElements(
        id: _session.id,
        elementIds: _selection.toList(),
        deltaX: delta.dx,
        deltaY: delta.dy,
        tolerance: 4,
      ),
    );
    if (outcome != null) _session.applyBatch(outcome);
  }

  // ----------------------------------------------------------------- panels

  Future<void> _openPanel(_Panel panel) async {
    final feature = panel.feature;
    if (feature != null && !await requirePro(context, feature)) return;
    if (!mounted) return;
    final widgetBuilder = switch (panel) {
      _Panel.pages => (BuildContext context) =>
          PagesPanel(session: _session, onReplaceBytes: _replaceBytes),
      _Panel.comment => (BuildContext context) => _CommentsPanel(
        session: _session,
        onGoToPage: _goToPage,
        onSelect: (id, page) {
          _goToPage(page);
          setState(() => _selection = {id});
        },
      ),
      _Panel.forms => (BuildContext context) => FormsPanel(session: _session),
      _Panel.navigation => (BuildContext context) =>
          OutlinePanel(session: _session, onGoToPage: _goToPage),
      _Panel.document => (BuildContext context) =>
          DocumentPanel(session: _session, onReplaceBytes: _replaceBytes),
      _Panel.protect => (BuildContext context) => SecurityPanel(
        session: _session,
        onReplaceBytes: _replaceBytes,
        redactionRegions: _redactions,
      ),
      _Panel.accessibility => (BuildContext context) =>
          AccessibilityPanel(session: _session),
      _Panel.ocr => (BuildContext context) => OcrPanel(session: _session),
      _Panel.search => (BuildContext context) => SearchPanel(
        session: _session,
        onGoToPage: _goToPage,
        onSearch: _setSearch,
      ),
    };
    if (!mounted) return;
    await Navigator.of(context).push(
      MaterialPageRoute(builder: widgetBuilder),
    );
    if (mounted) setState(() {});
  }

  /// Adopt a search the find panel ran, and where it got to.
  void _setSearch(text.TitanSearchQuery query, int cursor, int count) {
    if (!mounted) return;
    setState(() {
      _search = query.pattern.isEmpty ? null : query;
      _searchCursor = cursor;
      _searchCount = count;
    });
  }

  /// Step to the next or previous match, from the bar over the document.
  ///
  /// This is where stepping belongs: the find panel is a full screen and
  /// covers the page, so walking through matches from inside it means closing
  /// and reopening it for every one.
  void _stepSearch({required bool forward}) {
    final query = _search;
    if (query == null) return;
    final match = guardSync(
      context,
      () => forward
          ? text.findNext(
              id: _session.id,
              query: query,
              from: _searchCursor,
              wrap: true,
            )
          : text.findPrev(
              id: _session.id,
              query: query,
              before: _searchCursor,
              wrap: true,
            ),
    );
    if (match == null || !mounted) return;
    setState(() => _searchCursor = forward ? match.end : match.start);
    _goToPage(_pageOfOffset(match.start));
  }

  /// Which page a text offset falls on, using each page's own text range.
  int _pageOfOffset(int offset) {
    for (var index = 0; index < _session.pageCount; index++) {
      final page = _session.page(index);
      if (offset >= page.textStart && offset < page.textEnd) return index;
    }
    return _pageIndex;
  }

  /// Jump straight to a page number.
  ///
  /// A long document is unusable without this, and hunting for it in a
  /// thumbnail rail is not an answer. It hangs off the page counter in the
  /// title, which is where someone looking for "page 214" is already looking.
  Future<void> _promptGoToPage() async {
    final answer = await promptText(
      context,
      title: 'Go to page',
      hint: '1 – ${_session.pageCount}',
      initial: '${_pageIndex + 1}',
      keyboardType: TextInputType.number,
    );
    if (answer == null || !mounted) return;
    final page = int.tryParse(answer.trim());
    if (page == null || page < 1 || page > _session.pageCount) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text('There is no page $answer in this document.'),
        ),
      );
      return;
    }
    _goToPage(page - 1);
  }

  void _goToPage(int index) {
    if (index < 0 || index >= _session.pageCount) return;
    setState(() => _pageIndex = index);
    if (_reading) {
      _readerKey.currentState?.jumpToPage(index);
    } else if (_pageController.hasClients) {
      _pageController.jumpToPage(index);
    }
  }

  /// Arm a tool. Redaction is the one that costs money, and it is asked for
  /// here rather than after the drag, so nobody draws a redaction box and is
  /// then told they cannot have it.
  Future<void> _selectTool(Tool tool) async {
    if (tool == Tool.redact && !await requirePro(context, ProFeature.redact)) {
      return;
    }
    if (!mounted) return;
    setState(() {
      _tool = tool;
      if (tool != Tool.select) _selection = {};
    });
  }

  void _openToolCentre() {
    showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      builder: (context) => SafeArea(
        child: GridView.count(
          shrinkWrap: true,
          crossAxisCount: 3,
          padding: const EdgeInsets.all(16),
          children: [
            for (final panel in _Panel.values)
              InkWell(
                onTap: () {
                  Navigator.pop(context);
                  _openPanel(panel);
                },
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: [
                    Badge(
                      isLabelVisible: panel.locked,
                      label: const Text('PRO'),
                      child: Icon(panel.icon, size: 30),
                    ),
                    const SizedBox(height: 8),
                    Text(panel.label, textAlign: TextAlign.center),
                  ],
                ),
              ),
          ],
        ),
      ),
    );
  }

  void _openInspector() {
    showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      builder: (context) => DraggableScrollableSheet(
        expand: false,
        initialChildSize: 0.6,
        maxChildSize: 0.95,
        builder: (context, controller) => StatefulBuilder(
          builder: (context, setSheetState) => Inspector(
            session: _session,
            selection: _selection,
            pageIndex: _pageIndex,
            onChanged: () {
              setSheetState(() {});
              setState(() {});
            },
          ),
        ),
      ),
    );
  }

  // ------------------------------------------------------------------ build

  @override
  Widget build(BuildContext context) {
    final pageCount = _session.pageCount;
    final dirty = _unwritten;

    final immersive = _reading && _immersive;

    return PopScope(
      // The back gesture used to throw unsaved edits away without a word. The
      // title bar said "· unsaved" and that was the entire warning.
      canPop: !dirty,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _confirmDiscard();
      },
      child: Scaffold(
      appBar: immersive ? null : AppBar(
        title: InkWell(
          onTap: _promptGoToPage,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(_session.fileName, overflow: TextOverflow.ellipsis),
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    'Page ${_pageIndex + 1} of $pageCount'
                    '${dirty ? " · unsaved" : ""}',
                    style: Theme.of(context).textTheme.labelSmall,
                  ),
                  const SizedBox(width: 4),
                  Icon(
                    Icons.unfold_more,
                    size: 12,
                    color: Theme.of(context).colorScheme.onSurfaceVariant,
                  ),
                ],
              ),
            ],
          ),
        ),
        actions: [
          if (!_reading) ...[
            IconButton(
              icon: const Icon(Icons.undo),
              onPressed: _session.canUndo ? _session.undo : null,
            ),
            IconButton(
              icon: const Icon(Icons.redo),
              onPressed: _session.canRedo ? _session.redo : null,
            ),
          ],
          IconButton(icon: const Icon(Icons.save_outlined), onPressed: _save),
          _ModeToggle(
            reading: _reading,
            onChanged: (reading) => setState(() {
              _reading = reading;
              // Leaving edit mode disarms whatever was armed. Coming back to a
              // document later holding the redaction tool is not a state
              // anyone asked to be in.
              if (reading) {
                _tool = Tool.select;
                _selection = {};
              } else {
                _immersive = false;
              }
            }),
          ),
          PopupMenuButton<String>(
            onSelected: (value) => switch (value) {
              'thumbnails' => setState(() => _showThumbnails = !_showThumbnails),
              'outlines' => setState(() => _showOutlines = !_showOutlines),
              'formfields' => setState(
                () => _showFormFields = !_showFormFields,
              ),
              'search' => _openPanel(_Panel.search),
              'share' => _share(),
              'pro' => Paywall.show(context),
              'settings' => Navigator.of(context).push(
                MaterialPageRoute(builder: (context) => const SettingsScreen()),
              ),
              _ => null,
            },
            itemBuilder: (context) => [
              PopupMenuItem(
                value: 'thumbnails',
                child: Text(_showThumbnails ? 'Hide pages pane' : 'Show pages pane'),
              ),
              if (!_reading)
                PopupMenuItem(
                  value: 'outlines',
                  child: Text(
                    _showOutlines
                        ? 'Hide object outlines'
                        : 'Show object outlines',
                  ),
                ),
              PopupMenuItem(
                value: 'formfields',
                child: Text(
                  _showFormFields
                      ? 'Hide form field shading'
                      : 'Highlight form fields',
                ),
              ),
              const PopupMenuItem(value: 'search', child: Text('Find & replace')),
              const PopupMenuItem(value: 'share', child: Text('Share a copy')),
              if (!Pro.subscribed)
                const PopupMenuItem(value: 'pro', child: Text('Go Pro')),
              const PopupMenuItem(value: 'settings', child: Text('Settings')),
            ],
          ),
        ],
      ),
      body: Column(
        children: [
          if (_search != null && !immersive) _searchBar(),
          Expanded(
            child: Row(
              children: [
                if (_showThumbnails)
                  _ThumbnailRail(
                    session: _session,
                    current: _pageIndex,
                    onSelected: _goToPage,
                  ),
                Expanded(
                  child: _reading
                      ? ReaderView(
                          key: _readerKey,
                          session: _session,
                          initialPage: _pageIndex,
                          highlight: _highlight,
                          highlightCaseSensitive:
                              _search?.caseSensitive ?? false,
                          onPageChanged: (index) =>
                              setState(() => _pageIndex = index),
                          onTap: () =>
                              setState(() => _immersive = !_immersive),
                        )
                      : ColoredBox(
                          color: Theme.of(
                            context,
                          ).colorScheme.surfaceContainerHighest,
                          child: PageView.builder(
                            controller: _pageController,
                            itemCount: pageCount,
                            physics: _tool == Tool.select
                                ? const PageScrollPhysics()
                                : const NeverScrollableScrollPhysics(),
                            onPageChanged: (index) => setState(() {
                              _pageIndex = index;
                              _selection = {};
                            }),
                            itemBuilder: (context, index) => Padding(
                              padding: const EdgeInsets.all(8),
                              child: PageCanvas(
                                key: ValueKey('page-$index-${_session.id}'),
                                session: _session,
                                pageIndex: index,
                                tool: _tool,
                                selection: _selection,
                                showOutlines: _showOutlines,
                                formBoxes: _formBoxesFor(index),
                                showFormFields: _showFormFields,
                                onSelectionChanged: (selection) {
                                  final expanded = _expandToGroup(selection);
                                  setState(() => _selection = expanded);
                                  if (expanded.isNotEmpty) _openInspector();
                                },
                                onGesture: _onGesture,
                                onMove: _move,
                                onResize: _resize,
                                onFormFieldTap: _fillFormField,
                                onReplaceText: (elementId, text) => _apply(
                                  () => pdf.replacePdfCanvasText(
                                    id: _session.id,
                                    elementId: elementId,
                                    text: text,
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ),
                ),
              ],
            ),
          ),
          if (!_reading && _tool != Tool.select) _toolOptions(),
          if (!_reading) _toolRail(),
        ],
      ),
      bottomNavigationBar: immersive
          ? null
          : BottomAppBar(
            height: 56,
            padding: EdgeInsets.zero,
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceEvenly,
              children: [
                _BarButton(
                  icon: Icons.grid_view,
                  label: 'Tools',
                  onPressed: _openToolCentre,
                ),
                _BarButton(
                  icon: Icons.auto_awesome_mosaic_outlined,
                  label: 'Pages',
                  onPressed: () => _openPanel(_Panel.pages),
                ),
                _BarButton(
                  icon: Icons.comment_outlined,
                  label: 'Comment',
                  onPressed: () => _openPanel(_Panel.comment),
                ),
                _BarButton(
                  icon: Icons.tune,
                  label: 'Properties',
                  onPressed: _selection.isEmpty ? null : _openInspector,
                ),
              ],
            ),
          ),
      ),
    );
  }

  /// Leaving with work outstanding, deliberately.
  ///
  /// Three answers rather than two: someone who backed out by accident wants
  /// to stay, someone finishing wants to save, and someone who has been
  /// experimenting wants out. Offering only the last two makes the accident
  /// expensive.
  Future<void> _confirmDiscard() async {
    final choice = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Close without saving?'),
        content: Text(
          '${_session.fileName} has changes that have not been written to a '
          'file. A copy is kept for crash recovery, but closing here discards '
          'it.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, 'stay'),
            child: const Text('Keep editing'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, 'discard'),
            child: const Text('Discard'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, 'save'),
            child: const Text('Save'),
          ),
        ],
      ),
    );
    if (!mounted || choice == null || choice == 'stay') return;

    if (choice == 'save') {
      await _save();
      // Saving can be cancelled at the file picker, and a cancelled save is
      // not permission to close.
      if (!mounted || _unwritten) return;
    } else {
      await Recovery.instance.retire(_recoveryId);
      if (!mounted) return;
    }
    Navigator.of(context).pop();
  }

  Widget _toolOptions() {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      color: Theme.of(context).colorScheme.surfaceContainer,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          ColorRow(
            selected: _color,
            onChanged: (color) => setState(() => _color = color),
          ),
          Row(
            children: [
              const Icon(Icons.line_weight, size: 18),
              Expanded(
                child: Slider(
                  value: _strokeWidth,
                  min: 0.5,
                  max: 24,
                  onChanged: (value) => setState(() => _strokeWidth = value),
                ),
              ),
              const Icon(Icons.format_size, size: 18),
              Expanded(
                child: Slider(
                  value: _fontSize,
                  min: 6,
                  max: 72,
                  onChanged: (value) => setState(() => _fontSize = value),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  /// The find bar: what is being searched for, how to walk it, how to stop.
  ///
  /// It lives above the document rather than inside the find panel, because
  /// the panel is a full screen and reading the next match through it is not
  /// possible.
  Widget _searchBar() {
    final scheme = Theme.of(context).colorScheme;
    final search = _search!;
    return Material(
      color: scheme.secondaryContainer,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 2, 4, 2),
        child: Row(
          children: [
            Icon(Icons.search, size: 16, color: scheme.onSecondaryContainer),
            const SizedBox(width: 8),
            Expanded(
              child: Text(
                _searchCount == 0
                    ? 'No matches for \u201c${search.pattern}\u201d'
                    : '${search.pattern} \u00b7 $_searchCount '
                          'match${_searchCount == 1 ? "" : "es"}',
                style: TextStyle(
                  fontSize: 12,
                  color: scheme.onSecondaryContainer,
                ),
                overflow: TextOverflow.ellipsis,
              ),
            ),
            IconButton(
              icon: const Icon(Icons.keyboard_arrow_up, size: 20),
              tooltip: 'Previous match',
              visualDensity: VisualDensity.compact,
              color: scheme.onSecondaryContainer,
              onPressed: _searchCount == 0
                  ? null
                  : () => _stepSearch(forward: false),
            ),
            IconButton(
              icon: const Icon(Icons.keyboard_arrow_down, size: 20),
              tooltip: 'Next match',
              visualDensity: VisualDensity.compact,
              color: scheme.onSecondaryContainer,
              onPressed: _searchCount == 0
                  ? null
                  : () => _stepSearch(forward: true),
            ),
            IconButton(
              icon: const Icon(Icons.close, size: 18),
              tooltip: 'Clear search',
              visualDensity: VisualDensity.compact,
              color: scheme.onSecondaryContainer,
              onPressed: () => setState(() => _search = null),
            ),
          ],
        ),
      ),
    );
  }

  /// The tool rail: the kind of work first, then the tools that do it.
  ///
  /// Eighteen tools in one scrolling strip meant the last six were never
  /// found. Grouping them the way the work divides — mark up, draw, insert,
  /// redact — puts every tool at most one tap from the one beside it, and
  /// leaves [Tool.select] pinned where it can always be reached, because it is
  /// not a kind of work but the way back out of one.
  Widget _toolRail() {
    final scheme = Theme.of(context).colorScheme;
    return Container(
      color: scheme.surfaceContainerLow,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox(
            height: 38,
            child: ListView(
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.fromLTRB(8, 5, 8, 0),
              children: [
                for (final group in ToolGroup.values)
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 3),
                    child: _GroupChip(
                      group: group,
                      selected: _group == group,
                      onPressed: () => setState(() => _group = group),
                    ),
                  ),
              ],
            ),
          ),
          SizedBox(
            height: 58,
            child: ListView(
              scrollDirection: Axis.horizontal,
              padding: const EdgeInsets.symmetric(horizontal: 8),
              children: [
                _railTool(Tool.select),
                const VerticalDivider(width: 9, indent: 14, endIndent: 14),
                for (final tool in _group.tools) _railTool(tool),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _railTool(Tool tool) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: 2, vertical: 4),
    child: _ToolButton(
      tool: tool,
      selected: _tool == tool,
      locked: tool == Tool.redact && Pro.locked(ProFeature.redact),
      onPressed: () => _selectTool(tool),
    ),
  );
}

class _GroupChip extends StatelessWidget {
  const _GroupChip({
    required this.group,
    required this.selected,
    required this.onPressed,
  });

  final ToolGroup group;
  final bool selected;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return InkWell(
      onTap: onPressed,
      borderRadius: BorderRadius.circular(16),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        decoration: BoxDecoration(
          color: selected ? scheme.secondaryContainer : null,
          borderRadius: BorderRadius.circular(16),
          border: Border.all(
            color: selected ? Colors.transparent : scheme.outlineVariant,
          ),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              group.icon,
              size: 14,
              color: selected
                  ? scheme.onSecondaryContainer
                  : scheme.onSurfaceVariant,
            ),
            const SizedBox(width: 5),
            Text(
              group.label,
              style: TextStyle(
                fontSize: 12,
                fontWeight: selected ? FontWeight.w600 : FontWeight.w400,
                color: selected
                    ? scheme.onSecondaryContainer
                    : scheme.onSurfaceVariant,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Read or edit, as one control rather than two.
///
/// A pill with the mode you are in filled and the one you are not plain: the
/// state and the way out of it are the same object, which is the only way a
/// mode is honest on a screen this size.
class _ModeToggle extends StatelessWidget {
  const _ModeToggle({required this.reading, required this.onChanged});

  final bool reading;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 8),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: scheme.surfaceContainerHighest,
          borderRadius: BorderRadius.circular(20),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            _segment(
              context,
              icon: Icons.menu_book_outlined,
              label: 'Read',
              selected: reading,
              onTap: () => onChanged(true),
            ),
            _segment(
              context,
              icon: Icons.edit_outlined,
              label: 'Edit',
              selected: !reading,
              onTap: () => onChanged(false),
            ),
          ],
        ),
      ),
    );
  }

  Widget _segment(
    BuildContext context, {
    required IconData icon,
    required String label,
    required bool selected,
    required VoidCallback onTap,
  }) {
    final scheme = Theme.of(context).colorScheme;
    return InkWell(
      onTap: selected ? null : onTap,
      borderRadius: BorderRadius.circular(20),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 160),
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 7),
        decoration: BoxDecoration(
          color: selected ? scheme.primary : Colors.transparent,
          borderRadius: BorderRadius.circular(20),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              icon,
              size: 16,
              color: selected ? scheme.onPrimary : scheme.onSurfaceVariant,
            ),
            const SizedBox(width: 5),
            Text(
              label,
              style: TextStyle(
                fontSize: 12,
                fontWeight: FontWeight.w600,
                color: selected ? scheme.onPrimary : scheme.onSurfaceVariant,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _ToolButton extends StatelessWidget {
  const _ToolButton({
    required this.tool,
    required this.selected,
    required this.onPressed,
    this.locked = false,
  });

  final Tool tool;
  final bool selected;
  final VoidCallback onPressed;

  /// Badged as pro. The tool still arms — it opens the paywall — because a
  /// disabled button explains nothing.
  final bool locked;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Tooltip(
      message: tool.label,
      child: InkWell(
        onTap: onPressed,
        borderRadius: BorderRadius.circular(10),
        child: Container(
          width: 56,
          decoration: BoxDecoration(
            color: selected ? scheme.primaryContainer : null,
            borderRadius: BorderRadius.circular(10),
          ),
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              Badge(
                isLabelVisible: locked,
                label: const Text('PRO'),
                child: Icon(
                  tool.icon,
                  size: 20,
                  color: selected ? scheme.onPrimaryContainer : null,
                ),
              ),
              const SizedBox(height: 2),
              Text(
                tool.label,
                style: TextStyle(
                  fontSize: 9,
                  color: selected ? scheme.onPrimaryContainer : null,
                ),
                overflow: TextOverflow.ellipsis,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _BarButton extends StatelessWidget {
  const _BarButton({required this.icon, required this.label, this.onPressed});

  final IconData icon;
  final String label;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onPressed,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(icon, size: 20, color: onPressed == null ? Theme.of(context).disabledColor : null),
            Text(label, style: const TextStyle(fontSize: 10)),
          ],
        ),
      ),
    );
  }
}

class _ThumbnailRail extends StatelessWidget {
  const _ThumbnailRail({
    required this.session,
    required this.current,
    required this.onSelected,
  });

  final PdfSession session;
  final int current;
  final ValueChanged<int> onSelected;

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 96,
      color: Theme.of(context).colorScheme.surfaceContainer,
      child: ListView.builder(
        itemCount: session.pageCount,
        itemBuilder: (context, index) => GestureDetector(
          onTap: () => onSelected(index),
          child: Container(
            margin: const EdgeInsets.all(6),
            decoration: BoxDecoration(
              border: Border.all(
                color: index == current
                    ? Theme.of(context).colorScheme.primary
                    : Colors.transparent,
                width: 2,
              ),
            ),
            child: Column(
              children: [
                AspectRatio(
                  aspectRatio: 0.72,
                  child: FutureBuilder<Uint8List>(
                    future: session.render(index, 0.25),
                    builder: (context, snapshot) => snapshot.hasData
                        ? Image.memory(snapshot.data!, fit: BoxFit.contain)
                        : const ColoredBox(color: Colors.white),
                  ),
                ),
                Text('${index + 1}', style: const TextStyle(fontSize: 10)),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Every mark in the document, as a list. The comment pane.
class _CommentsPanel extends StatelessWidget {
  const _CommentsPanel({
    required this.session,
    required this.onGoToPage,
    required this.onSelect,
  });

  final PdfSession session;
  final ValueChanged<int> onGoToPage;
  final void Function(int elementId, int pageIndex) onSelect;

  @override
  Widget build(BuildContext context) {
    final marks = <pdf.TitanPdfCanvasElement>[];
    for (var index = 0; index < session.pageCount; index++) {
      for (final element in session.page(index).elements) {
        if (element.annotationKind != null) marks.add(element);
      }
    }
    return Scaffold(
      appBar: AppBar(title: Text('Comments (${marks.length})')),
      body: marks.isEmpty
          ? const EmptyState(
              'No comments yet. Use the highlight, note or drawing tools.',
              icon: Icons.comment_outlined,
            )
          : ListView.builder(
              itemCount: marks.length,
              itemBuilder: (context, index) {
                final mark = marks[index];
                return ListTile(
                  leading: mark.annotationStyle == null
                      ? const Icon(Icons.comment_outlined)
                      : CircleAvatar(
                          backgroundColor: toColor(mark.annotationStyle!.color),
                          radius: 12,
                        ),
                  title: Text(mark.annotationKind ?? 'Mark'),
                  subtitle: Text(
                    mark.text?.isNotEmpty == true
                        ? mark.text!
                        : 'Page ${mark.pageIndex + 1}',
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                  ),
                  trailing: mark.replyTo != null
                      ? const Icon(Icons.subdirectory_arrow_right, size: 16)
                      : null,
                  onTap: () {
                    onSelect(mark.id, mark.pageIndex);
                    Navigator.pop(context);
                  },
                );
              },
            ),
    );
  }
}

enum _Panel {
  pages('Organise pages', Icons.auto_awesome_mosaic_outlined, null),
  comment('Comment', Icons.comment_outlined, null),
  forms('Fill & sign', Icons.edit_note_outlined, null),
  navigation('Navigation', Icons.bookmark_outline, null),
  document('Document', Icons.article_outlined, null),
  protect('Protect', Icons.lock_outline, ProFeature.protect),
  accessibility('Accessibility', Icons.accessibility_new, null),
  ocr('Scan & OCR', Icons.document_scanner_outlined, ProFeature.ocr),
  search('Find & replace', Icons.search, null);

  const _Panel(this.label, this.icon, this.feature);

  final String label;
  final IconData icon;

  /// What opening this panel needs, or null when it needs nothing.
  ///
  /// The panels that gate a whole screen name their feature here; the two
  /// that gate a single action inside an otherwise free panel — optimising,
  /// and merge/split/extract — ask for it at the action instead.
  final ProFeature? feature;

  /// Badge this as pro: it is gated and this user has not bought it.
  bool get locked => feature != null && Pro.locked(feature!);
}
