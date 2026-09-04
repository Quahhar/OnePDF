package com.quahhar.one_pdf_editor

import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

class MainActivity : FlutterActivity() {
    private var pdfOcrChannel: PdfOcrChannel? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        pdfOcrChannel = PdfOcrChannel(
            applicationContext,
            flutterEngine.dartExecutor.binaryMessenger,
        )
    }

    override fun cleanUpFlutterEngine(flutterEngine: FlutterEngine) {
        pdfOcrChannel?.close()
        pdfOcrChannel = null
        super.cleanUpFlutterEngine(flutterEngine)
    }
}
