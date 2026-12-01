import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Tauri expects a fixed port and must not have the terminal cleared.
// `vite build --mode demo` builds only the fixture gallery, as the web demo on GitHub Pages (.github/workflows/pages.yml).
export default defineConfig(({ mode }) => ({
  plugins: [react(), tailwindcss()],
  base: mode === "demo" ? "./" : "/",
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    target: "es2022",
    sourcemap: false,
    ...(mode === "demo" && { outDir: "dist-demo", rollupOptions: { input: "gallery.html" } }),
  },
}));
