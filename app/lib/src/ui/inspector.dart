import 'package:flutter/material.dart';

import '../files.dart';
import '../rust/api/pdf_canvas.dart' as pdf;
import '../session.dart';
import 'common.dart';
import 'page_canvas.dart' show boundsOfRect, fitWithin, rectOfBounds;

/// The properties of what is selected, and everything that can be done to it.
///
/// One sheet over roughly thirty engine calls. It holds no model of its own:
/// every control reads the element the engine handed back and writes straight
/// through.
class Inspector extends StatelessWidget {
  const Inspector({
    super.key,
    required this.session,
    required this.selection,
    required this.pageIndex,
    required this.onChanged,
  });

  final PdfSession session;
  final Set<int> selection;
  final int pageIndex;
  final VoidCallback onChanged;

  List<pdf.TitanPdfCanvasElement> get _elements {
    final page = session.page(pageIndex);
    return [
      for (final element in page.elements)
        if (selection.contains(element.id)) element,
    ];
  }

  void _apply(
    BuildContext context,
    pdf.TitanPdfCanvasEditOutcome Function() call,
  ) {
    final outcome = guardSync(context, call);
    if (outcome != null) session.applyOutcome(outcome);
    onChanged();
  }

  void _applyBatch(
    BuildContext context,
    pdf.TitanPdfCanvasBatchEditOutcome Function() call,
  ) {
    final outcome = guardSync(context, call);
    if (outcome != null) session.applyBatch(outcome);
    onChanged();
  }

  /// Change one thing about how a mark is drawn, keeping the rest.
  ///
  /// The engine takes the whole style at once, so every control would
  /// otherwise have to copy the other four, and one of them forgetting is a
  /// control that quietly undoes its neighbours.
  void _setAnnotationStyle(
    BuildContext context,
    pdf.TitanPdfCanvasElement element,
    pdf.TitanPdfAnnotationStyle style, {
    pdf.TitanPdfCanvasColor? color,
    pdf.TitanPdfCanvasColor? fill,
    bool clearFill = false,
    double? opacity,
    double? borderWidth,
    double? fontSize,
  }) => _apply(
    context,
    () => pdf.setPdfCanvasAnnotationStyle(
      id: session.id,
      elementId: element.id,
      style: pdf.TitanPdfAnnotationStyle(
        color: color ?? style.color,
        fill: clearFill ? null : (fill ?? style.fill),
        opacity: opacity ?? style.opacity,
        borderWidth: borderWidth ?? style.borderWidth,
        fontSize: fontSize ?? style.fontSize,
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final elements = _elements;
    if (elements.isEmpty) {
      return const EmptyState(
        'Nothing selected. Tap an object on the page, or drag to select several.',
        icon: Icons.touch_app_outlined,
      );
    }
    final ids = [for (final element in elements) element.id];
    final single = elements.length == 1 ? elements.first : null;

    return ListView(
      padding: const EdgeInsets.only(bottom: 32),
      children: [
        ListTile(
          leading: const Icon(Icons.layers_outlined),
          title: Text(
            single == null
                ? '${elements.length} objects selected'
                : _describe(single),
          ),
          subtitle: single == null
              ? null
              : Text(
                  'Page ${single.pageIndex + 1} · '
                  '${single.origin.name} · z ${single.zIndex}'
                  '${single.locked ? " · locked" : ""}',
                ),
        ),
        const Divider(height: 1),

        // ---------------------------------------------------------- actions
        Wrap(
          spacing: 8,
          runSpacing: 8,
          children:
              [
                    _Action(
                      icon: Icons.copy_outlined,
                      label: 'Duplicate',
                      onPressed: () => elements.length == 1
                          ? _apply(
                              context,
                              () => pdf.duplicatePdfCanvasElement(
                                id: session.id,
                                elementId: ids.first,
                              ),
                            )
                          : _applyBatch(
                              context,
                              () => pdf.duplicatePdfCanvasElements(
                                id: session.id,
                                elementIds: ids,
                              ),
                            ),
                    ),
                    _Action(
                      icon: Icons.delete_outline,
                      label: 'Delete',
                      onPressed: () => elements.length == 1
                          ? _apply(
                              context,
                              () => pdf.deletePdfCanvasElement(
                                id: session.id,
                                elementId: ids.first,
                              ),
                            )
                          : _applyBatch(
                              context,
                              () => pdf.deletePdfCanvasElements(
                                id: session.id,
                                elementIds: ids,
                              ),
                            ),
                    ),
                    _Action(
                      icon: single?.locked == true
                          ? Icons.lock_open
                          : Icons.lock_outline,
                      label: single?.locked == true ? 'Unlock' : 'Lock',
                      onPressed: () {
                        final locked = !(single?.locked ?? false);
                        elements.length == 1
                            ? _apply(
                                context,
                                () => pdf.setPdfCanvasLocked(
                                  id: session.id,
                                  elementId: ids.first,
                                  locked: locked,
                                ),
                              )
                            : _applyBatch(
                                context,
                                () => pdf.setPdfCanvasElementsLocked(
                                  id: session.id,
                                  elementIds: ids,
                                  locked: locked,
                                ),
                              );
                      },
                    ),
                    if (elements.length > 1)
                      _Action(
                        icon: Icons.workspaces_outline,
                        label: 'Group',
                        onPressed: () => _applyBatch(
                          context,
                          () => pdf.groupPdfCanvasElements(
                            id: session.id,
                            elementIds: ids,
                          ),
                        ),
                      ),
                    if (single?.groupId != null)
                      _Action(
                        icon: Icons.call_split,
                        label: 'Ungroup',
                        onPressed: () => _applyBatch(
                          context,
                          () => pdf.ungroupPdfCanvasElements(
                            id: session.id,
                            elementId: ids.first,
                          ),
                        ),
                      ),
                    _Action(
                      icon: Icons.flip_to_front,
                      label: 'Bring forward',
                      onPressed: single == null
                          ? null
                          : () => _apply(
                              context,
                              () => pdf.setPdfCanvasZIndex(
                                id: session.id,
                                elementId: single.id,
                                zIndex: single.zIndex + 1,
                              ),
                            ),
                    ),
                    _Action(
                      icon: Icons.flip_to_back,
                      label: 'Send back',
                      onPressed: single == null
                          ? null
                          : () => _apply(
                              context,
                              () => pdf.setPdfCanvasZIndex(
                                id: session.id,
                                elementId: single.id,
                                zIndex: single.zIndex - 1,
                              ),
                            ),
                    ),
                  ]
                  .map(
                    (child) => Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 4),
                      child: child,
                    ),
                  )
                  .toList(),
        ),

        if (elements.length > 1) ...[
          const SectionHeader('Align'),
          _AlignRow(
            onAlign: (alignment) => _applyBatch(
              context,
              () => pdf.alignPdfCanvasElements(
                id: session.id,
                elementIds: ids,
                alignment: alignment,
              ),
            ),
            onDistribute: (distribution) => _applyBatch(
              context,
              () => pdf.distributePdfCanvasElements(
                id: session.id,
                elementIds: ids,
                distribution: distribution,
              ),
            ),
          ),
        ],

        if (single != null) ..._singleControls(context, single),
      ],
    );
  }

  List<Widget> _singleControls(
    BuildContext context,
    pdf.TitanPdfCanvasElement element,
  ) {
    return [
      // ------------------------------------------------------------ geometry
      const SectionHeader('Geometry'),
      _BoundsEditor(
        bounds: element.bounds,
        rotation: element.rotationDegrees,
        onChanged: (bounds, rotation) => _apply(
          context,
          () => pdf.transformPdfCanvasElement(
            id: session.id,
            elementId: element.id,
            bounds: bounds,
            rotationDegrees: rotation,
          ),
        ),
      ),

      // ---------------------------------------------------------------- text
      if (element.text != null) ...[
        const SectionHeader('Text'),
        ListTile(
          title: Text(element.text!),
          subtitle: Text(
            '${element.fontName ?? "unknown font"}'
            '${element.fontSize == null ? "" : " · ${element.fontSize!.toStringAsFixed(1)} pt"}',
          ),
          trailing: const Icon(Icons.edit_outlined),
          onTap: () async {
            final text = await promptText(
              context,
              title: 'Replace text',
              initial: element.text!,
              multiline: true,
            );
            if (text == null || !context.mounted) return;
            if (!pdf.pdfCanWriteText(id: session.id, text: text)) {
              final font = await _offerFont(context);
              if (font == null || !context.mounted) return;
            }
            if (!context.mounted) return;
            _apply(
              context,
              () => pdf.replacePdfCanvasText(
                id: session.id,
                elementId: element.id,
                text: text,
              ),
            );
          },
        ),
      ],

      // --------------------------------------------------------------- image
      if (element.kind == pdf.TitanPdfCanvasElementKind.image) ...[
        const SectionHeader('Image'),
        // The file's own pixels rather than a rasterisation of the page, so
        // showing which picture is selected costs no page render.
        _ImagePreview(session: session, elementId: element.id),
        ListTile(
          leading: const Icon(Icons.photo_size_select_large),
          title: const Text('Replace picture'),
          subtitle: Text(
            '${element.imageFormat ?? "?"} · '
            '${element.imageWidthPixels ?? 0}×${element.imageHeightPixels ?? 0}',
          ),
          onTap: () async {
            final picked = await Files.pickImage();
            if (picked == null || !context.mounted) return;
            final outcome = await guard(
              context,
              () => pdf.replacePdfCanvasImage(
                id: session.id,
                elementId: element.id,
                bytes: picked.bytes,
              ),
            );
            if (outcome != null) session.applyOutcome(outcome);
            onChanged();
          },
        ),
        // A picture put into a box dragged by hand, or one the document
        // arrived with: is whatever shape that box was. This is how it is
        // given its own proportions back, without measuring anything.
        if (_aspectOf(element) case final aspect?)
          ListTile(
            leading: const Icon(Icons.aspect_ratio),
            title: const Text('Fit to the picture'),
            subtitle: Text(
              'Its own proportions, ${aspect.toStringAsFixed(2)} to 1, '
              'inside the space it has now',
            ),
            onTap: () => _apply(
              context,
              () => pdf.transformPdfCanvasElement(
                id: session.id,
                elementId: element.id,
                bounds: boundsOfRect(
                  fitWithin(rectOfBounds(element.bounds), aspect),
                ),
                rotationDegrees: element.rotationDegrees,
              ),
            ),
          ),
        _AltText(session: session, element: element, onChanged: onChanged),
        _MaskPicker(
          mask: element.imageMask,
          onChanged: (mask) => _apply(
            context,
            () => pdf.setPdfCanvasImageCropAndMask(
              id: session.id,
              elementId: element.id,
              crop: element.imageCrop,
              mask: mask,
            ),
          ),
        ),
      ],

      // --------------------------------------------------------------- style
      const SectionHeader('Appearance'),
      _Slider(
        label: 'Opacity',
        value: element.opacity,
        min: 0,
        max: 1,
        onChanged: (value) => _apply(
          context,
          () => pdf.setPdfCanvasImageStyle(
            id: session.id,
            elementId: element.id,
            opacity: value,
            blendMode: element.blendMode,
          ),
        ),
      ),
      ListTile(
        title: const Text('Blend mode'),
        trailing: DropdownButton<pdf.TitanPdfCanvasBlendMode>(
          value: element.blendMode,
          onChanged: (mode) {
            if (mode == null) return;
            _apply(
              context,
              () => pdf.setPdfCanvasImageStyle(
                id: session.id,
                elementId: element.id,
                opacity: element.opacity,
                blendMode: mode,
              ),
            );
          },
          items: [
            for (final mode in pdf.TitanPdfCanvasBlendMode.values)
              DropdownMenuItem(value: mode, child: Text(mode.name)),
          ],
        ),
      ),

      // ---------------------------------------------------------- annotation
      if (element.annotationKind != null) ...[
        const SectionHeader('Mark'),
        ListTile(
          leading: const Icon(Icons.comment_outlined),
          title: const Text('Contents'),
          subtitle: Text(element.text ?? 'None'),
          onTap: () async {
            final contents = await promptText(
              context,
              title: 'Contents',
              initial: element.text ?? '',
              multiline: true,
            );
            if (contents == null || !context.mounted) return;
            _apply(
              context,
              () => pdf.setPdfCanvasAnnotationContents(
                id: session.id,
                elementId: element.id,
                contents: contents,
              ),
            );
          },
        ),
        ListTile(
          leading: const Icon(Icons.reply_outlined),
          title: const Text('Reply'),
          onTap: () async {
            final contents = await promptText(
              context,
              title: 'Reply',
              multiline: true,
            );
            if (contents == null || contents.isEmpty || !context.mounted) {
              return;
            }
            _apply(
              context,
              () => pdf.addPdfCanvasReply(
                id: session.id,
                elementId: element.id,
                contents: contents,
                author: 'Me',
              ),
            );
          },
        ),
        // Everything the engine keeps about how a mark is drawn. The colour
        // row was the only one of the five reachable, so a text box could be
        // recoloured but never resized, made see-through, given a background
        // or given a border, all of which the engine has always done.
        if (element.annotationStyle case final style?) ...[
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: ColorRow(
              selected: toColor(style.color),
              onChanged: (color) => _setAnnotationStyle(
                context,
                element,
                style,
                color: fromColor(color),
              ),
            ),
          ),
          // A text box and a stamp draw letters; nothing else does, and a
          // point size on a line or a shape would mean nothing.
          if (element.text != null || element.fontSize != null)
            _StyleStepper(
              label: 'Text size',
              value:
                  '${style.fontSize.toStringAsFixed(style.fontSize == style.fontSize.roundToDouble() ? 0 : 1)} pt',
              // A ratio, so one tap means the same on 8pt and 72pt.
              onStep: (by) => _setAnnotationStyle(
                context,
                element,
                style,
                fontSize: (style.fontSize * (by > 0 ? 1.15 : 1 / 1.15)).clamp(
                  4.0,
                  400.0,
                ),
              ),
            ),
          _StyleStepper(
            label: 'Solidity',
            value: '${(style.opacity * 100).round()}%',
            onStep: (by) => _setAnnotationStyle(
              context,
              element,
              style,
              opacity: (style.opacity + by * 0.1).clamp(0.05, 1.0),
            ),
          ),
          _StyleStepper(
            label: 'Border',
            value: style.borderWidth <= 0
                ? 'None'
                : '${style.borderWidth.toStringAsFixed(1)} pt',
            onStep: (by) => _setAnnotationStyle(
              context,
              element,
              style,
              borderWidth: (style.borderWidth + by * 0.5).clamp(0.0, 24.0),
            ),
          ),
          ListTile(
            leading: const Icon(Icons.format_color_fill),
            title: const Text('Background'),
            subtitle: Text(style.fill == null ? 'The page shows through' : ''),
            trailing: Container(
              width: 28,
              height: 28,
              decoration: BoxDecoration(
                shape: BoxShape.circle,
                color: style.fill == null
                    ? Colors.transparent
                    : toColor(style.fill!),
                border: Border.all(
                  color: Theme.of(context).colorScheme.outline,
                ),
              ),
            ),
            onTap: () async {
              final chosen = await showColorPicker(
                context,
                style.fill == null ? Colors.white : toColor(style.fill!),
              );
              if (chosen == null || !context.mounted) return;
              _setAnnotationStyle(
                context,
                element,
                style,
                fill: fromColor(chosen),
              );
            },
            // Long press clears it: a background nobody can take off again is
            // a background nobody should be given by accident.
            onLongPress: () =>
                _setAnnotationStyle(context, element, style, clearFill: true),
          ),
        ],
      ],

      // --------------------------------------------------------------- links
      if (element.linkTarget != null) ...[
        const SectionHeader('Link'),
        ListTile(
          leading: const Icon(Icons.link),
          title: Text(
            element.linkTarget!.url ??
                (element.linkTarget!.pageIndex != null
                    ? 'Page ${element.linkTarget!.pageIndex! + 1}'
                    : element.linkTarget!.namedDestination ?? 'None'),
          ),
          subtitle: const Text('Tap to point it somewhere else'),
          trailing: const Icon(Icons.edit_outlined),
          // A link could only ever be repointed at a URL, so a link into the
          // document could be created and then never corrected. All three
          // kinds of target the engine understands are editable here.
          onTap: () => _editLinkTarget(context, element),
        ),
      ],
    ];
  }

  /// Repoint a link: a web address, a page of this document, or one of its
  /// named destinations.
  Future<void> _editLinkTarget(
    BuildContext context,
    pdf.TitanPdfCanvasElement element,
  ) async {
    final destinations = pdf.pdfNamedDestinations(id: session.id);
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
          // Only offered when there is something to point at: a destination
          // picker with nothing in it explains nothing.
          if (destinations.isNotEmpty)
            SimpleDialogOption(
              onPressed: () => Navigator.pop(context, 'destination'),
              child: const ListTile(
                leading: Icon(Icons.place_outlined),
                title: Text('A named destination'),
              ),
            ),
        ],
      ),
    );
    if (kind == null || !context.mounted) return;

    switch (kind) {
      case 'url':
        final url = await promptText(
          context,
          title: 'Link URL',
          initial: element.linkTarget?.url ?? '',
          hint: 'https://…',
        );
        if (url == null || url.isEmpty || !context.mounted) return;
        _apply(
          context,
          () => pdf.setPdfCanvasLinkUrl(
            id: session.id,
            elementId: element.id,
            url: url,
          ),
        );

      case 'page':
        final pageCount = pdf.pdfCanvasPageCount(id: session.id);
        final answer = await promptText(
          context,
          title: 'Link to page',
          initial: '${(element.linkTarget?.pageIndex ?? 0) + 1}',
          hint: '1 – $pageCount',
          keyboardType: TextInputType.number,
        );
        final target = int.tryParse(answer?.trim() ?? '');
        if (target == null ||
            target < 1 ||
            target > pageCount ||
            !context.mounted) {
          return;
        }
        _apply(
          context,
          () => pdf.setPdfCanvasLinkPage(
            id: session.id,
            elementId: element.id,
            targetPageIndex: target - 1,
          ),
        );

      case 'destination':
        final chosen = await showDialog<String>(
          context: context,
          builder: (context) => SimpleDialog(
            title: const Text('Named destination'),
            children: [
              for (final destination in destinations)
                SimpleDialogOption(
                  onPressed: () => Navigator.pop(context, destination.name),
                  child: ListTile(
                    leading: const Icon(Icons.place_outlined),
                    title: Text(destination.name),
                    subtitle: Text(
                      destination.pageIndex == null
                          ? 'unresolved'
                          : 'Page ${destination.pageIndex! + 1}',
                    ),
                  ),
                ),
            ],
          ),
        );
        if (chosen == null || !context.mounted) return;
        _apply(
          context,
          () => pdf.setPdfCanvasLinkNamedDestination(
            id: session.id,
            elementId: element.id,
            name: chosen,
          ),
        );
    }
  }

  Future<String?> _offerFont(BuildContext context) async {
    final wants = await confirm(
      context,
      title: 'Font needed',
      message:
          'That text has characters the built-in encoding cannot write. '
          'Choose a font file to embed, and the engine will use it.',
      confirmLabel: 'Choose font',
    );
    if (!wants || !context.mounted) return null;
    final font = await Files.pickFont();
    if (font == null || !context.mounted) return null;
    await guard(
      context,
      () => pdf.registerPdfFont(id: session.id, bytes: font.bytes),
      success: 'Embedded ${font.name}',
    );
    return font.name;
  }

  /// A picture's width ÷ height in pixels, when the engine knows both and the
  /// box it is drawn in is not already that shape.
  static double? _aspectOf(pdf.TitanPdfCanvasElement element) {
    final width = element.imageWidthPixels;
    final height = element.imageHeightPixels;
    if (width == null || height == null || width <= 0 || height <= 0) {
      return null;
    }
    final aspect = width / height;
    final drawn = element.bounds.height <= 0
        ? null
        : element.bounds.width / element.bounds.height;
    // Within half a percent it is already right, and offering to "fit" it
    // would be offering to do nothing.
    if (drawn != null && (drawn - aspect).abs() / aspect < 0.005) return null;
    return aspect;
  }

  static String _describe(pdf.TitanPdfCanvasElement element) {
    if (element.annotationKind != null) return element.annotationKind!;
    return switch (element.kind) {
      pdf.TitanPdfCanvasElementKind.text => 'Text',
      pdf.TitanPdfCanvasElementKind.ocrText => 'Recognised text',
      pdf.TitanPdfCanvasElementKind.image => 'Image',
      pdf.TitanPdfCanvasElementKind.vectorPath => 'Vector path',
      pdf.TitanPdfCanvasElementKind.form => 'Form XObject',
      pdf.TitanPdfCanvasElementKind.shading => 'Shading',
      pdf.TitanPdfCanvasElementKind.annotation => 'Annotation',
      pdf.TitanPdfCanvasElementKind.unknown => 'Object',
    };
  }
}

class _Action extends StatelessWidget {
  const _Action({required this.icon, required this.label, this.onPressed});

  final IconData icon;
  final String label;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) => ActionChip(
    avatar: Icon(icon, size: 18),
    label: Text(label),
    onPressed: onPressed,
  );
}

class _AlignRow extends StatelessWidget {
  const _AlignRow({required this.onAlign, required this.onDistribute});

  final ValueChanged<pdf.TitanPdfCanvasAlignment> onAlign;
  final ValueChanged<pdf.TitanPdfCanvasDistribution> onDistribute;

  @override
  Widget build(BuildContext context) {
    const icons = {
      pdf.TitanPdfCanvasAlignment.left: Icons.align_horizontal_left,
      pdf.TitanPdfCanvasAlignment.horizontalCenter:
          Icons.align_horizontal_center,
      pdf.TitanPdfCanvasAlignment.right: Icons.align_horizontal_right,
      pdf.TitanPdfCanvasAlignment.top: Icons.align_vertical_top,
      pdf.TitanPdfCanvasAlignment.verticalCenter: Icons.align_vertical_center,
      pdf.TitanPdfCanvasAlignment.bottom: Icons.align_vertical_bottom,
    };
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 8),
      child: Wrap(
        children: [
          for (final entry in icons.entries)
            IconButton(
              tooltip: entry.key.name,
              icon: Icon(entry.value),
              onPressed: () => onAlign(entry.key),
            ),
          IconButton(
            tooltip: 'Distribute horizontally',
            icon: const Icon(Icons.horizontal_distribute),
            onPressed: () =>
                onDistribute(pdf.TitanPdfCanvasDistribution.horizontal),
          ),
          IconButton(
            tooltip: 'Distribute vertically',
            icon: const Icon(Icons.vertical_distribute),
            onPressed: () =>
                onDistribute(pdf.TitanPdfCanvasDistribution.vertical),
          ),
        ],
      ),
    );
  }
}

class _BoundsEditor extends StatefulWidget {
  const _BoundsEditor({
    required this.bounds,
    required this.rotation,
    required this.onChanged,
  });

  final pdf.TitanPdfCanvasBounds bounds;
  final double rotation;
  final void Function(pdf.TitanPdfCanvasBounds bounds, double rotation)
  onChanged;

  @override
  State<_BoundsEditor> createState() => _BoundsEditorState();
}

class _BoundsEditorState extends State<_BoundsEditor> {
  late double _rotation = widget.rotation;

  @override
  Widget build(BuildContext context) {
    final bounds = widget.bounds;
    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16),
          child: Row(
            children: [
              _Field(
                'X',
                bounds.left,
                (value) => widget.onChanged(_with(left: value), _rotation),
              ),
              const SizedBox(width: 8),
              _Field(
                'Y',
                bounds.top,
                (value) => widget.onChanged(_with(top: value), _rotation),
              ),
              const SizedBox(width: 8),
              _Field(
                'W',
                bounds.width,
                (value) => widget.onChanged(_with(width: value), _rotation),
              ),
              const SizedBox(width: 8),
              _Field(
                'H',
                bounds.height,
                (value) => widget.onChanged(_with(height: value), _rotation),
              ),
            ],
          ),
        ),
        _Slider(
          label: 'Rotation',
          value: _rotation,
          min: -180,
          max: 180,
          onChanged: (value) {
            setState(() => _rotation = value);
            widget.onChanged(bounds, value);
          },
        ),
      ],
    );
  }

  pdf.TitanPdfCanvasBounds _with({
    double? left,
    double? top,
    double? width,
    double? height,
  }) => pdf.TitanPdfCanvasBounds(
    left: left ?? widget.bounds.left,
    top: top ?? widget.bounds.top,
    width: width ?? widget.bounds.width,
    height: height ?? widget.bounds.height,
  );
}

class _Field extends StatelessWidget {
  const _Field(this.label, this.value, this.onSubmitted);

  final String label;
  final double value;
  final ValueChanged<double> onSubmitted;

  @override
  Widget build(BuildContext context) {
    return Expanded(
      child: TextFormField(
        key: ValueKey('$label$value'),
        initialValue: value.toStringAsFixed(1),
        keyboardType: const TextInputType.numberWithOptions(decimal: true),
        decoration: InputDecoration(labelText: label, isDense: true),
        onFieldSubmitted: (text) {
          final parsed = double.tryParse(text);
          if (parsed != null) onSubmitted(parsed);
        },
      ),
    );
  }
}

class _Slider extends StatefulWidget {
  const _Slider({
    required this.label,
    required this.value,
    required this.min,
    required this.max,
    required this.onChanged,
  });

  final String label;
  final double value;
  final double min;
  final double max;
  final ValueChanged<double> onChanged;

  @override
  State<_Slider> createState() => _SliderState();
}

class _SliderState extends State<_Slider> {
  late double _value = widget.value;

  @override
  void didUpdateWidget(_Slider old) {
    super.didUpdateWidget(old);
    if (old.value != widget.value) _value = widget.value;
  }

  @override
  Widget build(BuildContext context) {
    return ListTile(
      title: Text('${widget.label} · ${_value.toStringAsFixed(2)}'),
      subtitle: Slider(
        value: _value.clamp(widget.min, widget.max),
        min: widget.min,
        max: widget.max,
        onChanged: (value) => setState(() => _value = value),
        onChangeEnd: widget.onChanged,
      ),
    );
  }
}

class _MaskPicker extends StatelessWidget {
  const _MaskPicker({required this.mask, required this.onChanged});

  final pdf.TitanPdfCanvasImageMask? mask;
  final ValueChanged<pdf.TitanPdfCanvasImageMask?> onChanged;

  @override
  Widget build(BuildContext context) {
    return ListTile(
      title: const Text('Mask'),
      trailing: DropdownButton<pdf.TitanPdfCanvasImageMask?>(
        value: mask,
        onChanged: onChanged,
        items: [
          const DropdownMenuItem(value: null, child: Text('none')),
          for (final option in pdf.TitanPdfCanvasImageMask.values)
            DropdownMenuItem(value: option, child: Text(option.name)),
        ],
      ),
    );
  }
}

/// The selected picture, drawn from the image the file actually stores.
class _ImagePreview extends StatelessWidget {
  const _ImagePreview({required this.session, required this.elementId});

  final PdfSession session;
  final int elementId;

  @override
  Widget build(BuildContext context) {
    return FutureBuilder<pdf.TitanPdfCanvasImagePreview>(
      // Async because a Flate-stored image is inflated and re-encoded, which is
      // real work on a photograph.
      future: pdf.pdfCanvasImagePreview(id: session.id, elementId: elementId),
      builder: (context, snapshot) {
        if (snapshot.hasError || !snapshot.hasData) {
          return const SizedBox(height: 4);
        }
        final preview = snapshot.data!;
        return Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 160),
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(8),
                  child: Image.memory(
                    preview.bytes,
                    fit: BoxFit.contain,
                    alignment: Alignment.centerLeft,
                    // Decoded to roughly what the panel shows rather than to
                    // the photograph's natural size, which on a scan is tens of
                    // megabytes of bitmap for a thumbnail.
                    cacheHeight: 320,
                    errorBuilder: (context, _, _) => const SizedBox.shrink(),
                  ),
                ),
              ),
              const SizedBox(height: 4),
              Text(
                '${preview.format.toUpperCase()} · '
                '${preview.widthPixels}\u00d7${preview.heightPixels}',
                style: Theme.of(context).textTheme.labelSmall,
              ),
            ],
          ),
        );
      },
    );
  }
}

/// What a picture is called, and what a screen reader says about it.
///
/// A PDF has no name for a picture. What it has is alternative text on the
/// `/Figure` that holds it, which is the same field every other editor puts
/// behind "description", so that is what this sets. The engine keys it by
/// structured-content id rather than by canvas element, and the two are joined
/// by the page and the resource the picture is drawn from.
class _AltText extends StatelessWidget {
  const _AltText({
    required this.session,
    required this.element,
    required this.onChanged,
  });

  final PdfSession session;
  final pdf.TitanPdfCanvasElement element;
  final VoidCallback onChanged;

  /// The structured content this picture is: same page, same resource.
  ///
  /// A page names each XObject it draws once, so the resource name identifies
  /// it. A document with no structure tree at all has no content to find, and
  /// the engine makes one when alt text is first set, which is why a miss
  /// here is offered as "describe" rather than hidden.
  pdf.TitanPdfStructuredContent? get _content {
    final resource = element.resourceName;
    if (resource == null) return null;
    try {
      for (final content in pdf.pdfStructuredContent(id: session.id)) {
        if (content.pageIndex != element.pageIndex) continue;
        if (content.resourceName == resource) return content;
      }
    } catch (error) {
      debugPrint('Structure unavailable: $error');
    }
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final content = _content;
    final described = content?.altText;
    return ListTile(
      leading: const Icon(Icons.label_outline),
      title: const Text('Description'),
      subtitle: Text(
        described?.isNotEmpty == true
            ? described!
            : content == null
            ? 'This picture is not in the document’s structure yet'
            : 'Not described',
      ),
      trailing: const Icon(Icons.edit_outlined),
      enabled: content != null,
      onTap: content == null
          ? null
          : () async {
              final text = await promptText(
                context,
                title: 'Describe this picture',
                initial: described ?? '',
                hint: 'What someone who cannot see it needs to know',
                multiline: true,
              );
              if (text == null || !context.mounted) return;
              guardSync(
                context,
                () => pdf.setPdfContentAltText(
                  id: session.id,
                  contentId: content.id,
                  // An empty description is no description, not an empty one.
                  altText: text.isEmpty ? null : text,
                ),
              );
              session.invalidate();
              onChanged();
            },
    );
  }
}

/// One number about how a mark is drawn, with a step either way.
///
/// The value is shown rather than typed: on a phone a stepper beats a keyboard
/// for a point size or a percentage, and there is no invalid state to refuse.
class _StyleStepper extends StatelessWidget {
  const _StyleStepper({
    required this.label,
    required this.value,
    required this.onStep,
  });

  final String label;
  final String value;
  final void Function(int step) onStep;

  @override
  Widget build(BuildContext context) => ListTile(
    dense: true,
    title: Text(label),
    trailing: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        IconButton(
          icon: const Icon(Icons.remove, size: 18),
          visualDensity: VisualDensity.compact,
          tooltip: 'Less',
          onPressed: () => onStep(-1),
        ),
        SizedBox(width: 62, child: Text(value, textAlign: TextAlign.center)),
        IconButton(
          icon: const Icon(Icons.add, size: 18),
          visualDensity: VisualDensity.compact,
          tooltip: 'More',
          onPressed: () => onStep(1),
        ),
      ],
    ),
  );
}
