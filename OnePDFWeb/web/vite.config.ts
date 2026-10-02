import react from "@vitejs/plugin-react";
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
 * published inside another site: `ONEPDF_BASE=/OnePdf/ npm run build`.
 */
const base = process.env.ONEPDF_BASE ?? "/";

export default defineConfig({
  base,
  plugins: [react()],
  server: { host, headers: isolation },
  preview: { host, headers: isolation },
  worker: { format: "es" },
  // ONNX Runtime finds its WebAssembly next to its own module; pre-bundling
  // would move the module away from it.
  optimizeDeps: { exclude: ["onnxruntime-web"] },
  build: { target: "es2022" },
  test: {
    environment: "node",
    include: ["tests/unit/**/*.test.ts"],
  },
});
