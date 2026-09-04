import CryptoKit
import Flutter
import ImageIO
import PDFKit
import UIKit
import Vision

/// Native OCR for image-only pages authorized by the Rust PDF model.
/// Results use normalized top-left coordinates on the rendered, rotated page.
final class PdfOcrChannel {
  private let channel: FlutterMethodChannel
  private let queue = DispatchQueue(label: "com.tensoractivity.titan.pdf-ocr", qos: .userInitiated)
  private var running = false

  init(messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: Self.channelName, binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, result in
      self?.handle(call, result: result)
    }
  }

  deinit {
    channel.setMethodCallHandler(nil)
  }

  private func handle(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    guard call.method == Self.recognizeMethod else {
      result(FlutterMethodNotImplemented)
      return
    }
    guard !running else {
      result(FlutterError(code: "pdf_ocr_busy", message: "A PDF OCR request is already running", details: nil))
      return
    }

    let request: Request
    do {
      request = try Request(arguments: call.arguments)
    } catch {
      result(FlutterError(code: "pdf_ocr_request", message: error.localizedDescription, details: nil))
      return
    }

    running = true
    queue.async { [weak self] in
      guard let self else { return }
      do {
        let fingerprint = SHA256.hash(data: request.pdfData)
          .map { String(format: "%02x", $0) }
          .joined()
        guard fingerprint == request.expectedSourceFingerprint else {
          throw OcrError("PDF data does not match the source fingerprint planned by Rust")
        }
        let pages = try self.recognize(request)
        DispatchQueue.main.async {
          self.running = false
          result([
            "sourceFingerprint": fingerprint,
            "pages": pages,
          ])
        }
      } catch {
        DispatchQueue.main.async {
          self.running = false
          result(
            FlutterError(
              code: "pdf_ocr_failed",
              message: error.localizedDescription,
              details: String(describing: type(of: error))
            )
          )
        }
      }
    }
  }

  private func recognize(_ request: Request) throws -> [[String: Any]] {
    guard let document = PDFDocument(data: request.pdfData) else {
      throw OcrError("iOS could not render this PDF")
    }
    return try request.pages.map { plan in
      guard plan.pageIndex < document.pageCount, let page = document.page(at: plan.pageIndex) else {
        throw OcrError("PDF has \(document.pageCount) pages, not page \(plan.pageIndex + 1)")
      }
      guard Self.normalizedRotation(page.rotation) == plan.rotate else {
        throw OcrError("Rendered page \(plan.pageIndex + 1) does not match the planned rotation")
      }
      return try autoreleasepool {
        try recognize(page: page, plan: plan, request: request)
      }
    }
  }

  private func recognize(page: PDFPage, plan: PagePlan, request: Request) throws -> [String: Any] {
    let target = Self.renderSize(widthPoints: plan.widthPoints, heightPoints: plan.heightPoints, dpi: request.dpi)
    let image = page.thumbnail(of: target, for: .cropBox)
    guard let cgImage = image.cgImage, cgImage.width > 0, cgImage.height > 0 else {
      throw OcrError("iOS returned an empty image for page \(plan.pageIndex + 1)")
    }
    guard cgImage.width <= Int(Self.maxBitmapDimension),
          cgImage.height <= Int(Self.maxBitmapDimension),
          Double(cgImage.width) * Double(cgImage.height) <= Self.maxBitmapPixels else {
      throw OcrError("iOS rendered page \(plan.pageIndex + 1) above the native OCR bitmap limit")
    }
    try Self.validateAspect(
      plan: plan,
      imageWidth: cgImage.width,
      imageHeight: cgImage.height
    )

    var strongest: RecognitionCandidate?
    // Vision restricts which languages can share one request, especially with
    // Chinese. Isolated passes also stop one script model biasing another.
    for script in request.scripts {
      let result = try autoreleasepool {
        try Self.recognizeScript(script, in: cgImage)
      }
      guard let candidate = result else { continue }
      if let current = strongest {
        if candidate.score > current.score
          || (candidate.score == current.score
            && candidate.nonWhitespaceCount > current.nonWhitespaceCount) {
          strongest = candidate
        }
      } else {
        strongest = candidate
      }
    }
    guard let chosen = strongest else {
      throw OcrError("Apple Vision does not support the requested OCR languages on this device")
    }

    return [
      "pageIndex": plan.pageIndex,
      "imageWidth": cgImage.width,
      "imageHeight": cgImage.height,
      "engine": "apple-vision-recognize-text",
      "script": chosen.script,
      "blocks": chosen.blocks,
    ]
  }

  private static func recognizeScript(
    _ script: String,
    in image: CGImage
  ) throws -> RecognitionCandidate? {
    let recognition = VNRecognizeTextRequest()
    recognition.recognitionLevel = .accurate
    // Vision documents language correction as unsupported for Chinese.
    recognition.usesLanguageCorrection = script != "chinese"
    let supported = try VNRecognizeTextRequest.supportedRecognitionLanguages(
      for: .accurate,
      revision: recognition.revision
    )
    let usable = languages(for: [script]).filter { supported.contains($0) }
    guard !usable.isEmpty else { return nil }
    recognition.recognitionLanguages = usable
    if #available(iOS 16.0, *) {
      recognition.automaticallyDetectsLanguage = usable.count > 1
    }

    let handler = VNImageRequestHandler(cgImage: image, orientation: .up, options: [:])
    try handler.perform([recognition])
    let observations = (recognition.results ?? []).sorted { left, right in
      let vertical = left.boundingBox.maxY - right.boundingBox.maxY
      if abs(vertical) > 0.002 { return vertical > 0 }
      return left.boundingBox.minX < right.boundingBox.minX
    }
    guard observations.count <= maxBlocksPerPage else {
      throw OcrError("Apple Vision returned too many text regions for one PDF page")
    }

    var weightedConfidence = 0.0
    var confidenceWeight = 0
    var recognizedText = ""
    var textUtf16Count = 0
    var wordCount = 0
    let blocks: [[String: Any]] = try observations.compactMap { observation in
      guard let candidate = observation.topCandidates(1).first,
            let lineBounds = box(observation.boundingBox) else {
        return nil
      }
      let recognizedWords = words(candidate: candidate, fallback: observation)
      let addedText = candidate.string.utf16.count + recognizedWords.reduce(into: 0) { total, word in
        if let value = word["text"] as? String { total += value.utf16.count }
      }
      guard wordCount <= maxWordsPerPage - recognizedWords.count,
            textUtf16Count <= maxTextUtf16PerPage - addedText else {
        throw OcrError("Apple Vision returned too much text for one PDF page")
      }
      wordCount += recognizedWords.count
      textUtf16Count += addedText
      let nonWhitespace = candidate.string.unicodeScalars.reduce(into: 0) { count, scalar in
        if !CharacterSet.whitespacesAndNewlines.contains(scalar) { count += 1 }
      }
      let weight = max(1, nonWhitespace)
      weightedConfidence += Double(candidate.confidence) * Double(weight)
      confidenceWeight += weight
      recognizedText.append(candidate.string)

      let line: [String: Any] = [
        "text": candidate.string,
        "bounds": lineBounds,
        "confidence": Double(candidate.confidence),
        "rotationDegrees": rotation(of: observation),
        "words": recognizedWords,
      ]
      return ["bounds": lineBounds, "lines": [line]]
    }
    let nonWhitespaceCount = recognizedText.unicodeScalars.reduce(into: 0) { count, scalar in
      if !CharacterSet.whitespacesAndNewlines.contains(scalar) { count += 1 }
    }
    let confidence = confidenceWeight == 0
      ? 0.0
      : weightedConfidence / Double(confidenceWeight)
    return RecognitionCandidate(
      script: script,
      blocks: blocks,
      score: confidence + scriptSignal(for: script, in: recognizedText),
      nonWhitespaceCount: nonWhitespaceCount
    )
  }

  private static func words(
    candidate: VNRecognizedText,
    fallback: VNRecognizedTextObservation
  ) -> [[String: Any]] {
    var words: [[String: Any]] = []
    let full = candidate.string
    full.enumerateSubstrings(in: full.startIndex..<full.endIndex, options: [.byWords, .substringNotRequired]) {
      _, range, _, _ in
      guard let observation = wordObservation(candidate: candidate, range: range),
            let bounds = box(observation.boundingBox) else {
        return
      }
      let value = String(full[range])
      if value.isEmpty { return }
      words.append([
        "text": value,
        "bounds": bounds,
        "confidence": Double(candidate.confidence),
        "rotationDegrees": rotation(of: observation),
      ])
    }
    if words.isEmpty, let bounds = box(fallback.boundingBox), !candidate.string.isEmpty {
      words.append([
        "text": candidate.string,
        "bounds": bounds,
        "confidence": Double(candidate.confidence),
        "rotationDegrees": rotation(of: fallback),
      ])
    }
    return words
  }

  private static func wordObservation(
    candidate: VNRecognizedText,
    range: Range<String.Index>
  ) -> VNRectangleObservation? {
    do {
      return try candidate.boundingBox(for: range)
    } catch {
      return nil
    }
  }

  /// Vision is normalized bottom-left; Titan is normalized top-left.
  private static func box(_ rect: CGRect) -> [String: Double]? {
    guard rect.minX.isFinite, rect.minY.isFinite, rect.maxX.isFinite, rect.maxY.isFinite else {
      return nil
    }
    let left = max(0.0, min(1.0, Double(rect.minX)))
    let right = max(0.0, min(1.0, Double(rect.maxX)))
    let top = max(0.0, min(1.0, 1.0 - Double(rect.maxY)))
    let bottom = max(0.0, min(1.0, 1.0 - Double(rect.minY)))
    guard left < right, top < bottom else { return nil }
    return ["left": left, "top": top, "right": right, "bottom": bottom]
  }

  private static func rotation(of observation: VNRectangleObservation) -> Double {
    let dx = Double(observation.topRight.x - observation.topLeft.x)
    let dy = -Double(observation.topRight.y - observation.topLeft.y)
    let degrees = atan2(dy, dx) * 180.0 / .pi
    return degrees.isFinite ? degrees : 0.0
  }

  private static func renderSize(widthPoints: Double, heightPoints: Double, dpi: Int) -> CGSize {
    var width = max(1.0, widthPoints * Double(dpi) / pointsPerInch)
    var height = max(1.0, heightPoints * Double(dpi) / pointsPerInch)
    let dimensionScale = min(1.0, maxBitmapDimension / max(width, height))
    let pixelScale = min(1.0, sqrt(maxBitmapPixels / (width * height)))
    let scale = min(dimensionScale, pixelScale)
    width = max(1.0, floor(width * scale))
    height = max(1.0, floor(height * scale))
    return CGSize(width: CGFloat(width), height: CGFloat(height))
  }

  private static func validateAspect(plan: PagePlan, imageWidth: Int, imageHeight: Int) throws {
    let rendered = Double(imageWidth) / Double(imageHeight)
    let planned = plan.widthPoints / plan.heightPoints
    guard rendered.isFinite, planned.isFinite, abs(rendered / planned - 1.0) <= aspectTolerance else {
      throw OcrError("Rendered page \(plan.pageIndex + 1) does not match the planned crop or rotation")
    }
  }

  private static func normalizedRotation(_ rotation: Int) -> Int {
    let remainder = rotation % 360
    return remainder >= 0 ? remainder : remainder + 360
  }

  private static func languages(for scripts: [String]) -> [String] {
    var out: [String] = []
    for script in scripts {
      switch script {
      case "chinese":
        out.append(contentsOf: ["zh-Hans", "zh-Hant", "yue-Hans", "yue-Hant"])
      case "devanagari": out.append(contentsOf: ["hi-IN", "mr-IN", "ne-NP"])
      case "japanese": out.append("ja-JP")
      case "korean": out.append("ko-KR")
      case "latin":
        out.append(contentsOf: ["en-US", "fr-FR", "it-IT", "de-DE", "es-ES", "pt-BR"])
      default: break
      }
    }
    return deduplicated(out)
  }

  private static func deduplicated(_ values: [String]) -> [String] {
    var seen = Set<String>()
    return values.filter { seen.insert($0).inserted }
  }

  private static func scriptSignal(for script: String, in text: String) -> Double {
    let scalars = Array(text.unicodeScalars)
    guard !scalars.isEmpty else { return 0.0 }
    let matches = scalars.reduce(into: 0) { count, scalar in
      if matchesScript(script, scalar: scalar.value) { count += 1 }
    }
    return 0.1 * Double(matches) / Double(scalars.count)
  }

  private static func matchesScript(_ script: String, scalar: UInt32) -> Bool {
    switch script {
    case "chinese":
      return isHan(scalar)
    case "devanagari":
      return (0x0900...0x097F).contains(scalar)
        || (0xA8E0...0xA8FF).contains(scalar)
        || (0x11B00...0x11B5F).contains(scalar)
    case "japanese":
      return isHan(scalar)
        || (0x3040...0x309F).contains(scalar)
        || (0x30A0...0x30FF).contains(scalar)
        || (0x31F0...0x31FF).contains(scalar)
        || (0xFF66...0xFF9D).contains(scalar)
    case "korean":
      return (0x1100...0x11FF).contains(scalar)
        || (0x3130...0x318F).contains(scalar)
        || (0xA960...0xA97F).contains(scalar)
        || (0xAC00...0xD7AF).contains(scalar)
        || (0xD7B0...0xD7FF).contains(scalar)
    case "latin":
      return (0x0041...0x005A).contains(scalar)
        || (0x0061...0x007A).contains(scalar)
        || (0x00C0...0x024F).contains(scalar)
        || (0x1E00...0x1EFF).contains(scalar)
        || (0x2C60...0x2C7F).contains(scalar)
        || (0xA720...0xA7FF).contains(scalar)
        || (0xAB30...0xAB6F).contains(scalar)
    default:
      return false
    }
  }

  private static func isHan(_ scalar: UInt32) -> Bool {
    (0x3400...0x4DBF).contains(scalar)
      || (0x4E00...0x9FFF).contains(scalar)
      || (0xF900...0xFAFF).contains(scalar)
      || (0x20000...0x3134F).contains(scalar)
  }

  private struct RecognitionCandidate {
    let script: String
    let blocks: [[String: Any]]
    let score: Double
    let nonWhitespaceCount: Int
  }

  private struct PagePlan {
    let pageIndex: Int
    let widthPoints: Double
    let heightPoints: Double
    let rotate: Int
  }

  private struct Request {
    let pdfData: Data
    let expectedSourceFingerprint: String
    let pages: [PagePlan]
    let dpi: Int
    let scripts: [String]

    init(arguments: Any?) throws {
      guard let map = arguments as? [String: Any] else {
        throw OcrError("OCR arguments are missing")
      }
      if let typed = map["pdfBytes"] as? FlutterStandardTypedData {
        pdfData = typed.data
      } else if let data = map["pdfBytes"] as? Data {
        pdfData = data
      } else {
        throw OcrError("pdfBytes must be binary PDF data")
      }
      guard !pdfData.isEmpty, pdfData.count <= PdfOcrChannel.maxPdfBytes else {
        throw OcrError("PDF data is empty or exceeds the native OCR limit")
      }
      guard let fingerprint = map["expectedSourceFingerprint"] as? String,
            fingerprint.utf8.count == 64,
            fingerprint.utf8.allSatisfy({ byte in
              (48...57).contains(byte) || (97...102).contains(byte)
            }) else {
        throw OcrError("expectedSourceFingerprint must be a lowercase SHA-256 digest")
      }
      expectedSourceFingerprint = fingerprint
      guard let rawPages = map["pages"] as? [[String: Any]],
            !rawPages.isEmpty,
            rawPages.count <= PdfOcrChannel.maxPagesPerRequest else {
        throw OcrError("OCR page batch is empty or too large")
      }
      var seen = Set<Int>()
      pages = try rawPages.map { raw in
        guard let index = (raw["pageIndex"] as? NSNumber)?.intValue,
              let width = (raw["widthPoints"] as? NSNumber)?.doubleValue,
              let height = (raw["heightPoints"] as? NSNumber)?.doubleValue,
              let rotate = (raw["rotate"] as? NSNumber)?.intValue,
              index >= 0,
              seen.insert(index).inserted,
              width.isFinite,
              height.isFinite,
              (PdfOcrChannel.minPagePoints...PdfOcrChannel.maxPagePoints).contains(width),
              (PdfOcrChannel.minPagePoints...PdfOcrChannel.maxPagePoints).contains(height),
              rotate % 90 == 0 else {
          throw OcrError("Page plan has an invalid index, size, or rotation")
        }
        return PagePlan(
          pageIndex: index,
          widthPoints: width,
          heightPoints: height,
          rotate: PdfOcrChannel.normalizedRotation(rotate)
        )
      }
      dpi = (map["dpi"] as? NSNumber)?.intValue ?? PdfOcrChannel.defaultDpi
      guard (PdfOcrChannel.minDpi...PdfOcrChannel.maxDpi).contains(dpi) else {
        throw OcrError(
          "dpi must be between \(PdfOcrChannel.minDpi) and \(PdfOcrChannel.maxDpi)"
        )
      }
      let requested = (map["scripts"] as? [String]) ?? []
      let allowed = Set(["latin", "chinese", "devanagari", "japanese", "korean"])
      guard requested.allSatisfy(allowed.contains) else {
        throw OcrError("OCR script list contains an unsupported value")
      }
      scripts = requested.isEmpty
        ? Array(allowed).sorted()
        : PdfOcrChannel.deduplicated(requested)
    }
  }

  private struct OcrError: LocalizedError {
    let message: String
    init(_ message: String) { self.message = message }
    var errorDescription: String? { message }
  }

  private static let channelName = "com.tensoractivity.titan/pdf_ocr"
  private static let recognizeMethod = "recognizePdfPages"
  private static let pointsPerInch = 72.0
  private static let defaultDpi = 216
  private static let minDpi = 96
  private static let maxDpi = 360
  private static let minPagePoints = 1.0
  private static let maxPagePoints = 200_000.0
  private static let maxBitmapDimension = 4096.0
  private static let maxBitmapPixels = 16_000_000.0
  private static let maxPdfBytes = 512 * 1024 * 1024
  private static let maxPagesPerRequest = 32
  private static let maxBlocksPerPage = 20_000
  private static let maxWordsPerPage = 500_000
  private static let maxTextUtf16PerPage = 8_000_000
  private static let aspectTolerance = 0.025
}
