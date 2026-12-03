import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  server: {
    // The Tauri dev window loads this exact URL (see tauri.conf.json), so fail
    // loudly if the port is taken instead of silently moving to another one.
    port: 5173,
    strictPort: true,
  },
  // No WASM plugin needed: the wasm-pack "web" target loads its .wasm with
  // `new URL("…_bg.wasm", import.meta.url)`, which Vite understands natively.
  build: { target: "es2022" },
});
