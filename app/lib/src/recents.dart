import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:path_provider/path_provider.dart';
import 'package:shared_preferences/shared_preferences.dart';

/// One row in the recent documents list.
class RecentDocument {
  const RecentDocument({
    required this.id,
    required this.name,
    required this.openedAt,
    required this.sizeBytes,
    required this.pageCount,
  });

  /// The file name of this document's copy inside the store.
  final String id;

  /// What to call it on screen — the name it had when it was opened.
  final String name;

  final DateTime openedAt;
  final int sizeBytes;

  /// Zero when it was not known at the time.
  final int pageCount;

  Map<String, Object?> toJson() => {
    'id': id,
    'name': name,
    'openedAt': openedAt.millisecondsSinceEpoch,
    'sizeBytes': sizeBytes,
    'pageCount': pageCount,
  };

  static RecentDocument? fromJson(Object? value) {
    if (value is! Map) return null;
    final id = value['id'];
    final name = value['name'];
    final openedAt = value['openedAt'];
    if (id is! String || name is! String || openedAt is! int) return null;
    return RecentDocument(
      id: id,
      name: name,
      openedAt: DateTime.fromMillisecondsSinceEpoch(openedAt),
      sizeBytes: value['sizeBytes'] is int ? value['sizeBytes'] as int : 0,
      pageCount: value['pageCount'] is int ? value['pageCount'] as int : 0,
    );
  }
}

/// The documents this device has opened, most recent first.
///
/// Reopening needs the bytes, and the bytes are the one thing the app cannot
/// keep a reference to: an Android SAF `Uri` handed over by the file picker is
/// not durably readable, so a list of paths would be a list of rows that fail
/// when tapped. The store therefore keeps its own copy of each document in
/// app-private storage, which is also where the engine's work already happens.
///
/// That is a real cost in storage and a real statement about privacy, so both
/// are bounded and both are stated: at most [_maxEntries] documents, at most
/// [_maxTotalBytes] in total, nothing larger than [_maxDocumentBytes] copied
/// at all, and a "Clear recent files" action in Settings that empties it.
/// Nothing here ever leaves the device.
class Recents extends ChangeNotifier {
  Recents._();

  static final Recents instance = Recents._();

  static const _key = 'recents.v1';
  static const _directoryName = 'recents';
  static const _maxEntries = 12;
  static const _maxDocumentBytes = 40 * 1024 * 1024;
  static const _maxTotalBytes = 200 * 1024 * 1024;

  /// The size above which a document is opened but not remembered. Public so
  /// Settings can say what the rule is rather than leaving it a mystery.
  static const documentSizeLimit = _maxDocumentBytes;

  List<RecentDocument> _entries = const [];
  bool _loaded = false;

  List<RecentDocument> get entries => _entries;

  bool get loaded => _loaded;

  Future<void> load() async {
    if (_loaded) return;
    try {
      final preferences = await SharedPreferences.getInstance();
      final raw = preferences.getString(_key);
      if (raw != null) {
        final decoded = jsonDecode(raw);
        if (decoded is List) {
          _entries = [
            for (final item in decoded) ?RecentDocument.fromJson(item),
          ];
        }
      }
    } catch (error) {
      debugPrint('Recents unreadable: $error');
      _entries = const [];
    }
    _loaded = true;
    notifyListeners();
  }

  /// Record a document, replacing any earlier entry with the same name.
  ///
  /// One row per document rather than one per save: a file saved four times is
  /// the same recent document, and a list that says otherwise is a list nobody
  /// can find anything in.
  Future<void> remember(
    String name,
    Uint8List bytes, {
    int pageCount = 0,
  }) async {
    if (bytes.length > _maxDocumentBytes) return;
    await load();
    try {
      final directory = await _directory();
      final previous = _entries.where((entry) => entry.name == name).toList();
      final id = previous.isNotEmpty
          ? previous.first.id
          : '${DateTime.now().microsecondsSinceEpoch}.pdf';

      // Reopening a document from this list hands back the bytes it just read,
      // and writing them out again to record that it was opened is up to 40 MB
      // of disk for no change. Same name, same length, copy still there:
      // nothing to write, only the timestamp to move.
      final file = File('${directory.path}/$id');
      final unchanged =
          previous.isNotEmpty &&
          previous.first.sizeBytes == bytes.length &&
          await file.exists() &&
          await file.length() == bytes.length;
      if (!unchanged) await file.writeAsBytes(bytes, flush: true);

      final entry = RecentDocument(
        id: id,
        name: name,
        openedAt: DateTime.now(),
        sizeBytes: bytes.length,
        pageCount: pageCount,
      );
      final kept = [
        entry,
        for (final existing in _entries)
          if (existing.name != name) existing,
      ];
      _entries = await _trim(kept, directory);
      await _persist();
    } catch (error) {
      debugPrint('Recents not written: $error');
    }
  }

  /// The bytes behind a row, or null when the copy has gone missing — a user
  /// can clear app storage from Settings at any time, and the row must fail
  /// gracefully rather than throw.
  Future<Uint8List?> read(RecentDocument entry) async {
    try {
      final directory = await _directory();
      final file = File('${directory.path}/${entry.id}');
      if (!await file.exists()) {
        await forget(entry);
        return null;
      }
      return await file.readAsBytes();
    } catch (error) {
      debugPrint('Recent document unreadable: $error');
      return null;
    }
  }

  Future<void> forget(RecentDocument entry) async {
    await load();
    _entries = [for (final e in _entries) if (e.id != entry.id) e];
    await _delete(entry);
    await _persist();
  }

  Future<void> clear() async {
    await load();
    final removed = _entries;
    _entries = const [];
    for (final entry in removed) {
      await _delete(entry);
    }
    await _persist();
  }

  /// Total bytes the store is holding, for the line in Settings.
  int get storedBytes =>
      _entries.fold(0, (total, entry) => total + entry.sizeBytes);

  /// Drop the oldest entries until both ceilings are respected.
  Future<List<RecentDocument>> _trim(
    List<RecentDocument> candidates,
    Directory directory,
  ) async {
    final kept = <RecentDocument>[];
    var total = 0;
    for (final entry in candidates) {
      final withinCount = kept.length < _maxEntries;
      final withinBytes = total + entry.sizeBytes <= _maxTotalBytes;
      if (withinCount && withinBytes) {
        kept.add(entry);
        total += entry.sizeBytes;
      } else {
        await _delete(entry);
      }
    }
    return kept;
  }

  Future<void> _delete(RecentDocument entry) async {
    try {
      final directory = await _directory();
      final file = File('${directory.path}/${entry.id}');
      if (await file.exists()) await file.delete();
    } catch (error) {
      debugPrint('Recent document not deleted: $error');
    }
  }

  Future<Directory> _directory() async {
    final support = await getApplicationSupportDirectory();
    final directory = Directory('${support.path}/$_directoryName');
    if (!await directory.exists()) await directory.create(recursive: true);
    return directory;
  }

  Future<void> _persist() async {
    try {
      final preferences = await SharedPreferences.getInstance();
      await preferences.setString(
        _key,
        jsonEncode([for (final entry in _entries) entry.toJson()]),
      );
    } catch (error) {
      debugPrint('Recents not saved: $error');
    }
    notifyListeners();
  }
}
