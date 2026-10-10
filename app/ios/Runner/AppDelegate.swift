import Flutter
import UIKit
import WebKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    if let registrar = engineBridge.pluginRegistry.registrar(forPlugin: "AccountCookies") {
      AccountCookies.register(messenger: registrar.messenger())
    }
  }
}

/// The cookies OnePDF's server set in the sign-in web view.
///
/// Signing in happens in a web view, the flow the web app uses: OnePDF's server
/// runs it and answers with an HttpOnly session cookie. A page cannot read
/// that cookie, but the app can, through the web view's own cookie store, and
/// sends it with its requests to the server afterwards. Nothing else is read
/// from the store. Android does the same in AccountCookiesChannel.kt.
enum AccountCookies {
  static func register(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: "one_pdf/account_cookies", binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      let store = WKWebsiteDataStore.default()
      switch call.method {
      case "get":
        guard let args = call.arguments as? [String: Any],
              let text = args["url"] as? String,
              let url = URL(string: text),
              let host = url.host
        else {
          result(FlutterError(code: "bad_args", message: "url is required", details: nil))
          return
        }
        store.httpCookieStore.getAllCookies { cookies in
          // Every cookie that would go with a request to `url`, as
          // `name=value; name=value`.
          let path = url.path.isEmpty ? "/" : url.path
          let matching = cookies.filter { cookie in
            let domain = cookie.domain.hasPrefix(".") ? String(cookie.domain.dropFirst()) : cookie.domain
            let hostMatches = host == domain || host.hasSuffix("." + domain)
            let pathMatches = path.hasPrefix(cookie.path)
            let notExpired = cookie.expiresDate.map { $0 > Date() } ?? true
            return hostMatches && pathMatches && notExpired && (!cookie.isSecure || url.scheme == "https")
          }
          result(matching.map { "\($0.name)=\($0.value)" }.joined(separator: "; "))
        }
      case "clear":
        store.removeData(
          ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(),
          modifiedSince: Date(timeIntervalSince1970: 0)
        ) {
          result(true)
        }
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }
}
