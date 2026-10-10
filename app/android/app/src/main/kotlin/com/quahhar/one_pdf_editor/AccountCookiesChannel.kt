package com.quahhar.one_pdf_editor

import android.webkit.CookieManager
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/**
 * The cookies OnePDF's server set in the sign-in web view.
 *
 * Signing in happens in a web view, the same flow the web app uses: OnePDF's
 * server runs it and answers with an `HttpOnly` session cookie. A page cannot
 * read that cookie, but the app can, through the web view's own cookie store,
 * and sends it with its requests to the server afterwards. Nothing else is
 * read from the store.
 */
class AccountCookiesChannel(messenger: BinaryMessenger) {
    private val channel = MethodChannel(messenger, "one_pdf/account_cookies")

    init {
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "get" -> {
                    val url = call.argument<String>("url")
                    if (url == null) {
                        result.error("bad_args", "url is required", null)
                        return@setMethodCallHandler
                    }
                    // Every cookie that would go with a request to `url`,
                    // HttpOnly ones included, as `name=value; name=value`.
                    result.success(CookieManager.getInstance().getCookie(url) ?: "")
                }
                "clear" -> {
                    CookieManager.getInstance().removeAllCookies { removed ->
                        CookieManager.getInstance().flush()
                        result.success(removed)
                    }
                }
                else -> result.notImplemented()
            }
        }
    }

    fun close() {
        channel.setMethodCallHandler(null)
    }
}
