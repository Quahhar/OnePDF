import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../../files.dart';
import '../../rust/api/document.dart' as doc;
import '../../session.dart';
import '../common.dart';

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
      title: 'Certificate password',
      hint: 'the password it was exported with',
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
      title: 'Your name',
      hint: 'as it should appear on the signature',
    );
    if (name == null || name.trim().isEmpty || !mounted) return;
    final organization = await promptText(
      context,
      title: 'Organisation',
      hint: 'blank for none',
    );
    if (!mounted) return;
    final password = await promptText(
      context,
      title: 'Choose a password',
      hint: 'protects the file this makes',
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
      success: 'Identity created',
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
      title: 'Save your identity',
      message:
          'This file is the only copy of your signing key. Save it somewhere '
          'safe. Without it you cannot sign as this identity again.',
      confirmLabel: 'Save',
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
      title: certify ? 'Why are you certifying this?' : 'Why are you signing?',
      hint: 'blank for none',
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
      certify ? 'Document certified' : 'Document signed',
    );
    if (mounted) Navigator.pop(context);
  }

  // -------------------------------------------------------------------- build

  @override
  Widget build(BuildContext context) {
    if (_loading) {
      return Scaffold(
        appBar: AppBar(title: const Text('Sign')),
        body: const Center(child: CircularProgressIndicator()),
      );
    }
    final checks = _checks ?? const <doc.TitanSignatureCheck>[];
    final certificate = _certificate;

    return Scaffold(
      appBar: AppBar(title: const Text('Sign')),
      body: ListView(
        children: [
          const SectionHeader('Signatures on this document'),
          if (checks.isEmpty)
            const ListTile(
              leading: Icon(Icons.info_outline),
              title: Text('Not signed'),
              subtitle: Text('Nothing in this document carries a signature.'),
            )
          else
            for (final check in checks) _checkTile(check),

          const SectionHeader('Sign with'),
          if (certificate == null) ...[
            ListTile(
              leading: const Icon(Icons.folder_open),
              title: const Text('Open a certificate file'),
              subtitle: const Text(
                'A .p12 or .pfx from a certificate authority. This is what '
                'makes a signature others can trust.',
              ),
              onTap: _openIdentity,
            ),
            ListTile(
              leading: const Icon(Icons.badge_outlined),
              title: const Text('Create an identity'),
              subtitle: const Text(
                'Seals the document just as strongly, but readers cannot '
                'confirm who signed; they will say "validity unknown".',
              ),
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
                '${certificate.selfSigned ? "Self-signed: readers will not confirm who signed." : "Issued by ${_commonName(certificate.issuer)}"}'
                '\nValid until ${certificate.notAfter.split("T").first}'
                '\n${_fingerprint(certificate.fingerprint)}',
              ),
              isThreeLine: true,
              trailing: IconButton(
                icon: const Icon(Icons.close),
                tooltip: 'Use a different identity',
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
                      label: const Text('Sign'),
                      onPressed: () => _sign(certify: false),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: OutlinedButton.icon(
                      icon: const Icon(Icons.workspace_premium_outlined),
                      label: const Text('Certify'),
                      onPressed: checks.isEmpty
                          ? () => _sign(certify: true)
                          : null,
                    ),
                  ),
                ],
              ),
            ),
            const Padding(
              padding: EdgeInsets.fromLTRB(16, 8, 16, 24),
              child: Text(
                'Certifying is the author’s seal and has to come first: a '
                'document can only be certified once, and only before anything '
                'else signs it.',
                style: TextStyle(fontSize: 12),
              ),
            ),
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
      title: Text(check.name ?? check.fieldName ?? 'Signature'),
      subtitle: Text(check.summary),
      children: [
        // The three findings, apart, because they are three different claims.
        _finding('The signed bytes are unchanged', check.digestMatches),
        _finding('The signature matches its certificate', check.signatureValid),
        _finding(
          'It covers the whole document as it is now',
          check.coversWholeDocument,
        ),
        if (check.reason != null)
          ListTile(dense: true, title: Text('Reason: ${check.reason}')),
        if (check.location != null)
          ListTile(dense: true, title: Text('Location: ${check.location}')),
        if (check.signedTime != null)
          ListTile(
            dense: true,
            title: Text('Signed at ${check.signedTime}'),
            subtitle: const Text('From inside the signature, so it is covered'),
          ),
        for (final certificate in check.chain)
          ListTile(
            dense: true,
            leading: const Icon(Icons.badge_outlined, size: 18),
            title: Text(_commonName(certificate.subject)),
            subtitle: Text(
              'Issued by ${_commonName(certificate.issuer)}\n'
              '${certificate.notBefore.split("T").first} to '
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
