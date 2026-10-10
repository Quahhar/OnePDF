import 'package:flutter/material.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'account.dart';
import 'api.dart';
import 'i18n.dart';

/// Signing in with a TensorActivity account, the way the web does it.
///
/// The web view opens OnePDF's server at `auth/signin`; the server runs the
/// sign-in with TensorActivity Accounts and, once it is done, sends the web
/// view back to OnePDF's address with its session cookies set. That return is
/// caught here before it loads: the cookies stay in the web view's store, where
/// [Api] reads them, and the screen closes.
///
/// Returns true when somebody is signed in.
class SignInScreen extends StatefulWidget {
  const SignInScreen({super.key});

  static Future<bool> open(BuildContext context) async {
    final done = await Navigator.of(context).push<bool>(
      MaterialPageRoute(
        fullscreenDialog: true,
        builder: (_) => const SignInScreen(),
      ),
    );
    return done ?? false;
  }

  @override
  State<SignInScreen> createState() => _SignInScreenState();
}

class _SignInScreenState extends State<SignInScreen> {
  late final WebViewController _controller;
  var _loading = true;
  var _finishing = false;
  String? _problem;

  @override
  void initState() {
    super.initState();
    _controller = WebViewController()
      ..setJavaScriptMode(JavaScriptMode.unrestricted)
      ..setNavigationDelegate(
        NavigationDelegate(
          onNavigationRequest: _onNavigation,
          onPageStarted: (_) => setState(() => _loading = true),
          onPageFinished: (_) => setState(() => _loading = false),
          onWebResourceError: (error) {
            if (error.isForMainFrame ?? true) {
              setState(() {
                _loading = false;
                _problem = t('No connection');
              });
            }
          },
        ),
      )
      ..loadRequest(Api.signInUrl());
  }

  NavigationDecision _onNavigation(NavigationRequest request) {
    final url = Uri.tryParse(request.url);
    if (url == null) return NavigationDecision.prevent;
    final home = Uri.parse(Api.origin);
    final back =
        url.host == home.host &&
        url.path.startsWith(Api.appPath) &&
        !url.path.startsWith(Api.apiPath);
    if (!back) return NavigationDecision.navigate;
    // The server's way back: signed in, or not.
    final failed = url.queryParameters['signin'] == 'failed';
    _finish(failed);
    return NavigationDecision.prevent;
  }

  Future<void> _finish(bool failed) async {
    if (_finishing) return;
    setState(() => _finishing = true);
    final signedIn = !failed && await AccountStore.instance.finishedSigningIn();
    if (!mounted) return;
    if (signedIn) {
      Navigator.of(context).pop(true);
    } else {
      setState(() {
        _finishing = false;
        _problem = t('Sign-in failed');
      });
      _controller.loadRequest(Api.signInUrl());
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: t('Close'),
          icon: const Icon(Icons.close),
          onPressed: () => Navigator.of(context).pop(false),
        ),
        title: Text(t('Sign in')),
        bottom: _loading || _finishing
            ? const PreferredSize(
                preferredSize: Size.fromHeight(2),
                child: LinearProgressIndicator(minHeight: 2),
              )
            : null,
      ),
      body: Column(
        children: [
          if (_problem != null)
            MaterialBanner(
              content: Text(_problem!),
              actions: [
                TextButton(
                  onPressed: () => setState(() => _problem = null),
                  child: Text(t('Dismiss')),
                ),
              ],
            ),
          Expanded(child: WebViewWidget(controller: _controller)),
        ],
      ),
    );
  }
}
