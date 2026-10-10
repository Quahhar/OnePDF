import { createHash } from "node:crypto";
import { readdirSync, readFileSync, statSync } from "node:fs";

import react from "@vitejs/plugin-react";
import { defaultClientConditions, type Plugin } from "vite";
import { defineConfig } from "vitest/config";

/**
 * Cross-origin isolation: without it a page gets no SharedArrayBuffer, and
 * ONNX Runtime runs recognition on a single thread. Everything the app loads
 * is served from its own origin, which is what `require-corp` asks for.
 * Production hosting must send the same two headers.
 */
const isolation = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
};

/**
 * The IPv4 loopback, explicitly. Left to itself Vite binds `localhost` to
 * whichever address the machine lists first — `::1` on this Windows machine —
 * and then http://127.0.0.1:5173 is refused outright. Bound to 127.0.0.1 both
 * work: browsers fall back to IPv4 for `localhost`. Still this machine only.
 */
const host = "127.0.0.1";

/**
 * Where the site is served from. `/` on its own host; a folder when it is
 * published inside another site: `ONEPDF_BASE=/onepdf/ npm run build`.
 */
const base = process.env.ONEPDF_BASE ?? "/";

const publicDir = new URL("./public/", import.meta.url);

/**
 * ONNX Runtime's WebAssembly, decoded, in bytes: counted into recognition's
 * loading percentage (src/ocr/pipeline.ts).
 */
const ortDist = new URL("./node_modules/onnxruntime-web/dist/", import.meta.url);
const ortWasmBytes = (name: string) => statSync(new URL(name, ortDist)).size;

/**
 * Where a build's files go. ONNX Runtime's glue is a module, published as
 * `.js`: nginx's types know no `.mjs`, and a module served as anything but
 * JavaScript does not load.
 */
const output = {
  assetFileNames: (asset: { names: string[] }) =>
    asset.names.some((name) => name.endsWith(".mjs")) ? "assets/[name]-[hash].js" : "assets/[name]-[hash][extname]",
};

/** A short name for some contents: changes when they do. */
const digest = (parts: (string | Buffer)[]): string => {
  const hash = createHash("sha256");
  for (const part of parts) hash.update(part);
  return hash.digest("hex").slice(0, 12);
};

/**
 * The service worker, sw/sw.js, written into the build as sw.js with what it
 * is to keep: the app's shell, kept when it installs; every asset, so it can
 * let go of those no build uses; and versions that change when the files do.
 * The WebAssembly is left out of the shell: it is kept when the engine first
 * fetches it, so a first visit downloads it once, not twice.
 */
function serviceWorker(): Plugin {
  return {
    name: "onepdf-service-worker",
    apply: "build",
    enforce: "post",
    generateBundle(_options, bundle) {
      const assets = Object.keys(bundle)
        .filter((name) => name.startsWith("assets/"))
        .sort();
      const topFiles = readdirSync(publicDir)
        .filter((name) => statSync(new URL(name, publicDir)).isFile())
        .sort();
      const shell = ["", ...topFiles, "fonts/manifest.json", ...assets.filter((name) => !name.endsWith(".wasm"))];
      const version = digest([...assets, ...topFiles.map((name) => readFileSync(new URL(name, publicDir)))]);
      const modelsDir = new URL("models/", publicDir);
      const models = digest(
        readdirSync(modelsDir, { recursive: true, encoding: "utf8" })
          .sort()
          .map((name) => `${name}:${statSync(new URL(name, modelsDir)).size}`),
      );
      const build = JSON.stringify({ version, shell, assets, models });
      this.emitFile({
        type: "asset",
        fileName: "sw.js",
        source: `self.__BUILD__ = ${build};\n\n${readFileSync(new URL("./sw/sw.js", import.meta.url), "utf8")}`,
      });
    },
  };
}

export default defineConfig({
  base,
  // ONEPDF_ORIGIN, where the site is published, reaches the code (site.ts).
  envPrefix: ["VITE_", "ONEPDF_"],
  define: {
    __BUILD_YEAR__: JSON.stringify(new Date().getFullYear()),
    __ORT_WASM_BYTES__: JSON.stringify(ortWasmBytes("ort-wasm-simd-threaded.wasm")),
    __ORT_ASYNCIFY_WASM_BYTES__: JSON.stringify(ortWasmBytes("ort-wasm-simd-threaded.asyncify.wasm")),
  },
  resolve: {
    // ONNX Runtime without its glue bundled in, which it then loads by URL:
    // its threads start from that file, and must not start from ours
    // (src/ocr/pipeline.ts).
    conditions: ["onnxruntime-web-use-extern-wasm", ...defaultClientConditions],
  },
  plugins: [react(), serviceWorker()],
  server: {
    host,
    headers: isolation,
    // OnePDF's server (../server), as nginx puts it beside the published app:
    // `/api/` here is `/onepdf/api/` there. Run it with ONEPDF_API_PATH=/api/
    // and ONEPDF_APP_PATH=/ so its links agree.
    proxy: { "/api/": { target: "http://127.0.0.1:8095", rewrite: (path) => path.replace(/^\/api/, "") } },
  },
  preview: { host, headers: isolation },
  worker: { format: "es", rolldownOptions: { output } },
  // ONNX Runtime finds its WebAssembly next to its own module; pre-bundling
  // would move the module away from it.
  optimizeDeps: { exclude: ["onnxruntime-web"] },
  build: { target: "es2022", rolldownOptions: { output } },
  test: {
    environment: "node",
    include: ["tests/unit/**/*.test.ts"],
  },
});
