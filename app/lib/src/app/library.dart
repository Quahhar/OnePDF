import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:crypto/crypto.dart' as crypto;
import 'package:flutter/foundation.dart';
import 'package:path_provider/path_provider.dart';

import 'account.dart';
import 'api.dart';
import 'i18n.dart';

/// Where an account's file is: in the account, on its way, or stuck (the
/// reason is in [LibraryEntry.cloudProblem]).
enum CloudState { saved, saving, failed }

/// A file opened here before.
class LibraryEntry {
  LibraryEntry({
    required this.id,
    required this.name,
    required this.size,
    required this.pages,
    required this.openedAt,
    required this.hash,
    this.starred = false,
    this.scanned = false,
    this.signed = false,
    this.owner,
    this.cloud,
    this.cloudProblem,
    this.local = true,
    this.remoteThumbnail = false,
    this.updatedAt = 0,
  });

  final String id;
  String name;
  int size;
  int pages;

  /// Milliseconds since the epoch.
  int openedAt;
  String hash;
  bool starred;
  bool scanned;
  bool signed;

  /// The account it belongs to, or null for this device's own list.
  final String? owner;
  CloudState? cloud;
  String? cloudProblem;

  /// Whether this device holds a copy.
  bool local;

  /// The account keeps a first-page picture of it.
  bool remoteThumbnail;
  int updatedAt;

  Map<String, Object?> toJson() => {
    'id': id,
    'name': name,
    'size': size,
    'pages': pages,
    'openedAt': openedAt,
    'hash': hash,
    'starred': starred,
    'scanned': scanned,
    'signed': signed,
    'owner': owner,
    'cloud': cloud?.name,
    'cloudProblem': cloudProblem,
    'local': local,
    'remoteThumbnail': remoteThumbnail,
    'updatedAt': updatedAt,
  };

  static LibraryEntry? fromJson(Object? value) {
    if (value is! Map) return null;
    final id = value['id'];
    final name = value['name'];
    if (id is! String || name is! String) return null;
    int number(Object? x) => x is num ? x.toInt() : 0;
    bool flag(Object? x) => x == true;
    return LibraryEntry(
      id: id,
      name: name,
      size: number(value['size']),
      pages: number(value['pages']),
      openedAt: number(value['openedAt']),
      hash: value['hash'] is String ? value['hash'] as String : '',
      starred: flag(value['starred']),
      scanned: flag(value['scanned']),
      signed: flag(value['signed']),
      owner: value['owner'] is String ? value['owner'] as String : null,
      cloud: CloudState.values
          .where((state) => state.name == value['cloud'])
          .firstOrNull,
      cloudProblem: value['cloudProblem'] is String
          ? value['cloudProblem'] as String
          : null,
      local: value['local'] != false,
      remoteThumbnail: flag(value['remoteThumbnail']),
      updatedAt: number(value['updatedAt']),
    );
  }
}

enum LibraryFilter { recent, starred, scanned, signed }

bool matchesFilter(LibraryEntry entry, LibraryFilter filter) =>
    switch (filter) {
      LibraryFilter.recent => true,
      LibraryFilter.starred => entry.starred,
      LibraryFilter.scanned => entry.scanned,
      LibraryFilter.signed => entry.signed,
    };

/// The files opened here before, so the Files tab can offer them again.
///
/// Two lists, never mixed, as on the web (OnePDFWeb/web/src/app/library.ts):
///
/// - **Signed out: this device's files**, the [limit] most recent, kept in the
///   app's own storage and nowhere else. Nothing is uploaded.
/// - **Signed in: that account's files**, and only that account's. Every file
///   opened or saved while signed in is also saved to the account by OnePDF's
///   server, and listed on every device the account signs in to. Only this
///   device's *copies* of them are limited; a copy comes back from the account
///   when the file is opened.
///
/// Every call here may fail, offline or with a full disk, and none of them may
/// take the editor down with it: the library is a convenience.
class Library extends ChangeNotifier {
  Library._();

  static final instance = Library._();

  /// How many files this device keeps, and how many copies of an account's.
  static const limit = 24;

  /// Larger files are opened, but not kept.
  static const maxFileBytes = 100 * 1024 * 1024;

  final List<LibraryEntry> _all = [];
  String? _owner;
  bool _loaded = false;
  bool _refreshing = false;
  Directory? _root;
  StreamSubscription<String?>? _ownerChanges;
  final _problems = StreamController<String>.broadcast();

  /// Problems saving to the account, in words for the person.
  Stream<String> get problems => _problems.stream;

  bool get loaded => _loaded;
  bool get refreshing => _refreshing;

  /// The list showing: the account's, or this device's, newest first.
  List<LibraryEntry> get entries {
    final mine = _all.where((e) => e.owner == _owner).toList()
      ..sort((a, b) => b.openedAt.compareTo(a.openedAt));
    return mine;
  }

  LibraryEntry? byId(String id) =>
      _all.where((e) => e.id == id && e.owner == _owner).firstOrNull;

  Future<void> load() async {
    if (_loaded) return;
    try {
      final file = await _index();
      if (await file.exists()) {
        final decoded = jsonDecode(await file.readAsString());
        if (decoded is List) {
          _all.addAll([for (final item in decoded) ?LibraryEntry.fromJson(item)]);
        }
      }
    } catch (error) {
      debugPrint('Library unreadable: $error');
    }
    final account = AccountStore.instance;
    _owner = account.signedIn ? account.account!.id : null;
    _ownerChanges = account.ownerChanges.listen(_ownerChanged);
    _loaded = true;
    notifyListeners();
    unawaited(refresh());
  }

  Future<void> _ownerChanged(String? next) async {
    final before = _owner;
    _owner = next;
    if (before != null && next == null) await _forgetCopiesOf(before);
    notifyListeners();
    if (next != null) {
      unawaited(refresh());
      unawaited(_resumeUploads());
    }
  }

  /// Fetches the account's list and merges it with what is here.
  Future<void> refresh() async {
    final who = _owner;
    if (who == null || _refreshing) return;
    _refreshing = true;
    notifyListeners();
    try {
      final response = await Api.get('files');
      if (response.status == 401) {
        AccountStore.instance.signedOutUnderneath();
        return;
      }
      final value = response.json;
      if (!response.ok || value is! Map || value['files'] is! List) return;
      if (_owner != who) return;
      final remote = <String, Map>{
        for (final file in value['files'] as List)
          if (file is Map && file['id'] is String) file['id'] as String: file,
      };
      // Gone from the account (deleted on another device): gone here, unless
      // it is still on its way there.
      for (final entry in _all.where((e) => e.owner == who).toList()) {
        if (!remote.containsKey(entry.id) && entry.cloud == CloudState.saved) {
          await _deleteLocal(entry);
          _all.remove(entry);
        }
      }
      for (final file in remote.values) {
        int number(Object? x) => x is num ? x.toInt() : 0;
        final id = file['id'] as String;
        final here = _all.where((e) => e.id == id && e.owner == who).firstOrNull;
        if (here == null) {
          _all.add(
            LibraryEntry(
              id: id,
              name: '${file['name'] ?? 'file.pdf'}',
              size: number(file['size']),
              pages: number(file['pages']),
              openedAt: number(file['openedAt']),
              hash: '${file['hash'] ?? ''}',
              starred: file['starred'] == true,
              scanned: file['scanned'] == true,
              signed: file['signed'] == true,
              owner: who,
              cloud: CloudState.saved,
              local: false,
              remoteThumbnail: file['hasThumbnail'] == true,
              updatedAt: number(file['updatedAt']),
            ),
          );
        } else if (here.cloud == CloudState.saved) {
          here
            ..name = '${file['name'] ?? here.name}'
            ..starred = file['starred'] == true
            ..openedAt = max(here.openedAt, number(file['openedAt']))
            ..remoteThumbnail = file['hasThumbnail'] == true;
          final updated = number(file['updatedAt']);
          if (here.hash != file['hash'] && updated > here.updatedAt) {
            // A newer version saved on another device: this copy is stale.
            await _deleteLocal(here);
            here
              ..local = false
              ..hash = '${file['hash']}'
              ..size = number(file['size'])
              ..pages = number(file['pages']);
          }
          here.updatedAt = updated;
        }
      }
      await _persist();
    } catch (error) {
      debugPrint('Account files unreadable: $error');
    } finally {
      _refreshing = false;
      notifyListeners();
    }
  }

  /// Keeps a file, or brings the one already kept to the top; signed in, also
  /// saves it to the account. A file is the same file when its name and
  /// contents are, or when [reuse] names it (a new version of an open file).
  /// Returns the entry's id, or null when nothing could be kept.
  Future<String?> remember(
    String name,
    Uint8List bytes, {
    required int pages,
    bool? scanned,
    bool? signed,
    String? reuse,
  }) async {
    await load();
    if (bytes.length > maxFileBytes) return null;
    final who = _owner;
    try {
      final hash = await compute(_sha256, bytes);
      final mine = _all.where((e) => e.owner == who);
      final existing =
          mine.where((e) => e.id == reuse).firstOrNull ??
          mine.where((e) => e.name == name && e.hash == hash).firstOrNull;
      final unchanged = existing != null && existing.hash == hash;
      final entry =
          existing ??
          LibraryEntry(
            id: _newId(),
            name: name,
            size: bytes.length,
            pages: pages,
            openedAt: 0,
            hash: hash,
            owner: who,
          );
      entry
        ..name = name
        ..size = bytes.length
        ..pages = pages
        ..scanned = scanned ?? entry.scanned
        ..signed = signed ?? entry.signed
        ..hash = hash
        ..openedAt = DateTime.now().millisecondsSinceEpoch;
      if (!unchanged || !entry.local || !await _fileOf(entry.id).exists()) {
        await _fileOf(entry.id).writeAsBytes(bytes, flush: true);
      }
      entry.local = true;
      if (existing == null) _all.add(entry);
      if (who != null) {
        if (!unchanged || entry.cloud != CloudState.saved) {
          entry
            ..cloud = CloudState.saving
            ..cloudProblem = null;
        }
      }
      await _trim();
      await _persist();
      notifyListeners();
      if (who != null) {
        if (entry.cloud == CloudState.saving) {
          _enqueueUpload(entry.id, who);
        } else {
          unawaited(_patch(entry.id, {'openedAt': entry.openedAt}));
        }
      }
      return entry.id;
    } catch (error) {
      debugPrint('Library not written: $error');
      return null;
    }
  }

  /// A kept file's bytes: this device's copy, or the account's.
  Future<Uint8List?> bytesOf(String id) async {
    final entry = byId(id);
    if (entry == null) return null;
    try {
      final file = _fileOf(id);
      if (entry.local && await file.exists()) return await file.readAsBytes();
      if (entry.owner == null) {
        await forget(id);
        return null;
      }
      final response = await Api.get('files/${Uri.encodeComponent(id)}');
      if (response.status == 401) {
        AccountStore.instance.signedOutUnderneath();
        return null;
      }
      if (!response.ok) return null;
      await file.writeAsBytes(response.body, flush: true);
      entry.local = true;
      await _trim(keep: id);
      await _persist();
      notifyListeners();
      return response.body;
    } catch (error) {
      debugPrint('File unreadable: $error');
      return null;
    }
  }

  /// The first page, small: kept here, or fetched from the account once.
  Future<File?> thumbnailOf(String id) async {
    final entry = byId(id);
    if (entry == null) return null;
    final file = _thumbOf(id);
    try {
      if (await file.exists()) return file;
      if (entry.owner == null || !entry.remoteThumbnail) return null;
      final response = await Api.get(
        'files/${Uri.encodeComponent(id)}/thumbnail',
      );
      if (!response.ok) return null;
      await file.writeAsBytes(response.body, flush: true);
      return file;
    } catch (_) {
      return null;
    }
  }

  Future<void> setThumbnail(String id, Uint8List png) async {
    final entry = byId(id);
    if (entry == null) return;
    try {
      await _thumbOf(id).writeAsBytes(png, flush: true);
      notifyListeners();
      if (entry.owner != null && entry.cloud == CloudState.saved) {
        unawaited(_putThumbnail(id, png));
      }
    } catch (_) {
      // Drawn without one.
    }
  }

  Future<void> rename(String id, String name) async {
    final entry = byId(id);
    final trimmed = name.trim();
    if (entry == null || trimmed.isEmpty) return;
    entry.name = trimmed.toLowerCase().endsWith('.pdf') ? trimmed : '$trimmed.pdf';
    await _persist();
    notifyListeners();
    if (entry.owner != null && entry.cloud == CloudState.saved) {
      await _patch(id, {'name': entry.name});
    }
  }

  Future<void> setStarred(String id, bool starred) async {
    final entry = byId(id);
    if (entry == null) return;
    entry.starred = starred;
    await _persist();
    notifyListeners();
    if (entry.owner != null && entry.cloud == CloudState.saved) {
      await _patch(id, {'starred': starred});
    }
  }

  /// Removes a file from the list. An account's file is deleted from the
  /// account too, on every device. Returns false when the account could not
  /// be reached, and nothing was removed.
  Future<bool> forget(String id) async {
    final entry = byId(id);
    if (entry == null) return true;
    if (entry.owner != null && entry.cloud != null) {
      try {
        final response = await Api.send(
          'DELETE',
          'files/${Uri.encodeComponent(id)}',
        );
        if (!response.ok && response.status != 404) return false;
      } catch (_) {
        return false;
      }
      unawaited(AccountStore.instance.refreshUsage());
    }
    await _deleteLocal(entry);
    _all.remove(entry);
    await _persist();
    notifyListeners();
    return true;
  }

  /// The account's files were all deleted (account menu).
  Future<void> forgetAccountList() async {
    final who = _owner;
    if (who == null) return;
    await _forgetCopiesOf(who, everything: true);
    notifyListeners();
  }

  // -------------------------------------------------------------- uploads --

  Future<void> _uploads = Future.value();
  final _queued = <String>{};
  Timer? _retry;

  void _enqueueUpload(String id, String who) {
    if (!_queued.add(id)) return;
    _uploads = _uploads
        .then((_) => _upload(id, who))
        .catchError((Object _) {})
        .whenComplete(() => _queued.remove(id));
  }

  Future<void> _upload(String id, String who) async {
    if (_owner != who) return;
    final entry = _all.where((e) => e.id == id && e.owner == who).firstOrNull;
    if (entry == null || entry.cloud == CloudState.saved) return;
    final file = _fileOf(id);
    if (!await file.exists()) return;
    final bytes = await file.readAsBytes();
    entry
      ..cloud = CloudState.saving
      ..cloudProblem = null;
    notifyListeners();

    final meta = {
      'name': entry.name,
      'pages': entry.pages,
      'starred': entry.starred,
      'scanned': entry.scanned,
      'signed': entry.signed,
      'hash': entry.hash,
      'openedAt': entry.openedAt,
    };
    ApiResponse? response;
    try {
      response = await Api.send(
        'PUT',
        'files/${Uri.encodeComponent(id)}',
        body: bytes,
        headers: {
          'onepdf-meta': base64Url
              .encode(utf8.encode(jsonEncode(meta)))
              .replaceAll('=', ''),
          'content-type': 'application/pdf',
        },
      );
    } catch (_) {
      response = null;
    }
    if (response == null) {
      entry
        ..cloud = CloudState.failed
        ..cloudProblem = t('Not uploaded yet');
      _retrySoon();
    } else if (response.ok) {
      entry
        ..cloud = CloudState.saved
        ..cloudProblem = null
        ..updatedAt = DateTime.now().millisecondsSinceEpoch;
      // What changed while the bytes were on their way goes now.
      final patch = <String, Object>{};
      if (entry.name != meta['name']) patch['name'] = entry.name;
      if (entry.starred != meta['starred']) patch['starred'] = entry.starred;
      if (patch.isNotEmpty) await _patch(id, patch);
      final thumb = _thumbOf(id);
      if (await thumb.exists()) {
        await _putThumbnail(id, await thumb.readAsBytes());
      }
      unawaited(AccountStore.instance.refreshUsage());
    } else if (response.status == 401) {
      entry
        ..cloud = CloudState.failed
        ..cloudProblem = t('Sign in again');
      AccountStore.instance.signedOutUnderneath();
    } else {
      final message =
          response.message ?? t('Not uploaded');
      entry
        ..cloud = CloudState.failed
        ..cloudProblem = message;
      _problems.add('${entry.name}: $message');
      // A full account stays full until something is deleted; anything else
      // may clear by itself.
      if (response.status != 507 &&
          response.status != 413 &&
          response.status != 400) {
        _retrySoon();
      }
    }
    await _persist();
    notifyListeners();
  }

  void _retrySoon() {
    if (_retry?.isActive ?? false) return;
    _retry = Timer(const Duration(seconds: 30), _resumeUploads);
  }

  Future<void> _resumeUploads() async {
    final who = _owner;
    if (who == null) return;
    for (final entry in _all.where((e) => e.owner == who)) {
      if (entry.cloud == CloudState.saving || entry.cloud == CloudState.failed) {
        _enqueueUpload(entry.id, who);
      }
    }
  }

  Future<void> _patch(String id, Map<String, Object> change) async {
    try {
      final response = await Api.send(
        'PATCH',
        'files/${Uri.encodeComponent(id)}',
        json: change,
      );
      if (response.status == 401) AccountStore.instance.signedOutUnderneath();
    } catch (_) {
      // The account keeps the old value until the next change.
    }
  }

  Future<void> _putThumbnail(String id, Uint8List png) async {
    try {
      await Api.send(
        'PUT',
        'files/${Uri.encodeComponent(id)}/thumbnail',
        body: png,
        headers: {'content-type': 'image/png'},
      );
    } catch (_) {
      // Shown from this device's copy meanwhile.
    }
  }

  // -------------------------------------------------------------- storage --

  Future<void> _trim({String? keep}) async {
    final mine = entries;
    final over = mine.where((e) => e.local).length - limit;
    if (over <= 0) return;
    final who = _owner;
    // Signed in, only copies of what the account already has are dropped;
    // signed out, the oldest unstarred files go.
    final spare = mine.reversed
        .where((e) => e.local && e.id != keep)
        .where((e) => who != null ? e.cloud == CloudState.saved : !e.starred)
        .take(over)
        .toList();
    for (final entry in spare) {
      await _deleteLocal(entry);
      if (who != null) {
        entry.local = false;
      } else {
        _all.remove(entry);
      }
    }
  }

  /// Signing out takes the account's copies off this device. What has not
  /// reached the account yet stays, hidden, until it signs in again.
  Future<void> _forgetCopiesOf(String owner, {bool everything = false}) async {
    for (final entry in _all.where((e) => e.owner == owner).toList()) {
      if (everything || entry.cloud == CloudState.saved || !entry.local) {
        await _deleteLocal(entry);
        _all.remove(entry);
      }
    }
    await _persist();
  }

  Future<void> _deleteLocal(LibraryEntry entry) async {
    for (final file in [_fileOf(entry.id), _thumbOf(entry.id)]) {
      try {
        if (await file.exists()) await file.delete();
      } catch (_) {
        // Left behind; overwritten if the id comes back.
      }
    }
  }

  Future<Directory> _directory() async {
    if (_root != null) return _root!;
    final support = await getApplicationSupportDirectory();
    final root = Directory('${support.path}/library');
    if (!await root.exists()) await root.create(recursive: true);
    return _root = root;
  }

  Future<File> _index() async => File('${(await _directory()).path}/index.json');

  File _fileOf(String id) => File('${_root!.path}/$id.pdf');

  File _thumbOf(String id) => File('${_root!.path}/$id.png');

  Future<void> _persist() async {
    try {
      final file = await _index();
      final temp = File('${file.path}.tmp');
      await temp.writeAsString(jsonEncode([for (final e in _all) e.toJson()]));
      await temp.rename(file.path);
    } catch (error) {
      debugPrint('Library index not written: $error');
    }
  }

  @override
  void dispose() {
    _ownerChanges?.cancel();
    _retry?.cancel();
    super.dispose();
  }
}

String _sha256(Uint8List bytes) => crypto.sha256.convert(bytes).toString();

/// A random UUID, as the web makes file ids.
String _newId() {
  final random = Random.secure();
  final bytes = List<int>.generate(16, (_) => random.nextInt(256));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  final hex = bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();
  return '${hex.substring(0, 8)}-${hex.substring(8, 12)}-${hex.substring(12, 16)}-'
      '${hex.substring(16, 20)}-${hex.substring(20)}';
}

/// "Today", "Yesterday", a weekday within the week, else the date.
String whenOpened(int at, {DateTime? now}) {
  final today = now ?? DateTime.now();
  DateTime day(DateTime d) => DateTime(d.year, d.month, d.day);
  final opened = DateTime.fromMillisecondsSinceEpoch(at);
  final days = day(today).difference(day(opened)).inDays;
  if (days <= 0) return t('Today');
  if (days == 1) return t('Yesterday');
  const weekdays = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
  const months = [
    'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun',
    'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec',
  ];
  if (days < 7) return t(weekdays[opened.weekday - 1]);
  return '${t(months[opened.month - 1])} ${opened.day}';
}

/// A byte count the way a person reads one.
String sizeOf(int bytes) {
  if (bytes < 1024) return '$bytes B';
  const units = ['KB', 'MB', 'GB'];
  var value = bytes / 1024;
  var unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return '${value < 10 ? value.toStringAsFixed(1) : value.round()} ${units[unit]}';
}
