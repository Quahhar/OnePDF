/**
 * Text recognition on the GPU: ONNX Runtime's WebGPU build. Tried first on a
 * computer whose browser offers WebGPU; anything that goes wrong here is
 * retried on the CPU (`run.ts`).
 */

import * as ort from "onnxruntime-web/webgpu";
import glueUrl from "onnxruntime-web/ort-wasm-simd-threaded.asyncify.mjs?url";
import wasmUrl from "onnxruntime-web/ort-wasm-simd-threaded.asyncify.wasm?url";

import { startRecognitionWorker } from "./pipeline";

/** How long the browser may take to say whether it has a GPU to offer. */
const ADAPTER_PATIENCE_MS = 5000;

async function noGpu(): Promise<string | null> {
  const gpu = (navigator as Navigator & { gpu?: { requestAdapter(): Promise<unknown> } }).gpu;
  if (!gpu) return "this browser offers no WebGPU to a worker";
  const adapter = await Promise.race([
    gpu.requestAdapter().catch(() => null),
    new Promise<undefined>((settle) => setTimeout(() => settle(undefined), ADAPTER_PATIENCE_MS)),
  ]);
  if (adapter === undefined) return "the browser did not say whether it has a GPU";
  return adapter === null ? "the browser has no GPU adapter to offer" : null;
}

startRecognitionWorker({
  ort,
  backend: "webgpu",
  glueUrl: new URL(glueUrl, self.location.href).href,
  wasmUrl: new URL(wasmUrl, self.location.href).href,
  wasmBytes: __ORT_ASYNCIFY_WASM_BYTES__,
  unavailable: noGpu,
});
