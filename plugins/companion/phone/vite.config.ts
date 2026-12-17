import { fileURLToPath, URL } from "node:url";
import { defineConfig } from "vite";
import { svelte, vitePreprocess } from "@sveltejs/vite-plugin-svelte";

export default defineConfig({
  root: fileURLToPath(new URL(".", import.meta.url)),
  base: "/",
  plugins: [svelte({ configFile: false, preprocess: vitePreprocess() })],
  resolve: { alias: { $lib: fileURLToPath(new URL("../../../src/lib", import.meta.url)) } },
  build: {
    outDir: fileURLToPath(new URL("../../../target/plugin-data/companion/phone", import.meta.url)),
    emptyOutDir: true,
    target: ["es2022", "chrome111", "safari16.4"],
    assetsInlineLimit: 0,
    sourcemap: false,
  },
});
