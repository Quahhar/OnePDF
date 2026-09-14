import 'package:flutter/services.dart';

import 'rust/api/document.dart' show fullText;
import 'rust/api/pdf_canvas.dart';

/// Script models available on Android. Apple Vision accepts the same hints and
/// performs automatic language detection within them.
enum PdfOcrScript {
  latin('latin'),
  chinese('chinese'),
  devanagari('devanagari'),
  japanese('japanese'),
  korean('korean');

  const PdfOcrScript(this.wireName);
  final String wireName;
}

class PdfOcrRunResult {
  const PdfOcrRunResult({
    required this.pagesPlanned,
    required this.pagesApplied,
    required this.wordsAdded,
    required this.remainingPages,
    required this.text,
  });

  final int pagesPlanned;
  final int pagesApplied;
  final int wordsAdded;
  final int remainingPages;
  final String text;

  bool get usedNativeEngine => pagesPlanned != 0;
}

class PdfOcrException implements Exception {
  const PdfOcrException(this.message);
  final String message;

  @override
  String toString() => 'PDF OCR failed: $message';
}

/// Coordinates native rendering and recognition, while Rust remains the
/// authority for routing, validation and document mutation.
class PdfOcrCoordinator {
  PdfOcrCoordinator({MethodChannel? channel})
    : _channel = channel ?? const MethodChannel(channelName);

  static const channelName = 'com.tensoractivity.titan/pdf_ocr';
  static const _method = 'recognizePdfPages';
  static const _maximumBatch = 32;

  final MethodChannel _channel;

  /// Recognise every page the engine planned.
  ///
  /// [scripts] defaults to Latin alone. The native side runs one complete
  /// recognition pass per script per page and keeps the best, so each script
  /// added multiplies the work; a caller that expects another script says so.
  Future<PdfOcrRunResult> recognizeScannedPages({
    required int documentId,
    required Uint8List pdfBytes,
    int dpi = 216,
    Set<PdfOcrScript> scripts = const {PdfOcrScript.latin},
  }) async {
    if (dpi < 96 || dpi > 360) {
      throw const PdfOcrException('dpi must be between 96 and 360');
    }
    if (pdfBytes.isEmpty) {
      throw const PdfOcrException('PDF data is empty');
    }
    if (scripts.isEmpty) {
      throw const PdfOcrException('at least one OCR script is required');
    }

    final plan = pdfOcrPlan(id: documentId);
    if (plan.pages.isEmpty) {
      return PdfOcrRunResult(
        pagesPlanned: 0,
        pagesApplied: 0,
        wordsAdded: 0,
        remainingPages: 0,
        text: fullText(id: documentId),
      );
    }

    var pagesApplied = 0;
    var wordsAdded = 0;
    var remainingPages = plan.pages.length;
    var text = fullText(id: documentId);

    for (var start = 0; start < plan.pages.length; start += _maximumBatch) {
      final proposedEnd = start + _maximumBatch;
      final end = proposedEnd < plan.pages.length
          ? proposedEnd
          : plan.pages.length;
      final batch = plan.pages.sublist(start, end);
      final dynamic response;
      try {
        response = await _channel.invokeMethod<Object?>(_method, {
          'pdfBytes': pdfBytes,
          'expectedSourceFingerprint': plan.sourceFingerprint,
          'pages': batch
              .map(
                (page) => <String, Object>{
                  'pageIndex': page.pageIndex,
                  'widthPoints': page.widthPoints,
                  'heightPoints': page.heightPoints,
                  'rotate': page.rotate,
                },
              )
              .toList(growable: false),
          'dpi': dpi,
          'scripts': scripts
              .map((script) => script.wireName)
              .toList(growable: false),
        });
      } on PlatformException catch (error) {
        throw PdfOcrException(error.message ?? error.code);
      } on MissingPluginException {
        throw const PdfOcrException(
          'no on-device OCR engine is available on this platform',
        );
      }

      final responseMap = _map(response, 'response');
      final fingerprint = _string(
        responseMap['sourceFingerprint'],
        'source fingerprint',
      );
      if (fingerprint != plan.sourceFingerprint) {
        throw const PdfOcrException(
          'native OCR rendered different PDF bytes than Rust planned',
        );
      }
      final parsed = _parsePages(responseMap['pages']);
      final expected = batch.map((page) => page.pageIndex).toSet();
      final received = parsed.map((page) => page.pageIndex).toSet();
      if (parsed.length != batch.length ||
          received.length != parsed.length ||
          !_sameSet(expected, received)) {
        throw const PdfOcrException(
          'native OCR returned a different page batch than Rust planned',
        );
      }

      final outcome = await applyPdfOcr(
        id: documentId,
        expectedRevision: plan.documentRevision,
        expectedFingerprint: plan.sourceFingerprint,
        results: parsed,
      );
      pagesApplied += outcome.pagesApplied;
      wordsAdded += outcome.wordsAdded;
      remainingPages = outcome.remainingPages;
      text = outcome.text;
    }

    return PdfOcrRunResult(
      pagesPlanned: plan.pages.length,
      pagesApplied: pagesApplied,
      wordsAdded: wordsAdded,
      remainingPages: remainingPages,
      text: text,
    );
  }

  static List<TitanPdfOcrPageResult> _parsePages(Object? value) {
    if (value is! List) {
      throw const PdfOcrException('native OCR response is not a page list');
    }
    return value
        .map((page) {
          final map = _map(page, 'page');
          return TitanPdfOcrPageResult(
            pageIndex: _integer(map['pageIndex'], 'pageIndex'),
            imageWidth: _positiveInteger(map['imageWidth'], 'imageWidth'),
            imageHeight: _positiveInteger(map['imageHeight'], 'imageHeight'),
            engine: _string(map['engine'], 'engine'),
            script: _optionalString(map['script'], 'script'),
            blocks: _list(map['blocks'], 'blocks')
                .map((block) {
                  final blockMap = _map(block, 'block');
                  return TitanPdfOcrBlock(
                    bounds: _box(blockMap['bounds']),
                    lines: _list(blockMap['lines'], 'lines')
                        .map((line) {
                          final lineMap = _map(line, 'line');
                          return TitanPdfOcrLine(
                            text: _string(lineMap['text'], 'line text'),
                            bounds: _box(lineMap['bounds']),
                            confidence: _optionalDouble(
                              lineMap['confidence'],
                              'line confidence',
                            ),
                            language: _optionalString(
                              lineMap['language'],
                              'line language',
                            ),
                            rotationDegrees: _optionalDouble(
                              lineMap['rotationDegrees'],
                              'line rotation',
                            ),
                            words: _list(lineMap['words'], 'words')
                                .map((word) {
                                  final wordMap = _map(word, 'word');
                                  return TitanPdfOcrWord(
                                    text: _string(wordMap['text'], 'word text'),
                                    bounds: _box(wordMap['bounds']),
                                    confidence: _optionalDouble(
                                      wordMap['confidence'],
                                      'word confidence',
                                    ),
                                    language: _optionalString(
                                      wordMap['language'],
                                      'word language',
                                    ),
                                    rotationDegrees: _optionalDouble(
                                      wordMap['rotationDegrees'],
                                      'word rotation',
                                    ),
                                  );
                                })
                                .toList(growable: false),
                          );
                        })
                        .toList(growable: false),
                  );
                })
                .toList(growable: false),
          );
        })
        .toList(growable: false);
  }

  static TitanPdfOcrBox _box(Object? value) {
    final map = _map(value, 'bounds');
    return TitanPdfOcrBox(
      left: _double(map['left'], 'left'),
      top: _double(map['top'], 'top'),
      right: _double(map['right'], 'right'),
      bottom: _double(map['bottom'], 'bottom'),
    );
  }

  static Map<Object?, Object?> _map(Object? value, String name) {
    if (value is! Map) {
      throw PdfOcrException('native OCR $name is not a map');
    }
    return value.cast<Object?, Object?>();
  }

  static List<Object?> _list(Object? value, String name) {
    if (value is! List) {
      throw PdfOcrException('native OCR $name is not a list');
    }
    return value.cast<Object?>();
  }

  static String _string(Object? value, String name) {
    if (value is! String) {
      throw PdfOcrException('native OCR $name is not text');
    }
    return value;
  }

  static String? _optionalString(Object? value, String name) {
    if (value == null) return null;
    return _string(value, name);
  }

  static int _integer(Object? value, String name) {
    if (value is! int || value < 0) {
      throw PdfOcrException('native OCR $name is not a non-negative integer');
    }
    return value;
  }

  static int _positiveInteger(Object? value, String name) {
    final parsed = _integer(value, name);
    if (parsed == 0) {
      throw PdfOcrException('native OCR $name must be positive');
    }
    return parsed;
  }

  static double _double(Object? value, String name) {
    if (value is! num || !value.isFinite) {
      throw PdfOcrException('native OCR $name is not a finite number');
    }
    return value.toDouble();
  }

  static double? _optionalDouble(Object? value, String name) {
    if (value == null) return null;
    return _double(value, name);
  }

  static bool _sameSet(Set<int> left, Set<int> right) =>
      left.length == right.length && left.containsAll(right);
}
