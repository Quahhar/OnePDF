import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../files.dart';
import '../../rust/api/document.dart' as doc;
import '../../session.dart';
import '../common.dart';
import '../../app/i18n.dart';

/// Signing a document, and checking the signatures it already carries.
///
/// # What this screen has to be honest about
///
/// A signature proves two separate things, and a panel that runs them together
/// misleads whoever reads it:
///
/// * that the bytes have not changed since they were signed: arithmetic, and
///   this engine settles it;
/// * that the signer is who the certificate says: a statement about who
///   vouched for the key, which needs a trust store this app does not ship.
///
/// So nothing here ever says "valid" on its own. The engine composes the
/// wording (`TitanSignatureCheck.summary`) so the phone and the browser cannot
/// drift into claiming different things about the same file, and this screen
/// shows the three findings underneath it.
class SignaturePanel extends StatefulWidget {
  const SignaturePanel({
    super.key,
    required this.session,
    required this.onReplaceBytes,
  });

  final PdfSession session;

  /// Signing appends a revision, so it produces new bytes rather than editing
  /// the open session: the same route merging and redaction take.
  final Future<void> Function(Uint8List bytes, String reason) onReplaceBytes;

  @override
  State<SignaturePanel> createState() => _SignaturePanelState();
}

class _SignaturePanelState extends State<SignaturePanel> {
  List<doc.TitanSignatureCheck>? _checks;
  bool _loading = true;

  /// The identity to sign with: the PKCS#12 bytes and the password that opens
  /// them. Held only while this screen is open.
  Uint8List? _identity;
  String? _identityPassword;
  doc.TitanCertificate? _certificate;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final bytes = await widget.session.bytes();
    if (!mounted) return;
    final checks = await guard(
      context,
      () => doc.verifyPdfDocumentSignatures(
        bytes: bytes,
        password: widget.session.password,
      ),
    );
    if (!mounted) return;
    setState(() {
      _checks = checks;
      _loading = false;
    });
  }

  // ------------------------------------------------------------- identities

  /// Take an identity from a `.p12`/`.pfx` the user already holds.
  Future<void> _openIdentity() async {
    final picked = await Files.pickCertificate();
    if (picked == null || !mounted) return;
    final password = await promptText(
      context,
      title: t('Certificate password'),
      hint: t('the password it was exported with'),
      obscure: true,
    );
    if (password == null || !mounted) return;
    final certificate = await guard(
      context,
      () =>
          doc.readPdfSigningIdentity(pkcs12: picked.bytes, password: password),
    );
    if (certificate == null || !mounted) return;
    setState(() {
      _identity = picked.bytes;
      _identityPassword = password;
      _certificate = certificate;
    });
  }

  /// Make one here, when the user has none.
  ///
  /// The dialog says plainly what it is worth: a self-signed identity seals
  /// the document exactly as strongly, and no reader will confirm who signed.
  Future<void> _generateIdentity() async {
    final name = await promptText(
      context,
      title: t('Your name'),
      hint: t('as it should appear on the signature'),
    );
    if (name == null || name.trim().isEmpty || !mounted) return;
    final organization = await promptText(
      context,
      title: t('Organisation'),
      hint: t('blank for none'),
    );
    if (!mounted) return;
    final password = await promptText(
      context,
      title: t('Choose a password'),
      hint: t('protects the file this makes'),
      obscure: true,
    );
    if (password == null || password.isEmpty || !mounted) return;

    final identity = await guard(
      context,
      () => doc.generatePdfSigningIdentity(
        subject: doc.TitanSigningSubject(
          commonName: name.trim(),
          organization: organization?.trim().isEmpty ?? true
              ? null
              : organization!.trim(),
        ),
        validDays: 3650,
        password: password,
      ),
      success: t('Identity created'),
    );
    if (identity == null || !mounted) return;

    setState(() {
      _identity = Uint8List.fromList(identity.pkcs12);
      _identityPassword = password;
      _certificate = identity.certificate;
    });

    // The private key exists nowhere else. Offering to save it is not a
    // nicety: without the file, the identity is gone when this screen closes
    // and every document signed with it is signed by an identity that can
    // never be used again.
    if (!mounted) return;
    final save = await confirm(
      context,
      title: t('Save your identity'),
      confirmLabel: t('Save'),
    );
    if (save && mounted) {
      await Files.save(
        '${name.trim().replaceAll(RegExp(r'[^A-Za-z0-9 ]'), '')}.p12',
        Uint8List.fromList(identity.pkcs12),
        mimeType: 'application/x-pkcs12',
        extension: 'p12',
      );
    }
  }

  // ------------------------------------------------------------------ signing

  Future<void> _sign({required bool certify}) async {
    final identity = _identity;
    final password = _identityPassword;
    if (identity == null || password == null) return;

    final reason = await promptText(
      context,
      title: t('Reason'),
      hint: t('blank for none'),
    );
    if (!mounted) return;

    final bytes = await widget.session.bytes();
    if (!mounted) return;
    final signed = await guard(
      context,
      () => doc.signPdfDocument(
        bytes: bytes,
        password: widget.session.password,
        pkcs12: identity,
        pkcs12Password: password,
        options: doc.TitanSignatureOptions(
          reason: reason?.trim().isEmpty ?? true ? null : reason!.trim(),
          certification: certify
              ? doc.TitanCertificationLevel.formFillingAndSignatures
              : null,
        ),
      ),
    );
    if (signed == null || !mounted) return;
    await widget.onReplaceBytes(
      signed,
      certify ? t('Document certified') : t('Document signed'),
    );
    if (mounted) Navigator.pop(context);
  }

  // -------------------------------------------------------------------- build

  @override
  Widget build(BuildContext context) {
    if (_loading) {
      return Scaffold(
        appBar: AppBar(title: Text(t('Sign'))),
        body: const Center(child: CircularProgressIndicator()),
      );
    }
    final checks = _checks ?? const <doc.TitanSignatureCheck>[];
    final certificate = _certificate;

    return Scaffold(
      appBar: AppBar(title: Text(t('Sign'))),
      body: ListView(
        children: [
          SectionHeader(t('Signatures on this document')),
          if (checks.isEmpty)
            ListTile(
              leading: Icon(Icons.info_outline),
              title: Text(t('Not signed')),
            )
          else
            for (final check in checks) _checkTile(check),

          SectionHeader(t('Sign with')),
          if (certificate == null) ...[
            ListTile(
              leading: const Icon(Icons.folder_open),
              title: Text(t('Open a certificate file')),
              onTap: _openIdentity,
            ),
            ListTile(
              leading: const Icon(Icons.badge_outlined),
              title: Text(t('Create an identity')),
              onTap: _generateIdentity,
            ),
          ] else ...[
            ListTile(
              leading: Icon(
                certificate.selfSigned
                    ? Icons.help_outline
                    : Icons.verified_user,
              ),
              title: Text(_commonName(certificate.subject)),
              subtitle: Text(
                '${_commonName(certificate.issuer)}'
                ' · ${certificate.notAfter.split("T").first}'
                '\n${_fingerprint(certificate.fingerprint)}',
              ),
              isThreeLine: true,
              trailing: IconButton(
                icon: const Icon(Icons.close),
                tooltip: t('Use a different identity'),
                onPressed: () => setState(() {
                  _identity = null;
                  _identityPassword = null;
                  _certificate = null;
                }),
              ),
            ),
            const SizedBox(height: 8),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: Row(
                children: [
                  Expanded(
                    child: FilledButton.icon(
                      icon: const Icon(Icons.draw_outlined),
                      label: Text(t('Sign')),
                      onPressed: () => _sign(certify: false),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: OutlinedButton.icon(
                      icon: const Icon(Icons.workspace_premium_outlined),
                      label: Text(t('Certify')),
                      onPressed: checks.isEmpty
                          ? () => _sign(certify: true)
                          : null,
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(height: 24),
          ],
        ],
      ),
    );
  }

  Widget _checkTile(doc.TitanSignatureCheck check) {
    final sound =
        check.problem == null && check.digestMatches && check.signatureValid;
    return ExpansionTile(
      leading: Icon(
        sound
            ? (check.coversWholeDocument
                  ? Icons.verified_outlined
                  : Icons.history)
            : Icons.report_gmailerrorred_outlined,
        color: sound ? null : Theme.of(context).colorScheme.error,
      ),
      title: Text(check.name ?? check.fieldName ?? t('Signature')),
      subtitle: Text(check.summary),
      children: [
        // The three findings, apart, because they are three different claims.
        _finding(t('Unchanged since signing'), check.digestMatches),
        _finding(t('Matches its certificate'), check.signatureValid),
        _finding(
          t('Covers the whole document'),
          check.coversWholeDocument,
        ),
        if (check.reason != null)
          ListTile(dense: true, title: Text(t('Reason: {value}', {'value': check.reason!}))),
        if (check.location != null)
          ListTile(dense: true, title: Text(t('Location: {value}', {'value': check.location!}))),
        if (check.signedTime != null)
          ListTile(
            dense: true,
            title: Text(t('Signed {time}', {'time': check.signedTime!})),
          ),
        for (final certificate in check.chain)
          ListTile(
            dense: true,
            leading: const Icon(Icons.badge_outlined, size: 18),
            title: Text(_commonName(certificate.subject)),
            subtitle: Text(
              '${_commonName(certificate.issuer)}\n'
              '${certificate.notBefore.split("T").first} – '
              '${certificate.notAfter.split("T").first}\n'
              '${_fingerprint(certificate.fingerprint)}',
            ),
            isThreeLine: true,
          ),
        if (check.problem != null)
          ListTile(
            dense: true,
            leading: const Icon(Icons.error_outline, size: 18),
            title: Text(check.problem!),
          ),
      ],
    );
  }

  Widget _finding(String what, bool holds) => ListTile(
    dense: true,
    leading: Icon(
      holds ? Icons.check : Icons.close,
      size: 18,
      color: holds ? null : Theme.of(context).colorScheme.error,
    ),
    title: Text(what),
  );

  /// The readable part of a distinguished name.
  static String _commonName(String subject) {
    for (final part in LineSplitter.split(subject.replaceAll(',', '\n'))) {
      final trimmed = part.trim();
      if (trimmed.startsWith('CN=')) return trimmed.substring(3);
    }
    return subject;
  }

  /// A SHA-256 fingerprint in pairs, the way every other tool prints one.
  static String _fingerprint(String hex) {
    final pairs = <String>[];
    for (var index = 0; index + 1 < hex.length; index += 2) {
      pairs.add(hex.substring(index, index + 2));
    }
    return pairs.join(':');
  }
}
