package com.quahhar.one_pdf_editor

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.graphics.pdf.PdfRenderer
import android.os.Handler
import android.os.Looper
import android.os.ParcelFileDescriptor
import android.util.Log
import com.google.android.gms.tasks.Tasks
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.text.Text
import com.google.mlkit.vision.text.TextRecognition
import com.google.mlkit.vision.text.TextRecognizer
import com.google.mlkit.vision.text.chinese.ChineseTextRecognizerOptions
import com.google.mlkit.vision.text.devanagari.DevanagariTextRecognizerOptions
import com.google.mlkit.vision.text.japanese.JapaneseTextRecognizerOptions
import com.google.mlkit.vision.text.korean.KoreanTextRecognizerOptions
import com.google.mlkit.vision.text.latin.TextRecognizerOptions
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileOutputStream
import java.security.MessageDigest
import java.util.Locale
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Renders only pages authorized by Rust and returns normalized top-left boxes.
 * The channel owns no document state; Rust validates every result again before
 * it enters the fixed-layout model.
 */
class PdfOcrChannel(
    private val context: Context,
    messenger: BinaryMessenger,
) : MethodChannel.MethodCallHandler, AutoCloseable {
    private val channel = MethodChannel(messenger, CHANNEL)
    private val executor = Executors.newSingleThreadExecutor()
    private val mainHandler = Handler(Looper.getMainLooper())
    private val running = AtomicBoolean(false)

    /**
     * One recognizer per script, reused across pages and requests. Creating and
     * closing one per page made every page pay the model's start-up cost again.
     * Touched only on [executor].
     */
    private val recognizers = HashMap<Script, TextRecognizer>()

    init {
        channel.setMethodCallHandler(this)
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        if (call.method != METHOD_RECOGNIZE) {
            result.notImplemented()
            return
        }
        if (!running.compareAndSet(false, true)) {
            result.error("pdf_ocr_busy", "A PDF OCR request is already running", null)
            return
        }

        val request = try {
            Request.parse(call.arguments)
        } catch (error: RequestError) {
            running.set(false)
            result.error("pdf_ocr_request", error.message, null)
            return
        }

        executor.execute {
            try {
                val fingerprint = MessageDigest.getInstance("SHA-256")
                    .digest(request.pdfBytes)
                    .joinToString("") { byte -> "%02x".format(Locale.ROOT, byte.toInt() and 0xff) }
                if (fingerprint != request.expectedSourceFingerprint) {
                    throw RequestError("PDF data does not match the source fingerprint planned by Rust")
                }
                val pages = recognize(request)
                complete {
                    result.success(
                        mapOf(
                            "sourceFingerprint" to fingerprint,
                            "pages" to pages,
                        ),
                    )
                }
            } catch (error: Throwable) {
                // Only the message crosses the channel. The trace goes to
                // logcat, or a failure on a user's phone cannot be placed.
                Log.e(LOG_TAG, "PDF OCR failed", error)
                val message = error.message?.takeIf { it.isNotBlank() }
                    ?: "Native PDF OCR failed"
                complete { result.error("pdf_ocr_failed", message, error.javaClass.simpleName) }
            }
        }
    }

    override fun close() {
        channel.setMethodCallHandler(null)
        // On the executor, after any recognition still running: closing a
        // recognizer another thread is using would fail that request mid-page.
        executor.execute {
            recognizers.values.forEach { it.close() }
            recognizers.clear()
        }
        executor.shutdown()
    }

    private fun complete(callback: () -> Unit) {
        mainHandler.post {
            running.set(false)
            callback()
        }
    }

    private fun recognize(request: Request): List<Map<String, Any?>> {
        val temporary = File.createTempFile("titan-pdf-ocr-", ".pdf", context.cacheDir)
        try {
            FileOutputStream(temporary).use { output -> output.write(request.pdfBytes) }
            ParcelFileDescriptor.open(
                temporary,
                ParcelFileDescriptor.MODE_READ_ONLY,
            ).use { descriptor ->
                PdfRenderer(descriptor).use { renderer ->
                    return request.pages.map { page ->
                        if (page.pageIndex >= renderer.pageCount) {
                            throw RequestError(
                                "PDF has ${renderer.pageCount} pages, not page ${page.pageIndex + 1}",
                            )
                        }
                        recognizePage(renderer, page, request)
                    }
                }
            }
        } finally {
            temporary.delete()
        }
    }

    private fun recognizePage(
        renderer: PdfRenderer,
        plan: PagePlan,
        request: Request,
    ): Map<String, Any?> {
        renderer.openPage(plan.pageIndex).use { page ->
            val size = renderSize(page.width, page.height, request.dpi)
            validatePlannedAspect(plan, size.width, size.height)
            val bitmap = Bitmap.createBitmap(size.width, size.height, Bitmap.Config.ARGB_8888)
            try {
                Canvas(bitmap).drawColor(Color.WHITE)
                page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                val image = InputImage.fromBitmap(bitmap, 0)
                val candidates = request.scripts.map { script ->
                    recognizeScript(script, image, bitmap.width, bitmap.height)
                }
                val chosen = candidates.maxWithOrNull(
                    compareBy<RecognitionCandidate> { it.score }
                        .thenBy { it.nonWhitespaceCount },
                ) ?: RecognitionCandidate(Script.LATIN, emptyList(), 0.0, 0)

                return mapOf(
                    "pageIndex" to plan.pageIndex,
                    "imageWidth" to bitmap.width,
                    "imageHeight" to bitmap.height,
                    "engine" to "ml-kit-text-recognition-v2",
                    "script" to chosen.script.wireName,
                    "blocks" to chosen.blocks,
                )
            } finally {
                bitmap.recycle()
            }
        }
    }

    private fun recognizeScript(
        script: Script,
        image: InputImage,
        width: Int,
        height: Int,
    ): RecognitionCandidate {
        val recognizer = recognizers.getOrPut(script) { script.recognizer() }
        val text = Tasks.await(recognizer.process(image))
        val blocks = text.textBlocks.mapNotNull { block ->
            blockMap(block, width, height)
        }
        val characters = text.text.count { !it.isWhitespace() }
        val confidence = weightedConfidence(text)
        val scriptSignal = scriptSignal(script, text.text)
        return RecognitionCandidate(
            script = script,
            blocks = blocks,
            score = confidence + scriptSignal,
            nonWhitespaceCount = characters,
        )
    }

    private fun blockMap(
        block: Text.TextBlock,
        width: Int,
        height: Int,
    ): Map<String, Any?>? {
        val lines = block.lines.mapNotNull { line -> lineMap(line, width, height) }
        if (lines.isEmpty()) return null
        val box = normalizedBox(block.boundingBox, width, height)
            ?: unionBoxes(lines.mapNotNull { it["bounds"] as? Map<*, *> })
            ?: return null
        return mapOf("bounds" to box, "lines" to lines)
    }

    private fun lineMap(
        line: Text.Line,
        width: Int,
        height: Int,
    ): Map<String, Any?>? {
        val words = line.elements.mapNotNull { element ->
            val box = normalizedBox(element.boundingBox, width, height) ?: return@mapNotNull null
            mapOf(
                "text" to element.text,
                "bounds" to box,
                "confidence" to confidence(element.confidence),
                "language" to language(element.recognizedLanguage),
                "rotationDegrees" to element.angle.toDouble(),
            )
        }
        val box = normalizedBox(line.boundingBox, width, height)
            ?: unionBoxes(words.mapNotNull { it["bounds"] as? Map<*, *> })
            ?: return null
        return mapOf(
            "text" to line.text,
            "bounds" to box,
            "confidence" to confidence(line.confidence),
            "language" to language(line.recognizedLanguage),
            "rotationDegrees" to line.angle.toDouble(),
            "words" to words,
        )
    }

    private fun normalizedBox(rect: Rect?, width: Int, height: Int): Map<String, Double>? {
        if (rect == null || width <= 0 || height <= 0) return null
        val left = rect.left.coerceIn(0, width - 1)
        val top = rect.top.coerceIn(0, height - 1)
        val right = rect.right.coerceIn(left + 1, width)
        val bottom = rect.bottom.coerceIn(top + 1, height)
        return mapOf(
            "left" to left.toDouble() / width,
            "top" to top.toDouble() / height,
            "right" to right.toDouble() / width,
            "bottom" to bottom.toDouble() / height,
        )
    }

    private fun unionBoxes(boxes: List<Map<*, *>>): Map<String, Double>? {
        if (boxes.isEmpty()) return null
        fun value(box: Map<*, *>, key: String): Double? = (box[key] as? Number)?.toDouble()
        val left = boxes.mapNotNull { value(it, "left") }.minOrNull() ?: return null
        val top = boxes.mapNotNull { value(it, "top") }.minOrNull() ?: return null
        val right = boxes.mapNotNull { value(it, "right") }.maxOrNull() ?: return null
        val bottom = boxes.mapNotNull { value(it, "bottom") }.maxOrNull() ?: return null
        return mapOf("left" to left, "top" to top, "right" to right, "bottom" to bottom)
    }

    private fun confidence(value: Float): Double? =
        value.takeIf { it.isFinite() && it in 0.0f..1.0f }?.toDouble()

    private fun language(value: String): String? = value.takeIf { it.isNotBlank() }

    private fun weightedConfidence(text: Text): Double {
        var weighted = 0.0
        var weight = 0
        for (block in text.textBlocks) {
            for (line in block.lines) {
                val length = max(1, line.text.count { !it.isWhitespace() })
                val score = confidence(line.confidence) ?: continue
                weighted += score * length
                weight += length
            }
        }
        return if (weight == 0) 0.0 else weighted / weight
    }

    private fun scriptSignal(script: Script, value: String): Double {
        val codePoints = value.codePoints().toArray()
        if (codePoints.isEmpty()) return 0.0
        val matches = codePoints.count { codePoint -> script.matches(codePoint) }
        return 0.1 * matches.toDouble() / codePoints.size
    }

    private fun renderSize(widthPoints: Int, heightPoints: Int, dpi: Int): PixelSize {
        if (widthPoints <= 0 || heightPoints <= 0) {
            throw RequestError("PDF renderer reported an empty page")
        }
        val scale = dpi.toDouble() / POINTS_PER_INCH
        var width = max(1, (widthPoints * scale).roundToInt())
        var height = max(1, (heightPoints * scale).roundToInt())
        val dimensionScale = min(1.0, MAX_BITMAP_DIMENSION.toDouble() / max(width, height))
        val pixelScale = min(1.0, kotlin.math.sqrt(MAX_BITMAP_PIXELS.toDouble() / (width.toLong() * height)))
        val limit = min(dimensionScale, pixelScale)
        width = max(1, (width * limit).roundToInt())
        height = max(1, (height * limit).roundToInt())
        return PixelSize(width, height)
    }

    private fun validatePlannedAspect(plan: PagePlan, width: Int, height: Int) {
        val rendered = width.toDouble() / height
        val planned = plan.widthPoints / plan.heightPoints
        if (!rendered.isFinite() || !planned.isFinite() || abs(rendered / planned - 1.0) > ASPECT_TOLERANCE) {
            throw RequestError(
                "Rendered page ${plan.pageIndex + 1} does not match the planned crop or rotation",
            )
        }
    }

    private data class PixelSize(val width: Int, val height: Int)

    private data class RecognitionCandidate(
        val script: Script,
        val blocks: List<Map<String, Any?>>,
        val score: Double,
        val nonWhitespaceCount: Int,
    )

    private data class PagePlan(
        val pageIndex: Int,
        val widthPoints: Double,
        val heightPoints: Double,
    )

    private data class Request(
        val pdfBytes: ByteArray,
        val expectedSourceFingerprint: String,
        val pages: List<PagePlan>,
        val dpi: Int,
        val scripts: List<Script>,
    ) {
        companion object {
            fun parse(arguments: Any?): Request {
                val map = arguments as? Map<*, *> ?: throw RequestError("OCR arguments are missing")
                val bytes = map["pdfBytes"] as? ByteArray
                    ?: throw RequestError("pdfBytes must be binary PDF data")
                if (bytes.isEmpty() || bytes.size > MAX_PDF_BYTES) {
                    throw RequestError("PDF data is empty or exceeds the native OCR limit")
                }
                val expectedSourceFingerprint = map["expectedSourceFingerprint"] as? String
                    ?: throw RequestError("expectedSourceFingerprint is missing")
                if (!SOURCE_FINGERPRINT.matches(expectedSourceFingerprint)) {
                    throw RequestError("expectedSourceFingerprint must be a lowercase SHA-256 digest")
                }
                val rawPages = map["pages"] as? List<*>
                    ?: throw RequestError("pages must be a list")
                if (rawPages.isEmpty() || rawPages.size > MAX_PAGES_PER_REQUEST) {
                    throw RequestError("OCR page batch is empty or too large")
                }
                val seen = mutableSetOf<Int>()
                val pages = rawPages.map { raw ->
                    val page = raw as? Map<*, *> ?: throw RequestError("page plan is malformed")
                    val index = (page["pageIndex"] as? Number)?.toInt()
                        ?: throw RequestError("pageIndex is missing")
                    val width = (page["widthPoints"] as? Number)?.toDouble()
                        ?: throw RequestError("widthPoints is missing")
                    val height = (page["heightPoints"] as? Number)?.toDouble()
                        ?: throw RequestError("heightPoints is missing")
                    if (index < 0 || !seen.add(index) || !width.isFinite() || !height.isFinite() || width <= 0 || height <= 0) {
                        throw RequestError("page plan has an invalid index or size")
                    }
                    PagePlan(index, width, height)
                }
                val dpi = (map["dpi"] as? Number)?.toInt() ?: DEFAULT_DPI
                if (dpi !in MIN_DPI..MAX_DPI) {
                    throw RequestError("dpi must be between $MIN_DPI and $MAX_DPI")
                }
                val rawScripts = map["scripts"] as? List<*>
                val scripts = if (rawScripts.isNullOrEmpty()) {
                    Script.entries
                } else {
                    rawScripts.map { raw ->
                        Script.fromWire(raw as? String ?: throw RequestError("script name is invalid"))
                    }.distinct()
                }
                return Request(bytes, expectedSourceFingerprint, pages, dpi, scripts)
            }
        }
    }

    private enum class Script(val wireName: String) {
        LATIN("latin"),
        CHINESE("chinese"),
        DEVANAGARI("devanagari"),
        JAPANESE("japanese"),
        KOREAN("korean");

        fun recognizer(): TextRecognizer = when (this) {
            LATIN -> TextRecognition.getClient(TextRecognizerOptions.DEFAULT_OPTIONS)
            CHINESE -> TextRecognition.getClient(ChineseTextRecognizerOptions.Builder().build())
            DEVANAGARI -> TextRecognition.getClient(DevanagariTextRecognizerOptions.Builder().build())
            JAPANESE -> TextRecognition.getClient(JapaneseTextRecognizerOptions.Builder().build())
            KOREAN -> TextRecognition.getClient(KoreanTextRecognizerOptions.Builder().build())
        }

        fun matches(codePoint: Int): Boolean = when (this) {
            LATIN -> codePoint in 0x0041..0x005A ||
                codePoint in 0x0061..0x007A ||
                codePoint in 0x00C0..0x024F ||
                codePoint in 0x1E00..0x1EFF ||
                codePoint in 0x2C60..0x2C7F ||
                codePoint in 0xA720..0xA7FF ||
                codePoint in 0xAB30..0xAB6F
            CHINESE -> isHan(codePoint)
            DEVANAGARI -> codePoint in 0x0900..0x097F ||
                codePoint in 0xA8E0..0xA8FF ||
                codePoint in 0x11B00..0x11B5F
            JAPANESE -> isHan(codePoint) ||
                codePoint in 0x3040..0x309F ||
                codePoint in 0x30A0..0x30FF ||
                codePoint in 0x31F0..0x31FF ||
                codePoint in 0xFF66..0xFF9D
            KOREAN -> codePoint in 0x1100..0x11FF ||
                codePoint in 0x3130..0x318F ||
                codePoint in 0xA960..0xA97F ||
                codePoint in 0xAC00..0xD7AF ||
                codePoint in 0xD7B0..0xD7FF
        }

        companion object {
            private fun isHan(codePoint: Int): Boolean =
                codePoint in 0x3400..0x4DBF ||
                    codePoint in 0x4E00..0x9FFF ||
                    codePoint in 0xF900..0xFAFF ||
                    codePoint in 0x20000..0x3134F

            fun fromWire(value: String): Script = entries.firstOrNull {
                it.wireName == value.lowercase(Locale.ROOT)
            } ?: throw RequestError("Unsupported OCR script: $value")
        }
    }

    private class RequestError(message: String) : IllegalArgumentException(message)

    companion object {
        const val CHANNEL = "com.tensoractivity.titan/pdf_ocr"
        const val METHOD_RECOGNIZE = "recognizePdfPages"
        private const val LOG_TAG = "PdfOcr"
        private const val POINTS_PER_INCH = 72.0
        private const val DEFAULT_DPI = 216
        private const val MIN_DPI = 96
        private const val MAX_DPI = 360
        private const val MAX_BITMAP_DIMENSION = 4096
        private const val MAX_BITMAP_PIXELS = 16_000_000
        private const val MAX_PDF_BYTES = 512 * 1024 * 1024
        private const val MAX_PAGES_PER_REQUEST = 32
        private const val ASPECT_TOLERANCE = 0.025
        private val SOURCE_FINGERPRINT = Regex("[0-9a-f]{64}")
    }
}
