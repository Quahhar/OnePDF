package com.quahhar.one_pdf_editor

import android.content.Intent
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

class MainActivity : FlutterActivity() {
    private var pdfOcrChannel: PdfOcrChannel? = null
    private var hostFilesChannel: HostFilesChannel? = null
    private var accountCookiesChannel: AccountCookiesChannel? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val messenger = flutterEngine.dartExecutor.binaryMessenger
        pdfOcrChannel = PdfOcrChannel(applicationContext, messenger)
        // The intent that started us may already be carrying a document. Offer
        // it now; the channel holds it until Dart is ready to take it.
        hostFilesChannel = HostFilesChannel(this, messenger).apply { offer(intent) }
        accountCookiesChannel = AccountCookiesChannel(messenger)
    }

    /** A second document, sent while we were already running. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        hostFilesChannel?.offer(intent)
    }

    override fun cleanUpFlutterEngine(flutterEngine: FlutterEngine) {
        pdfOcrChannel?.close()
        pdfOcrChannel = null
        hostFilesChannel?.close()
        hostFilesChannel = null
        accountCookiesChannel?.close()
        accountCookiesChannel = null
        super.cleanUpFlutterEngine(flutterEngine)
    }
}
