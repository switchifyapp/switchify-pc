import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";

const host = process.env.TAURI_DEV_HOST;
// The browser/jsdom fallback state reports this version, so it is derived from
// package.json here instead of being hand-edited on every release.
const { version } = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8")) as { version: string };

const requireFromHere = createRequire(import.meta.url);
const inRepository = (path: string) => () => fileURLToPath(new URL(path, import.meta.url));

// Licence files shipped beside the bundled parts they cover. A required notice
// fails the build when it cannot be found; an optional one is skipped.
const bundledNotices: readonly { source: () => string; fileName: string; required: boolean }[] = [
  // Absent, with the model, on a checkout that has not fetched it.
  { source: inRepository("./src/find/model/LICENSE"), fileName: "assets/find-model.LICENSE", required: false },
  { source: inRepository("./src/find/model/NOTICE"), fileName: "assets/find-model.NOTICE", required: false },
  // The SIL Open Font License must travel with the bundled font files.
  { source: () => requireFromHere.resolve("@fontsource-variable/atkinson-hyperlegible-next/LICENSE"), fileName: "assets/atkinson-hyperlegible-next.LICENSE", required: true },
];

export default defineConfig({
  define: { __APP_VERSION__: JSON.stringify(version) },
  plugins: [react(), tailwindcss(), {
    name: "bundled-notices",
    generateBundle() {
      for (const { source, fileName, required } of bundledNotices) {
        let file: string;
        try {
          file = source();
        } catch (error) {
          if (!required) continue;
          this.error(`Cannot find the licence for ${fileName}: ${String(error)}`);
        }
        if (existsSync(file)) this.emitFile({ type: "asset", fileName, source: readFileSync(file) });
        else if (required) this.error(`Cannot find the licence for ${fileName} at ${file}`);
      }
    },
  }],
  // A test that renders the whole app takes about 2 seconds on a quiet machine.
  // With other builds and test runs on the machine it exceeded Vitest's 5-second
  // limit, and took up to 16.5 seconds with five runs at once (#2042). The limit
  // is there to end a test that hangs, so it is about twice that.
  test: { environment: "jsdom", setupFiles: ["./src/test-setup.ts"], testTimeout: 30_000 },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
});
