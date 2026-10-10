import 'dart:async';
import 'dart:convert';

import 'package:flutter/widgets.dart';
import 'package:shared_preferences/shared_preferences.dart';

import 'api.dart';

/// A TensorActivity account, as OnePDF's server describes it (`GET /me`).
@immutable
class Account {
  const Account({
    required this.id,
    required this.name,
    required this.givenName,
    required this.email,
  });

  final String id;
  final String name;
  final String givenName;
  final String email;

  /// What the badge shows: a first letter.
  String get initial {
    final source = (givenName.isNotEmpty ? givenName : name).trim();
    if (source.isNotEmpty) return source.characters.first.toUpperCase();
    return email.isNotEmpty ? email[0].toUpperCase() : '?';
  }

  String get displayName =>
      name.isNotEmpty ? name : (givenName.isNotEmpty ? givenName : email);

  Map<String, Object?> toJson() => {
    'id': id,
    'name': name,
    'givenName': givenName,
    'email': email,
  };

  static Account? fromJson(Object? value) {
    if (value is! Map) return null;
    String text(Object? x) => x is String ? x : '';
    final id = text(value['id']);
    if (id.isEmpty) return null;
    return Account(
      id: id,
      name: text(value['name']),
      givenName: text(value['givenName']),
      email: text(value['email']),
    );
  }
}

/// OnePDF's share of the account's storage (`GET /usage`).
@immutable
class Usage {
  const Usage(this.used, this.allowance);

  final int used;

  /// Null when the plan sets no limit.
  final int? allowance;
}

enum AccountPhase { unknown, signedOut, signedIn }

/// Who is signed in.
///
/// Signing in is optional, as on the web: signed out, files stay on this
/// device. Signed in, the files opened and saved here are also kept in the
/// account by OnePDF's server, and are there on every device it signs in to.
///
/// The account's name and email are kept on the device so the badge shows
/// before the server answers and while offline. They open nothing: the server
/// decides on every request.
class AccountStore extends ChangeNotifier {
  AccountStore._();

  static final instance = AccountStore._();

  static const _key = 'account.v1';

  AccountPhase _phase = AccountPhase.unknown;
  Account? _account;
  Usage? _usage;

  /// Called with the account id when somebody signs in, null when they leave.
  final _owner = StreamController<String?>.broadcast();

  AccountPhase get phase => _phase;
  Account? get account => _account;
  Usage? get usage => _usage;
  bool get signedIn => _phase == AccountPhase.signedIn && _account != null;
  Stream<String?> get ownerChanges => _owner.stream;

  /// Whether this device can sign in at all: it needs a web view.
  bool get canSignIn => AccountCookies.supported;

  Future<void> load() async {
    try {
      final prefs = await SharedPreferences.getInstance();
      final kept = Account.fromJson(jsonDecode(prefs.getString(_key) ?? 'null'));
      if (kept != null) _set(AccountPhase.signedIn, kept);
    } catch (_) {
      // Nothing kept: the server will say.
    }
    if (_phase == AccountPhase.unknown && !canSignIn) {
      _set(AccountPhase.signedOut, null);
    }
    unawaited(check());
  }

  /// Asks the server who is signed in, and believes it. Offline, a kept
  /// account stays, with its files as kept here.
  Future<void> check() async {
    if (!canSignIn) return;
    try {
      final response = await Api.get('me');
      if (response.ok) {
        final account = Account.fromJson(response.json);
        if (account != null) {
          await _remember(account);
          _set(AccountPhase.signedIn, account);
          unawaited(refreshUsage());
          return;
        }
      }
      if (response.status == 401 || response.ok) {
        await _remember(null);
        _set(AccountPhase.signedOut, null);
      }
    } catch (_) {
      if (_phase == AccountPhase.unknown) _set(AccountPhase.signedOut, null);
    }
  }

  /// The server answered a request with 401: signed out somewhere else.
  void signedOutUnderneath() => unawaited(check());

  Future<void> refreshUsage() async {
    if (!signedIn) return;
    try {
      final response = await Api.get('usage');
      final value = response.json;
      if (response.ok && value is Map) {
        final used = value['used'];
        final allowance = value['allowance'];
        _usage = Usage(
          used is num ? used.toInt() : 0,
          allowance is num ? allowance.toInt() : null,
        );
        notifyListeners();
      }
    } catch (_) {
      // Shown when it can be read.
    }
  }

  /// Sign-in finished in the web view: the cookies are in its store.
  Future<bool> finishedSigningIn() async {
    await check();
    return signedIn;
  }

  /// Ends the session on the server and clears the web view's cookies, the
  /// provider's included, so the next "Sign in" asks again.
  Future<void> signOut() async {
    try {
      await Api.send('POST', 'auth/signout');
    } catch (_) {
      // Unreachable: this device forgets the account anyway.
    }
    await AccountCookies.clear();
    await _remember(null);
    _usage = null;
    _set(AccountPhase.signedOut, null);
  }

  /// Deletes every file OnePDF keeps in the account.
  Future<bool> deleteAllFiles() async {
    try {
      final response = await Api.send('DELETE', 'files');
      if (response.ok) {
        _usage = Usage(0, _usage?.allowance);
        notifyListeners();
      }
      return response.ok;
    } catch (_) {
      return false;
    }
  }

  void _set(AccountPhase phase, Account? account) {
    final ownerBefore = signedIn ? _account!.id : null;
    _phase = phase;
    _account = account;
    final ownerAfter = signedIn ? account!.id : null;
    if (ownerBefore != ownerAfter) _owner.add(ownerAfter);
    notifyListeners();
  }

  Future<void> _remember(Account? account) async {
    try {
      final prefs = await SharedPreferences.getInstance();
      if (account == null) {
        await prefs.remove(_key);
      } else {
        await prefs.setString(_key, jsonEncode(account.toJson()));
      }
    } catch (_) {
      // Kept for this run only.
    }
  }
}

/// A size the way a person reads one, in powers of 1000, as the account page
/// counts storage.
String decimalSize(int bytes) {
  if (bytes < 1000) return '$bytes B';
  const units = ['KB', 'MB', 'GB', 'TB'];
  var value = bytes / 1000;
  var unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit++;
  }
  return '${value < 10 ? value.toStringAsFixed(1) : value.round()} ${units[unit]}';
}
