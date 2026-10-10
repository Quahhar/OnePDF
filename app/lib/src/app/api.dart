import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// OnePDF's server (OnePDFWeb/server), the one the web app uses, at
/// `<origin>/onepdf/api/`.
///
/// The server keeps people signed in with two cookies: its own `HttpOnly`
/// session, and the site's `ta_signed_in`, whose absence ends the session.
/// Both are set in the sign-in web view ([SignInScreen]) and stay in that web
/// view's cookie store, which outlives the app. Every request here reads them
/// from there, so the app never keeps a copy of a credential of its own and
/// signing out is clearing that store.
class Api {
  Api._();

  static const origin = String.fromEnvironment(
    'ONEPDF_ORIGIN',
    defaultValue: 'https://tensoractivity.com',
  );
  static const appPath = '/onepdf/';
  static const apiPath = '${appPath}api/';

  static Uri url(String path, [Map<String, String>? query]) =>
      Uri.parse('$origin$apiPath$path').replace(queryParameters: query);

  /// Where the sign-in web view starts, and comes back to.
  static Uri signInUrl() => url('auth/signin', {'back': appPath});

  static final _client = HttpClient()
    ..connectionTimeout = const Duration(seconds: 15)
    ..userAgent = 'OnePDF-App';

  /// What every request that changes something carries (server: routes.rs).
  static const writeHeader = 'x-onepdf';

  static Future<ApiResponse> get(String path) => send('GET', path);

  static Future<ApiResponse> send(
    String method,
    String path, {
    Object? json,
    Uint8List? body,
    Map<String, String> headers = const {},
  }) async {
    final cookie = await AccountCookies.header();
    final request = await _client.openUrl(method, url(path));
    if (cookie.isNotEmpty) request.headers.set(HttpHeaders.cookieHeader, cookie);
    if (method != 'GET') request.headers.set(writeHeader, '1');
    request.headers.set(HttpHeaders.cacheControlHeader, 'no-store');
    headers.forEach(request.headers.set);
    if (json != null) {
      final bytes = utf8.encode(jsonEncode(json));
      request.headers.contentType = ContentType.json;
      request.contentLength = bytes.length;
      request.add(bytes);
    } else if (body != null) {
      request.contentLength = body.length;
      request.add(body);
    } else if (method != 'GET') {
      request.contentLength = 0;
    }
    final response = await request.close().timeout(const Duration(minutes: 5));
    final builder = BytesBuilder(copy: false);
    await for (final chunk in response) {
      builder.add(chunk);
    }
    return ApiResponse(response.statusCode, builder.takeBytes());
  }
}

class ApiResponse {
  ApiResponse(this.status, this.body);

  final int status;
  final Uint8List body;

  bool get ok => status >= 200 && status < 300;

  Object? get json {
    try {
      return jsonDecode(utf8.decode(body));
    } catch (_) {
      return null;
    }
  }

  /// The server's own words for a refusal, when it gave any.
  String? get message {
    final value = json;
    return value is Map && value['message'] is String
        ? value['message'] as String
        : null;
  }
}

/// The sign-in web view's cookies, read by the host (Android:
/// AccountCookiesChannel.kt; iOS: AppDelegate.swift). Elsewhere there is no
/// web view, so nobody can sign in, and the app works signed out.
class AccountCookies {
  AccountCookies._();

  static const _channel = MethodChannel('one_pdf/account_cookies');

  static bool get supported =>
      !kIsWeb && (Platform.isAndroid || Platform.isIOS);

  /// `name=value; name=value` for a request to the server, or empty.
  static Future<String> header() async {
    if (!supported) return '';
    try {
      final value = await _channel.invokeMethod<String>('get', {
        'url': '${Api.origin}${Api.apiPath}',
      });
      return value ?? '';
    } catch (_) {
      return '';
    }
  }

  static Future<void> clear() async {
    if (!supported) return;
    try {
      await _channel.invokeMethod<Object?>('clear');
    } catch (_) {
      // Nothing to clear.
    }
  }
}
