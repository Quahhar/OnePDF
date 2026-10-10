import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';

import '../files.dart';
import 'i18n.dart';
import 'widgets.dart';

/// A file a panel made, to be saved or shared.
class OutFile {
  const OutFile(this.name, this.bytes, this.mimeType);

  final String name;
  final Uint8List bytes;
  final String mimeType;

  String get extension {
    final dot = name.lastIndexOf('.');
    return dot < 0 ? 'bin' : name.substring(dot + 1).toLowerCase();
  }
}

/// Saves what a panel made where the person chooses: one file as itself,
/// several in one .zip, the way a phone keeps a batch together. Returns true
/// when it was written.
Future<bool> saveOut(
  BuildContext context,
  List<OutFile> files, {
  required String zipName,
}) async {
  if (files.isEmpty) return false;
  final out = files.length == 1
      ? files.first
      : OutFile(zipName, storedZip(files), 'application/zip');
  final written = await Files.save(
    out.name,
    out.bytes,
    mimeType: out.mimeType,
    extension: out.extension,
  );
  if (written != null && context.mounted) toast(context, t('Saved {name}', {'name': out.name}));
  return written != null;
}

/// Hands what a panel made to another app.
Future<void> shareOut(
  BuildContext context,
  List<OutFile> files, {
  required String zipName,
}) async {
  if (files.isEmpty) return;
  final out = files.length == 1
      ? files.first
      : OutFile(zipName, storedZip(files), 'application/zip');
  final shared = await Files.share(out.name, out.bytes);
  if (!shared && context.mounted) toast(context, t('Nothing on this device can take it.'));
}

/// A .zip of [files], stored rather than compressed: PDFs, pictures and
/// Office files are compressed already, and storing keeps this small enough
/// to write here rather than add a library for.
Uint8List storedZip(List<OutFile> files) {
  final body = BytesBuilder(copy: false);
  final directory = BytesBuilder(copy: false);
  final taken = <String>{};
  var offset = 0;
  for (final file in files) {
    var name = file.name;
    for (var n = 2; !taken.add(name); n++) {
      final dot = file.name.lastIndexOf('.');
      name = dot < 0
          ? '${file.name} ($n)'
          : '${file.name.substring(0, dot)} ($n)${file.name.substring(dot)}';
    }
    final nameBytes = utf8.encode(name);
    final crc = _crc32(file.bytes);
    final size = file.bytes.length;

    final local = ByteData(30)
      ..setUint32(0, 0x04034b50, Endian.little)
      ..setUint16(4, 20, Endian.little)
      ..setUint16(6, 0x0800, Endian.little) // names are UTF-8
      ..setUint16(8, 0, Endian.little) // stored
      ..setUint16(10, 0, Endian.little)
      ..setUint16(12, 0x21, Endian.little) // 1980-01-01
      ..setUint32(14, crc, Endian.little)
      ..setUint32(18, size, Endian.little)
      ..setUint32(22, size, Endian.little)
      ..setUint16(26, nameBytes.length, Endian.little)
      ..setUint16(28, 0, Endian.little);
    body
      ..add(local.buffer.asUint8List())
      ..add(nameBytes)
      ..add(file.bytes);

    final central = ByteData(46)
      ..setUint32(0, 0x02014b50, Endian.little)
      ..setUint16(4, 20, Endian.little)
      ..setUint16(6, 20, Endian.little)
      ..setUint16(8, 0x0800, Endian.little)
      ..setUint16(10, 0, Endian.little)
      ..setUint16(12, 0, Endian.little)
      ..setUint16(14, 0x21, Endian.little)
      ..setUint32(16, crc, Endian.little)
      ..setUint32(20, size, Endian.little)
      ..setUint32(24, size, Endian.little)
      ..setUint16(28, nameBytes.length, Endian.little)
      ..setUint32(42, offset, Endian.little);
    directory
      ..add(central.buffer.asUint8List())
      ..add(nameBytes);
    offset += 30 + nameBytes.length + size;
  }
  final directoryBytes = directory.takeBytes();
  final end = ByteData(22)
    ..setUint32(0, 0x06054b50, Endian.little)
    ..setUint16(8, files.length, Endian.little)
    ..setUint16(10, files.length, Endian.little)
    ..setUint32(12, directoryBytes.length, Endian.little)
    ..setUint32(16, offset, Endian.little);
  body
    ..add(directoryBytes)
    ..add(end.buffer.asUint8List());
  return body.takeBytes();
}

final _crcTable = List<int>.generate(256, (n) {
  var c = n;
  for (var k = 0; k < 8; k++) {
    c = (c & 1) != 0 ? 0xEDB88320 ^ (c >>> 1) : c >>> 1;
  }
  return c;
});

int _crc32(Uint8List bytes) {
  var crc = 0xFFFFFFFF;
  for (final byte in bytes) {
    crc = _crcTable[(crc ^ byte) & 0xFF] ^ (crc >>> 8);
  }
  return (crc ^ 0xFFFFFFFF) & 0xFFFFFFFF;
}
