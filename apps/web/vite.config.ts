import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  define: {
    // Upstream test-bed switch: `SIMULARIUM_LOCAL_BACKEND=1 pnpm dev` points the
    // remote-streaming modes at a simularium backend on this machine (port 8765)
    // instead of the Allen Institute staging server.
    SIMULARIUM_USE_LOCAL_BACKEND: Boolean(process.env.SIMULARIUM_LOCAL_BACKEND),
  },
  resolve: {
    // @simularium-rs/viewer is consumed as source; make sure it and the app
    // share one copy of React.
    dedupe: ["react", "react-dom"],
  },
  // The viewer starts a module worker (comlink) with
  // `new Worker(new URL("./workers/KMeansWorker.ts", import.meta.url), { type: "module" })`.
  // Vite bundles that natively; "es" keeps the production worker a module too.
  worker: { format: "es" },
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
