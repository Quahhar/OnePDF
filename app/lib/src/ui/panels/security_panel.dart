import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../rust/api/document.dart' as doc;
import '../../session.dart';
import '../common.dart';
import '../../app/i18n.dart';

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
        appBar: AppBar(title: Text(t('Password'))),
        body: const Center(child: CircularProgressIndicator()),
      );
    }
    final security = _security;
    final signatures = _signatures;

    return Scaffold(
      appBar: AppBar(title: Text(t('Protect'))),
      body: ListView(
        children: [
          SectionHeader(t('Encryption')),
          ListTile(
            leading: Icon(
              security?.encrypted == true ? Icons.lock : Icons.lock_open,
            ),
            title: Text(
              security?.encrypted == true ? t('Protected') : t('Not protected'),
            ),
          ),

          SectionHeader(t('Signatures')),
          ListTile(
            leading: const Icon(Icons.verified_outlined),
            title: Text(tn('{n} signature field', '{n} signature fields', signatures?.count ?? 0)),
            subtitle: signatures?.certified == true
                ? Text(t('Certified'))
                : null,
          ),

          SectionHeader(t('Permissions')),
          ..._permissionSwitches(),

          Padding(
            padding: const EdgeInsets.all(16),
            child: Row(
              children: [
                Expanded(
                  child: FilledButton.icon(
                    onPressed: _setPassword,
                    icon: const Icon(Icons.password),
                    label: Text(t('Set password')),
                  ),
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: OutlinedButton.icon(
                    onPressed: security?.encrypted == true ? _removePassword : null,
                    icon: const Icon(Icons.lock_open),
                    label: Text(t('Remove')),
                  ),
                ),
              ],
            ),
          ),

          SectionHeader(t('Redaction')),
          ListTile(
            leading: const Icon(Icons.block_flipped),
            title: Text(tn('{n} area marked', '{n} areas marked', widget.redactionRegions.length)),
          ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: FilledButton.icon(
              onPressed: widget.redactionRegions.isEmpty ? null : _redact,
              icon: const Icon(Icons.delete_forever_outlined),
              label: Text(t('Apply redaction')),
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
          title: Text(t(entry.key)),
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
      title: t('User password'),
      hint: t('needed to open the file'),
    );
    if (user == null || !mounted) return;
    final owner = await promptText(
      context,
      title: t('Owner password'),
      hint: t('needed to change permissions'),
    );
    if (!mounted) return;
    await _rewrite(user.isEmpty ? null : user, owner?.isEmpty ?? true ? null : owner);
  }

  Future<void> _removePassword() async {
    if (!await confirm(
      context,
      title: t('Remove protection?'),
      confirmLabel: t('Remove'),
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
        user == null ? t('Protection removed') : t('Password set'),
      );
    }
  }

  Future<void> _redact() async {
    if (!await confirm(
      context,
      title: t('Apply redaction?'),
      confirmLabel: t('Redact'),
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
          title: t('This file is signed'),
          confirmLabel: t('Redact anyway'),
          destructive: true,
        );
        return agreed ? redact(true) : null;
      }
    });
    if (result != null) {
      await widget.onReplaceBytes(result.bytes, t('Redaction applied'));
    }
  }
}
