/**
 * Text recognition on the CPU: ONNX Runtime's WebAssembly build, threaded
 * where the page is cross-origin isolated. Every browser runs it.
 */

import * as ort from "onnxruntime-web/wasm";
import glueUrl from "onnxruntime-web/ort-wasm-simd-threaded.mjs?url";
import wasmUrl from "onnxruntime-web/ort-wasm-simd-threaded.wasm?url";

import { startRecognitionWorker } from "./pipeline";

startRecognitionWorker({
  ort,
  backend: "wasm",
  glueUrl: new URL(glueUrl, self.location.href).href,
  wasmUrl: new URL(wasmUrl, self.location.href).href,
  wasmBytes: __ORT_WASM_BYTES__,
});
