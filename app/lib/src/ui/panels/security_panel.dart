import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../rust/api/document.dart' as doc;
import '../../session.dart';
import '../common.dart';

/// Passwords, permissions, signature reporting and redaction.
class SecurityPanel extends StatefulWidget {
  const SecurityPanel({
    super.key,
    required this.session,
    required this.onReplaceBytes,
    required this.redactionRegions,
  });

  final PdfSession session;
  final Future<void> Function(Uint8List bytes, String reason) onReplaceBytes;

  /// Rectangles marked with the redact tool, in page points.
  final List<doc.TitanPdfRedactionRegion> redactionRegions;

  @override
  State<SecurityPanel> createState() => _SecurityPanelState();
}

class _SecurityPanelState extends State<SecurityPanel> {
  doc.TitanPdfSecurityInfo? _security;
  doc.TitanPdfSignatureInfo? _signatures;
  bool _loading = true;

  var _permissions = const doc.TitanPdfPermissions(
    printLowQuality: true,
    modify: true,
    copy: true,
    annotate: true,
    fillForms: true,
    accessibility: true,
    assemble: true,
    printHighQuality: true,
  );

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final bytes = await widget.session.bytes();
    if (!mounted) return;
    final security = await guard(
      context,
      () => doc.pdfSecurityInfo(bytes: bytes, password: widget.session.password),
    );
    if (!mounted) return;
    final signatures = await guard(
      context,
      () => doc.pdfSignatureInfo(bytes: bytes, password: widget.session.password),
    );
    if (!mounted) return;
    setState(() {
      _security = security;
      _signatures = signatures;
      if (security != null) _permissions = security.permissions;
      _loading = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    if (_loading) {
      return Scaffold(
        appBar: AppBar(title: const Text('Protect')),
        body: const Center(child: CircularProgressIndicator()),
      );
    }
    final security = _security;
    final signatures = _signatures;

    return Scaffold(
      appBar: AppBar(title: const Text('Protect')),
      body: ListView(
        children: [
          const SectionHeader('Encryption'),
          ListTile(
            leading: Icon(
              security?.encrypted == true ? Icons.lock : Icons.lock_open,
            ),
            title: Text(
              security?.encrypted == true ? 'Protected' : 'Not protected',
            ),
            subtitle: Text(
              security?.authentication == null
                  ? 'No password was needed to open this file.'
                  : 'Opened with the ${security!.authentication!.name} password.',
            ),
          ),

          const SectionHeader('Signatures'),
          ListTile(
            leading: const Icon(Icons.verified_outlined),
            title: Text('${signatures?.count ?? 0} signature fields'),
            subtitle: Text(
              [
                if (signatures?.certified == true) 'certified',
                if (signatures?.unsignedFields == true) 'has unsigned fields',
                if (signatures?.saveWillReportAChange == true)
                  'saving will show as a change',
              ].join(' · ').isEmpty
                  ? 'Detected, never verified. This engine makes no '
                        'validity claim.'
                  : '${[
                      if (signatures?.certified == true) 'certified',
                      if (signatures?.unsignedFields == true)
                        'has unsigned fields',
                      if (signatures?.saveWillReportAChange == true)
                        'saving will show as a change',
                    ].join(" · ")}\nDetected, never verified.',
              maxLines: 3,
            ),
          ),

          const SectionHeader('Permissions'),
          ..._permissionSwitches(),

          Padding(
            padding: const EdgeInsets.all(16),
            child: Row(
              children: [
                Expanded(
                  child: FilledButton.icon(
                    onPressed: _setPassword,
                    icon: const Icon(Icons.password),
                    label: const Text('Set password'),
                  ),
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: OutlinedButton.icon(
                    onPressed: security?.encrypted == true ? _removePassword : null,
                    icon: const Icon(Icons.lock_open),
                    label: const Text('Remove'),
                  ),
                ),
              ],
            ),
          ),

          const SectionHeader('Redaction'),
          ListTile(
            leading: const Icon(Icons.block_flipped),
            title: Text('${widget.redactionRegions.length} regions marked'),
            subtitle: const Text(
              'Content under each region is deleted, then covered. A region '
              'must cover an object completely or the engine refuses rather '
              'than discarding anything outside it.',
            ),
          ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: FilledButton.icon(
              onPressed: widget.redactionRegions.isEmpty ? null : _redact,
              icon: const Icon(Icons.delete_forever_outlined),
              label: const Text('Apply redaction'),
              style: FilledButton.styleFrom(
                backgroundColor: Theme.of(context).colorScheme.error,
              ),
            ),
          ),
          const SizedBox(height: 32),
        ],
      ),
    );
  }

  List<Widget> _permissionSwitches() {
    final entries = <String, (bool, doc.TitanPdfPermissions Function(bool))>{
      'Print (low quality)': (
        _permissions.printLowQuality,
        (value) => _copyWith(printLowQuality: value),
      ),
      'Print (high quality)': (
        _permissions.printHighQuality,
        (value) => _copyWith(printHighQuality: value),
      ),
      'Modify': (_permissions.modify, (value) => _copyWith(modify: value)),
      'Copy text': (_permissions.copy, (value) => _copyWith(copy: value)),
      'Annotate': (_permissions.annotate, (value) => _copyWith(annotate: value)),
      'Fill forms': (
        _permissions.fillForms,
        (value) => _copyWith(fillForms: value),
      ),
      'Accessibility extraction': (
        _permissions.accessibility,
        (value) => _copyWith(accessibility: value),
      ),
      'Assemble pages': (
        _permissions.assemble,
        (value) => _copyWith(assemble: value),
      ),
    };
    return [
      for (final entry in entries.entries)
        SwitchListTile(
          dense: true,
          title: Text(entry.key),
          value: entry.value.$1,
          onChanged: (value) =>
              setState(() => _permissions = entry.value.$2(value)),
        ),
    ];
  }

  doc.TitanPdfPermissions _copyWith({
    bool? printLowQuality,
    bool? modify,
    bool? copy,
    bool? annotate,
    bool? fillForms,
    bool? accessibility,
    bool? assemble,
    bool? printHighQuality,
  }) => doc.TitanPdfPermissions(
    printLowQuality: printLowQuality ?? _permissions.printLowQuality,
    modify: modify ?? _permissions.modify,
    copy: copy ?? _permissions.copy,
    annotate: annotate ?? _permissions.annotate,
    fillForms: fillForms ?? _permissions.fillForms,
    accessibility: accessibility ?? _permissions.accessibility,
    assemble: assemble ?? _permissions.assemble,
    printHighQuality: printHighQuality ?? _permissions.printHighQuality,
  );

  Future<void> _setPassword() async {
    final user = await promptText(
      context,
      title: 'User password',
      hint: 'needed to open the file',
    );
    if (user == null || !mounted) return;
    final owner = await promptText(
      context,
      title: 'Owner password',
      hint: 'needed to change permissions',
    );
    if (!mounted) return;
    await _rewrite(user.isEmpty ? null : user, owner?.isEmpty ?? true ? null : owner);
  }

  Future<void> _removePassword() async {
    if (!await confirm(
      context,
      title: 'Remove protection?',
      message: 'Anyone will be able to open this file.',
      confirmLabel: 'Remove',
      destructive: true,
    )) {
      return;
    }
    if (!mounted) return;
    await _rewrite(null, null);
  }

  Future<void> _rewrite(String? user, String? owner) async {
    final bytes = await widget.session.bytes();
    if (!mounted) return;
    final result = await guard(
      context,
      () => doc.setPdfSecurity(
        bytes: bytes,
        currentPassword: widget.session.password,
        userPassword: user,
        ownerPassword: owner,
        permissions: _permissions,
        allowSignatureInvalidation: false,
      ),
    );
    if (result != null) {
      await widget.onReplaceBytes(
        result,
        user == null ? 'Protection removed' : 'Password set',
      );
    }
  }

  Future<void> _redact() async {
    if (!await confirm(
      context,
      title: 'Apply redaction?',
      message:
          'The content under ${widget.redactionRegions.length} regions is '
          'deleted from the page. It cannot be selected, copied or searched '
          'afterwards. Optimise the file next to remove the earlier revision '
          'the append-only save leaves behind.',
      confirmLabel: 'Redact',
      destructive: true,
    )) {
      return;
    }
    if (!mounted) return;
    final bytes = await widget.session.bytes();
    if (!mounted) return;
    Future<doc.TitanPdfRedactionResult> redact(bool signed) =>
        doc.redactPdfDocument(
          bytes: bytes,
          password: widget.session.password,
          regions: widget.redactionRegions,
          options: doc.TitanPdfRedactionOptions(
            replacementColor: fromColor(Colors.black),
            allowSignedDocumentChange: signed,
          ),
        );
    final result = await guard(context, () async {
      try {
        return await redact(false);
      } catch (error) {
        // A signed file is redacted only once the person says so.
        if (!'$error'.contains('signature') || !mounted) rethrow;
        final agreed = await confirm(
          context,
          title: 'This file is signed',
          message: 'Redacting breaks the signature.',
          confirmLabel: 'Redact anyway',
          destructive: true,
        );
        return agreed ? redact(true) : null;
      }
    });
    if (result != null) {
      await widget.onReplaceBytes(result.bytes, 'Redaction applied');
    }
  }
}
