import 'package:flutter/material.dart';

import '../../rust/api/pdf_canvas.dart' as pdf;
import '../../session.dart';
import '../common.dart';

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
        title: const Text('Forms'),
        actions: [
          IconButton(
            icon: const Icon(Icons.undo),
            tooltip: 'Undo form edit',
            onPressed: () => _run(() => guardSync(
                  context,
                  () => pdf.undoPdfForm(id: widget.session.id),
                )),
          ),
          IconButton(
            icon: const Icon(Icons.redo),
            tooltip: 'Redo form edit',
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
                title: 'Flatten the form?',
                message:
                    'Field values become part of the page drawing. The form '
                    'stops being interactive, and that cannot be undone by '
                    'refilling it.',
                confirmLabel: 'Flatten',
                destructive: true,
              )) {
                return;
              }
              if (!mounted) return;
              _run(() => guardSync(
                    context,
                    () => pdf.flattenPdfForm(id: widget.session.id),
                    success: 'Form flattened',
                  ));
            },
            itemBuilder: (context) => const [
              PopupMenuItem(value: 'flatten', child: Text('Flatten form')),
            ],
          ),
        ],
      ),
      body: fields.isEmpty
          ? const EmptyState(
              'This document has no form fields.',
              icon: Icons.edit_note_outlined,
            )
          : ListView(
              children: [
                if (hasXfa)
                  const ListTile(
                    leading: Icon(Icons.warning_amber_outlined),
                    title: Text('This form carries XFA'),
                    subtitle: Text(
                      'The AcroForm fields below are edited; the XFA half is '
                      'preserved untouched.',
                    ),
                  ),
                for (final field in fields) _field(context, field),
              ],
            ),
    );
  }

  Widget _field(BuildContext context, pdf.TitanPdfFormField field) {
    final label = field.alternateName ?? field.name;
    final subtitle = '${field.kind.name}'
        '${field.readOnly ? " · read-only" : ""}'
        '${field.required_ ? " · required" : ""}';

    switch (field.kind) {
      case pdf.TitanPdfFormFieldKind.checkbox:
        return SwitchListTile(
          title: Text(label),
          subtitle: Text(subtitle),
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
        return ListTile(
          title: Text(label),
          subtitle: Text('$subtitle\n${field.value.choices.join(", ")}'),
          isThreeLine: true,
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
          subtitle: const Text(
            'Signature field. This engine detects signatures; it does not '
            'create or verify them.',
          ),
        );

      case pdf.TitanPdfFormFieldKind.text:
      case pdf.TitanPdfFormFieldKind.pushButton:
      case pdf.TitanPdfFormFieldKind.unknown:
        return ListTile(
          title: Text(label),
          subtitle: Text('$subtitle\n${field.value.text ?? "Empty"}'),
          isThreeLine: true,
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
