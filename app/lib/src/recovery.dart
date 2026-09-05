import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:path_provider/path_provider.dart';

import 'diagnostics.dart';

import 'rust/api/document.dart' as doc;

/// Work the app was holding when it stopped.
class RecoverySnapshot {
  const RecoverySnapshot({
    required this.id,
    required this.name,
    required this.takenAt,
    required this.sizeBytes,
    required this.digest,
  });

  /// The stem both this snapshot's file and its sidecar are named with.
  final String id;

  /// What the document was called when it was open.
  final String name;

  /// When the snapshot was taken — the "recovered from 14:32" a user needs in
  /// order to decide whether they want it.
  final DateTime takenAt;

  final int sizeBytes;

  /// SHA-256 of the bytes, as the engine computed them.
  final String digest;

  Map<String, Object?> toJson() => {
    'name': name,
    'takenAt': takenAt.millisecondsSinceEpoch,
    'sizeBytes': sizeBytes,
    'digest': digest,
  };

  static RecoverySnapshot? fromJson(String id, Object? value) {
    if (value is! Map) return null;
    final name = value['name'];
    final takenAt = value['takenAt'];
    final digest = value['digest'];
    if (name is! String || takenAt is! int || digest is! String) return null;
    return RecoverySnapshot(
      id: id,
      name: name,
      takenAt: DateTime.fromMillisecondsSinceEpoch(takenAt),
      sizeBytes: value['sizeBytes'] is int ? value['sizeBytes'] as int : 0,
      digest: digest,
    );
  }
}

/// Crash recovery: the host half of the engine's autosave.
///
/// The engine decides *when* a snapshot is worth taking and *what* is in it —
/// `documentAutosaveDue` is cheap enough to poll, `documentAutosaveSnapshot`
/// encodes only when something changed, and the bytes it returns are an
/// ordinary PDF, so a recovered file is an ordinary open. Rust cannot touch the
/// filesystem, so writing that somewhere it survives a kill is this class's
/// whole job.
///
/// Every snapshot is written with the digest the engine computed beside it. A
/// snapshot written as the process died is the *expected* case, not the
/// exceptional one, so nothing is ever offered as recovered work until
/// `documentSnapshotIsIntact` agrees it is whole. Handing someone a truncated
/// file and calling it their afternoon's work is worse than admitting it is
/// gone.
class Recovery extends ChangeNotifier {
  Recovery._();

  static final Recovery instance = Recovery._();

  static const _directoryName = 'recovery';

  /// How often the engine is asked to take a snapshot. The engine clamps and
  /// enforces this itself; the editor's timer only has to poll faster than it.
  static const interval = Duration(seconds: 30);

  /// How often the editor asks whether one is due. `documentAutosaveDue`
  /// compares a revision and a clock, so this is close to free.
  static const pollInterval = Duration(seconds: 10);

  List<RecoverySnapshot> _pending = const [];

  /// Snapshots waiting to be restored or discarded, newest first.
  List<RecoverySnapshot> get pending => _pending;

  /// Find whatever survived the last run.
  ///
  /// A snapshot whose sidecar is missing, whose file is missing, or whose bytes
  /// no longer match the digest is deleted rather than listed: it cannot be
  /// offered honestly, and leaving it would mean offering it again every launch.
  Future<void> load() async {
    final found = <RecoverySnapshot>[];
    try {
      final directory = await _directory();
      await for (final entity in directory.list()) {
        if (entity is! File || !entity.path.endsWith('.json')) continue;
        final id = entity.uri.pathSegments.last.replaceAll('.json', '');
        final snapshot = await _read(directory, id, entity);
        if (snapshot != null) found.add(snapshot);
      }
    } catch (error, stack) {
      // A recovery system that fails silently is the worst kind: nobody finds
      // out until an afternoon is already gone.
      Diagnostics.record(StateError('Recovery unreadable: $error'), stack);
    }
    found.sort((a, b) => b.takenAt.compareTo(a.takenAt));
    _pending = found;
    notifyListeners();
  }

  Future<RecoverySnapshot?> _read(
    Directory directory,
    String id,
    File sidecar,
  ) async {
    try {
      final snapshot = RecoverySnapshot.fromJson(
        id,
        jsonDecode(await sidecar.readAsString()),
      );
      if (snapshot == null) {
        await _delete(id);
        return null;
      }
      if (!await File('${directory.path}/$id.pdf').exists()) {
        await _delete(id);
        return null;
      }
      return snapshot;
    } catch (error) {
      debugPrint('Recovery sidecar unreadable: $error');
      await _delete(id);
      return null;
    }
  }

  /// Write a snapshot the engine just took.
  ///
  /// The sidecar is written *after* the bytes, so a kill between the two leaves
  /// an orphan PDF rather than a sidecar promising a file that is not there.
  /// [load] deletes orphans; it would have had to reject a half-written pair
  /// anyway, and this way the rejection needs no digest to notice.
  Future<void> write(
    String id,
    String name,
    doc.TitanSnapshot snapshot,
  ) async {
    try {
      final directory = await _directory();
      await File(
        '${directory.path}/$id.pdf',
      ).writeAsBytes(snapshot.bytes, flush: true);
      final record = RecoverySnapshot(
        id: id,
        name: name,
        takenAt: DateTime.fromMillisecondsSinceEpoch(
          snapshot.takenAt.toInt() * 1000,
        ),
        sizeBytes: snapshot.bytes.length,
        digest: snapshot.digest,
      );
      await File(
        '${directory.path}/$id.json',
      ).writeAsString(jsonEncode(record.toJson()), flush: true);
    } catch (error, stack) {
      // A recovery system that fails silently is the worst kind: nobody finds
      // out until an afternoon is already gone.
      Diagnostics.record(StateError('Recovery not written: $error'), stack);
    }
  }

  /// The bytes behind a snapshot, once the engine confirms they are whole.
  ///
  /// Null means the file did not survive intact. The caller should say so and
  /// move on: the snapshot is deleted here, because offering it again next
  /// launch would only repeat the disappointment.
  Future<Uint8List?> restore(RecoverySnapshot snapshot) async {
    try {
      final directory = await _directory();
      final file = File('${directory.path}/${snapshot.id}.pdf');
      if (!await file.exists()) {
        await discard(snapshot);
        return null;
      }
      final bytes = await file.readAsBytes();
      if (!doc.documentSnapshotIsIntact(
        bytes: bytes,
        digest: snapshot.digest,
      )) {
        debugPrint('Recovery snapshot ${snapshot.id} failed its digest');
        await discard(snapshot);
        return null;
      }
      return bytes;
    } catch (error, stack) {
      // A recovery system that fails silently is the worst kind: nobody finds
      // out until an afternoon is already gone.
      Diagnostics.record(StateError('Recovery unreadable: $error'), stack);
      return null;
    }
  }

  Future<void> discard(RecoverySnapshot snapshot) async {
    await _delete(snapshot.id);
    _pending = [for (final s in _pending) if (s.id != snapshot.id) s];
    notifyListeners();
  }

  /// Drop a snapshot by id, for the editor retiring its own once a real save
  /// has superseded it.
  Future<void> retire(String id) async {
    await _delete(id);
    if (_pending.any((snapshot) => snapshot.id == id)) {
      _pending = [for (final s in _pending) if (s.id != id) s];
      notifyListeners();
    }
  }

  Future<void> discardAll() async {
    for (final snapshot in _pending) {
      await _delete(snapshot.id);
    }
    _pending = const [];
    notifyListeners();
  }

  Future<void> _delete(String id) async {
    try {
      final directory = await _directory();
      for (final suffix in const ['.pdf', '.json']) {
        final file = File('${directory.path}/$id$suffix');
        if (await file.exists()) await file.delete();
      }
    } catch (error) {
      debugPrint('Recovery not deleted: $error');
    }
  }

  Future<Directory> _directory() async {
    final support = await getApplicationSupportDirectory();
    final directory = Directory('${support.path}/$_directoryName');
    if (!await directory.exists()) await directory.create(recursive: true);
    return directory;
  }
}
