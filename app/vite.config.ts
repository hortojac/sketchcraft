import { build, defineConfig } from "vite";
import { BUILD_TARGETS } from "./build-targets.mjs";
import react from "@vitejs/plugin-react";
import pkg from "./package.json";
import { readContributors } from "./contributors.mjs";
import bridgeToken,{ devCsp } from "./vite-bridge-token.mjs";

// The dev page's port (default 5174). Other values are for throwaway test
// instances (docs/dev/building.md); the bridge defaults to 5175.
const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env ?? {};
const PORT = Number(env.SKETCHCRAFT_DEV_PORT ?? 5174);
const BRIDGE_PORT = Number(env.VITE_BRIDGE_PORT ?? 5175);

// Dead-code probes (tools/tombstones, docs/dev/tombstones.md): loaded only when SKETCHCRAFT_TOMB_LOG is set,
// which only happens in a throwaway tombstone checkout. A normal run never touches that file.
const tombstones = env.SKETCHCRAFT_TOMB_LOG ? [(await import("../tools/tombstones/vite-plugin.mjs")).default()] : [];

// The /try page's build (tools/web/build.mjs): the engine is WebAssembly in a worker, and the page gets the desktop
// app's content security policy (and framing by the site itself).
const web = env.VITE_ENGINE === "wasm";
const webCsp = {
  name: "sketchcraft-web-csp",
  apply: "build" as const,
  transformIndexHtml: () => [
    {
      tag: "meta",
      attrs: {
        "http-equiv": "Content-Security-Policy",
        content: "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; worker-src 'self' blob:; object-src 'none'; base-uri 'self'; form-action 'none'",
      },
      injectTo: "head-prepend" as const,
    },
  ],
};

// File > Export > Web page hands the engine the viewer page's files (src/viewer): built here, into public/export-viewer/, before
// the app is built or served, so they are served by the dev server and copied into the build alike.
const exportViewer = {
  name: "sketchcraft-export-viewer",
  buildStart: () => build({ configFile: "vite.viewer.config.ts", logLevel: "warn" }).then(() => undefined),
};

export default defineConfig({
  plugins: [exportViewer, react(), bridgeToken(PORT), devCsp(PORT, BRIDGE_PORT), ...(web ? [webCsp] : []), ...tombstones],
  // the engine's worker imports modules (wasmengine.ts, wasi.ts)
  worker: { format: "es" },
  // the app's version, shown in the File menu (kept equal to tauri.conf.json's)
  // and the people thanked in Help > About, read from git history (contributors.mjs; [] without history)
  define: { __APP_VERSION__: JSON.stringify(pkg.version), __CONTRIBUTORS__: JSON.stringify(readContributors()) },
  // The desktop app runs in the system's web view: on macOS 10.15 that can be WebKit from Safari 13, so the script is
  // lowered for it (newer syntax there is a parse error and a black window; build-targets.mjs). tests/oldwebkit.test.ts keeps out
  // what can't be lowered, such as regex lookbehind.
  build: { target: BUILD_TARGETS },
  clearScreen: false,
  // templates import ../examples from the repo root
  server: { port: PORT, strictPort: true, host: "127.0.0.1", fs: { allow: [".."] } },
});
