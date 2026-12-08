import { existsSync, readFileSync } from "node:fs";
import { defineConfig } from "vitest/config";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";

const host = process.env.TAURI_DEV_HOST;
// The browser/jsdom fallback state reports this version, so it is derived from
// package.json here instead of being hand-edited on every release.
const { version } = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8")) as { version: string };

// Licence files shipped beside the bundled parts they cover, as [source, shipped name].
// The find model's are absent (with the model) on a checkout that has not fetched it.
const bundledNotices = [
  ["./src/find/model/LICENSE", "assets/find-model.LICENSE"],
  ["./src/find/model/NOTICE", "assets/find-model.NOTICE"],
  // The font's SIL Open Font License must travel with the font files.
  ["./node_modules/@fontsource-variable/atkinson-hyperlegible-next/LICENSE", "assets/atkinson-hyperlegible-next.LICENSE"],
] as const;

export default defineConfig({
  define: { __APP_VERSION__: JSON.stringify(version) },
  plugins: [react(), tailwindcss(), {
    name: "bundled-notices",
    generateBundle() {
      for (const [source, fileName] of bundledNotices) {
        const file = new URL(source, import.meta.url);
        if (existsSync(file)) this.emitFile({ type: "asset", fileName, source: readFileSync(file) });
      }
    },
  }],
  test: { environment: "jsdom", setupFiles: ["./src/test-setup.ts"] },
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
