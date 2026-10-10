import 'package:flutter/material.dart';

import '../../rust/api/pdf_canvas.dart' as pdf;
import '../../session.dart';
import '../common.dart';
import '../../app/i18n.dart';

/// AcroForm filling, with the form session's own undo stack.
///
/// The engine keeps form history separate from the canvas history, so the undo
/// buttons here undo form edits and nothing else.
class FormsPanel extends StatefulWidget {
  const FormsPanel({super.key, required this.session});

  final PdfSession session;

  @override
  State<FormsPanel> createState() => _FormsPanelState();
}

class _FormsPanelState extends State<FormsPanel> {
  void _run(VoidCallback action) {
    action();
    widget.session.invalidate();
    setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final fields = pdf.pdfFormFields(id: widget.session.id);
    final hasXfa = pdf.pdfFormHasXfa(id: widget.session.id);

    return Scaffold(
      appBar: AppBar(
        title: Text(t('Fill form')),
        actions: [
          IconButton(
            icon: const Icon(Icons.undo),
            tooltip: t('Undo form edit'),
            onPressed: () => _run(() => guardSync(
                  context,
                  () => pdf.undoPdfForm(id: widget.session.id),
                )),
          ),
          IconButton(
            icon: const Icon(Icons.redo),
            tooltip: t('Redo form edit'),
            onPressed: () => _run(() => guardSync(
                  context,
                  () => pdf.redoPdfForm(id: widget.session.id),
                )),
          ),
          PopupMenuButton<String>(
            onSelected: (value) async {
              if (value != 'flatten') return;
              if (!await confirm(
                context,
                title: t('Flatten the form?'),
                confirmLabel: t('Flatten'),
                destructive: true,
              )) {
                return;
              }
              if (!mounted) return;
              _run(() => guardSync(
                    context,
                    () => pdf.flattenPdfForm(id: widget.session.id),
                    success: t('Form flattened'),
                  ));
            },
            itemBuilder: (context) => [
              PopupMenuItem(value: 'flatten', child: Text(t('Flatten form'))),
            ],
          ),
        ],
      ),
      body: fields.isEmpty
          ? EmptyState(
              t('No form fields'),
              icon: Icons.edit_note_outlined,
            )
          : ListView(
              children: [
                if (hasXfa)
                  ListTile(
                    leading: Icon(Icons.warning_amber_outlined),
                    title: Text(t('This form carries XFA')),
                  ),
                for (final field in fields) _field(context, field),
              ],
            ),
    );
  }

  Widget _field(BuildContext context, pdf.TitanPdfFormField field) {
    final label = field.alternateName ?? field.name;
    final subtitle = [
      if (field.readOnly) t('Read-only'),
      if (field.required_) t('Required'),
    ].join(' · ');

    switch (field.kind) {
      case pdf.TitanPdfFormFieldKind.checkbox:
        return SwitchListTile(
          title: Text(label),
          subtitle: subtitle.isEmpty ? null : Text(subtitle),
          value: field.value.text == 'Off' ? false : field.value.text != null,
          onChanged: field.readOnly
              ? null
              : (checked) => _run(() => guardSync(
                    context,
                    () => pdf.setPdfFormChecked(
                      id: widget.session.id,
                      fieldId: field.id,
                      checked: checked,
                    ),
                  )),
        );

      case pdf.TitanPdfFormFieldKind.radio:
      case pdf.TitanPdfFormFieldKind.dropdown:
      case pdf.TitanPdfFormFieldKind.list:
        final chosen = field.value.choices.join(', ');
        return ListTile(
          title: Text(label),
          subtitle: chosen.isEmpty
              ? null
              : Text(chosen, maxLines: 1, overflow: TextOverflow.ellipsis),
          trailing: PopupMenuButton<String>(
            enabled: !field.readOnly,
            onSelected: (value) => _run(() => guardSync(
                  context,
                  () => field.kind == pdf.TitanPdfFormFieldKind.radio
                      ? pdf.setPdfFormButtonValue(
                          id: widget.session.id,
                          fieldId: field.id,
                          value: value,
                        )
                      : pdf.setPdfFormChoices(
                          id: widget.session.id,
                          fieldId: field.id,
                          values: [value],
                        ),
                )),
            itemBuilder: (context) => [
              for (final option in field.options)
                PopupMenuItem(
                  value: option.exportValue,
                  child: Text(option.label),
                ),
            ],
          ),
        );

      case pdf.TitanPdfFormFieldKind.signature:
        return ListTile(
          leading: const Icon(Icons.draw_outlined),
          title: Text(label),
        );

      case pdf.TitanPdfFormFieldKind.text:
      case pdf.TitanPdfFormFieldKind.pushButton:
      case pdf.TitanPdfFormFieldKind.unknown:
        final typed = field.value.text ?? '';
        return ListTile(
          title: Text(label),
          subtitle: typed.isEmpty
              ? null
              : Text(typed, maxLines: 2, overflow: TextOverflow.ellipsis),
          trailing: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              IconButton(
                icon: const Icon(Icons.clear),
                onPressed: field.readOnly
                    ? null
                    : () => _run(() => guardSync(
                          context,
                          () => pdf.clearPdfFormField(
                            id: widget.session.id,
                            fieldId: field.id,
                          ),
                        )),
              ),
              IconButton(
                icon: const Icon(Icons.edit_outlined),
                onPressed: field.readOnly
                    ? null
                    : () async {
                        final value = await promptText(
                          context,
                          title: label,
                          initial: field.value.text ?? '',
                          multiline: field.multiline,
                        );
                        if (value == null || !mounted) return;
                        _run(() => guardSync(
                              context,
                              () => pdf.setPdfFormText(
                                id: widget.session.id,
                                fieldId: field.id,
                                value: value,
                              ),
                            ));
                      },
              ),
            ],
          ),
        );
    }
  }
}
