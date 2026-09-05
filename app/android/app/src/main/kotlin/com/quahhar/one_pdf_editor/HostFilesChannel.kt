package com.quahhar.one_pdf_editor

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import androidx.core.content.FileProvider
import androidx.core.content.IntentCompat
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.EventChannel
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.Executors

/**
 * The two things only the host can do with a file: take one another app handed
 * us, and hand one back out.
 *
 * Bytes cross in both directions and nothing else does. Rust never sees a path
 * or a SAF `Uri`, exactly as with the file picker — this channel is the same
 * boundary, reached from a different direction.
 */
class HostFilesChannel(
    private val activity: Activity,
    messenger: BinaryMessenger,
) : MethodChannel.MethodCallHandler, EventChannel.StreamHandler, AutoCloseable {
    private val channel = MethodChannel(messenger, CHANNEL)
    private val events = EventChannel(messenger, EVENT_CHANNEL)
    private val executor = Executors.newSingleThreadExecutor()
    private val mainHandler = Handler(Looper.getMainLooper())

    /** A document that arrived before Dart was listening for one. */
    private var pending: Map<String, Any>? = null
    private var sink: EventChannel.EventSink? = null

    init {
        channel.setMethodCallHandler(this)
        events.setStreamHandler(this)
    }

    /**
     * Offer whatever a launch or a new intent carried.
     *
     * Reading happens off the main thread: a document arriving from another app
     * can be as large as one picked by hand, and the first frame should not
     * wait on it.
     */
    fun offer(intent: Intent?) {
        val uri = intent?.pdfUri() ?: return
        executor.execute {
            val document = read(uri) ?: return@execute
            mainHandler.post {
                val listener = sink
                if (listener != null) listener.success(document) else pending = document
            }
        }
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            METHOD_TAKE -> {
                result.success(pending)
                pending = null
            }
            METHOD_SHARE -> share(call, result)
            else -> result.notImplemented()
        }
    }

    override fun onListen(arguments: Any?, sink: EventChannel.EventSink?) {
        this.sink = sink
        // A document that landed before Dart attached is still the one the user
        // asked for; deliver it rather than making them find it again.
        val waiting = pending
        if (waiting != null && sink != null) {
            pending = null
            sink.success(waiting)
        }
    }

    override fun onCancel(arguments: Any?) {
        sink = null
    }

    private fun share(call: MethodCall, result: MethodChannel.Result) {
        val fileName = call.argument<String>("fileName")
        val bytes = call.argument<ByteArray>("bytes")
        if (fileName == null || bytes == null) {
            result.error("share_request", "fileName and bytes are required", null)
            return
        }
        executor.execute {
            try {
                val directory = File(activity.cacheDir, SHARED_DIRECTORY)
                directory.mkdirs()
                sweep(directory)
                val file = File(directory, sanitize(fileName))
                FileOutputStream(file).use { it.write(bytes) }
                val uri = FileProvider.getUriForFile(
                    activity,
                    "${activity.packageName}.fileprovider",
                    file,
                )
                mainHandler.post {
                    val send = Intent(Intent.ACTION_SEND).apply {
                        type = MIME_PDF
                        putExtra(Intent.EXTRA_STREAM, uri)
                        putExtra(Intent.EXTRA_TITLE, fileName)
                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    }
                    activity.startActivity(Intent.createChooser(send, null))
                    result.success(true)
                }
            } catch (error: Exception) {
                mainHandler.post { result.error("share_failed", error.message, null) }
            }
        }
    }

    private fun read(uri: Uri): Map<String, Any>? = try {
        activity.contentResolver.openInputStream(uri)?.use { stream ->
            mapOf("name" to displayName(uri), "bytes" to stream.readBytes())
        }
    } catch (error: Exception) {
        null
    }

    private fun displayName(uri: Uri): String {
        val queried = try {
            activity.contentResolver
                .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { cursor ->
                    val column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (column >= 0 && cursor.moveToFirst()) cursor.getString(column) else null
                }
        } catch (error: Exception) {
            null
        }
        val name = queried ?: uri.lastPathSegment?.substringAfterLast('/')
        return when {
            name.isNullOrBlank() -> FALLBACK_NAME
            name.endsWith(".pdf", ignoreCase = true) -> name
            else -> "$name.pdf"
        }
    }

    /**
     * Drop yesterday's outgoing copies. Everything here has already been handed
     * to another app, and keeping it costs the user storage for nothing.
     */
    private fun sweep(directory: File) {
        val cutoff = System.currentTimeMillis() - SHARE_RETENTION_MS
        directory.listFiles()?.forEach { file ->
            if (file.lastModified() < cutoff) file.delete()
        }
    }

    private fun sanitize(fileName: String): String {
        val cleaned = fileName.replace(Regex("[^A-Za-z0-9._-]"), "_").trim('.', '_')
        return if (cleaned.isEmpty()) FALLBACK_NAME else cleaned.take(120)
    }

    override fun close() {
        channel.setMethodCallHandler(null)
        events.setStreamHandler(null)
        sink = null
        pending = null
        executor.shutdown()
    }

    private companion object {
        const val CHANNEL = "one_pdf/host_files"
        const val EVENT_CHANNEL = "one_pdf/host_files_events"
        const val METHOD_TAKE = "takeIncoming"
        const val METHOD_SHARE = "share"
        const val MIME_PDF = "application/pdf"
        const val SHARED_DIRECTORY = "shared"
        const val FALLBACK_NAME = "document.pdf"
        const val SHARE_RETENTION_MS = 24L * 60 * 60 * 1000

        /**
         * The document an intent is carrying, whichever way it was sent.
         *
         * `VIEW` puts it in the data uri and `SEND` in an extra; both arrive
         * here from the manifest's two filters, and neither is trusted to
         * actually be a PDF — the engine decides that when it tries to open it.
         */
        fun Intent.pdfUri(): Uri? = when (action) {
            Intent.ACTION_VIEW -> data
            Intent.ACTION_SEND ->
                IntentCompat.getParcelableExtra(this, Intent.EXTRA_STREAM, Uri::class.java)
            else -> null
        }
    }
}
